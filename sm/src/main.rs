//! jayos-bitwarden-sm: a Bitwarden Secrets Manager secret made or changed,
//! its value read from stdin.
//!
//!   jayos-bitwarden-sm create       stdin {"key","value","note"?,"projectId"}
//!   jayos-bitwarden-sm edit <id>    stdin {"key"?,"value"?,"note"?,"projectId"?}
//!
//! The access token comes in BWS_ACCESS_TOKEN and the server, where it is not
//! Bitwarden's US cloud, in BWS_SERVER_URL: the two names bws reads, so that
//! jayos-bitwarden hands this program its environment exactly as it hands
//! bws its own. Prints {"id": "<the secret's id>"} and exits 0, or a sentence
//! saying why on stderr and exits 1.
//!
//! WHY A PROGRAM OF ITS OWN. bws, Bitwarden's Secrets Manager CLI, takes a
//! secret's value only as an argument -- `bws secret create <KEY> <VALUE>
//! <PROJECT_ID>`, `bws secret edit <ID> --value <VALUE>` -- with no stdin and
//! no variable for it, and an argument is in /proc/<pid>/cmdline, where every
//! account on the machine can read it for as long as bws runs. So
//! jayos-bitwarden runs bws for everything that sends no value, and this for
//! the two changes that do: the value reaches it on a pipe, and leaves it
//! encrypted under the organisation's key, as the web app sends it.
//!
//! WHAT IT DOES, AND WITH WHAT. bitwarden-core signs in with the access token
//! (its auth client's login_access_token, which decrypts the organisation's
//! key from the identity server's answer and keeps it in the client's key
//! store), bitwarden-crypto encrypts the key, the value and the note under
//! that organisation's key, and bitwarden-api-api's secrets and projects
//! clients send them: POST organizations/<org>/secrets to make one, GET and
//! then PUT secrets/<id> to change one. The organisation is the project's,
//! read from GET projects/<id> before a secret is made, or the secret's own.
//! Cargo.toml says why these crates and not the `bitwarden` crate bws uses.

use std::io::Read;
use std::panic::AssertUnwindSafe;
use std::process::ExitCode;
use std::sync::Arc;

use bitwarden_api_api::apis::ApiError;
use bitwarden_api_api::models::{SecretCreateRequestModel, SecretUpdateRequestModel};
use bitwarden_auth::token_management::SecretsManagerTokenHandler;
use bitwarden_core::auth::login::{AccessTokenLoginRequest, LoginError};
use bitwarden_core::client::{ClientSettings, DeviceType};
use bitwarden_core::key_management::{KeySlotIds, SymmetricKeySlotId};
use bitwarden_core::{Client, OrganizationId};
use bitwarden_crypto::{KeyStoreContext, PrimitiveEncryptable};
use serde::Deserialize;
use uuid::Uuid;

/// The most stdin is read for, past which the request is refused unread: a
/// secret's value is a password, a key or a certificate, and a reader with no
/// end is a program that can be made to hold any amount of memory.
const MAX_INPUT: u64 = 1 << 20;

const NO_AUTHORITIES: &str = "The system's certificate authorities could not be read, so no server can be trusted. They come with ca-certificates (pacman -S ca-certificates).";

const TOKEN_VAR: &str = "BWS_ACCESS_TOKEN";
const SERVER_VAR: &str = "BWS_SERVER_URL";

/// A failure, as the sentence printed for it.
#[derive(Debug, PartialEq)]
struct Failure(String);

impl Failure {
    fn new(why: impl Into<String>) -> Self {
        Self(why.into())
    }
}

/// What a request asks for: a new secret, or a change to one.
#[derive(Debug, PartialEq)]
enum Verb {
    Create,
    Edit(Uuid),
}

/// The request on stdin, as jayos-bitwarden's sm-create and sm-edit take it.
/// Unknown fields are refused rather than ignored, so a field named wrongly
/// is a sentence and not a change quietly left out.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    key: Option<String>,
    value: Option<String>,
    note: Option<String>,
    #[serde(rename = "projectId")]
    project_id: Option<String>,
}

/// A request checked: what is to change, the project already a uuid.
#[derive(Debug, PartialEq)]
struct Change {
    key: Option<String>,
    value: Option<String>,
    note: Option<String>,
    project: Option<Uuid>,
}

fn verb_of(args: &[String]) -> Result<Verb, Failure> {
    let usage = || Failure::new("usage: jayos-bitwarden-sm create | edit <id>");
    match args {
        [verb] if verb == "create" => Ok(Verb::Create),
        [verb, id] if verb == "edit" => Uuid::parse_str(id)
            .map(Verb::Edit)
            .map_err(|_| Failure::new("That is not the id of a secret.")),
        _ => Err(usage()),
    }
}

/// Reads one JSON object from `input` and checks it for `verb`, with the
/// sentences jayos-bitwarden's own check gives, so that what reaches this
/// program by another way is held to the same rule.
fn change_of(verb: &Verb, input: &[u8]) -> Result<Change, Failure> {
    let request: Request = serde_json::from_slice(input).map_err(|_| {
        Failure::new("The secret must come on stdin as one JSON object of key, value, note and projectId, each a string.")
    })?;
    let project = match request.project_id.as_deref() {
        None => None,
        Some("") if *verb == Verb::Create => {
            return Err(Failure::new("A new secret needs a project."));
        }
        Some("") => return Err(Failure::new("A secret has to be in a project.")),
        Some(id) => Some(
            Uuid::parse_str(id)
                .map_err(|_| Failure::new("projectId is not the id of a project."))?,
        ),
    };
    let change = Change { key: request.key, value: request.value, note: request.note, project };
    match verb {
        Verb::Create => {
            if change.key.as_deref().unwrap_or("").is_empty() {
                return Err(Failure::new("A new secret needs a key."));
            }
            if change.value.as_deref().unwrap_or("").is_empty() {
                return Err(Failure::new("A new secret needs a value."));
            }
            if change.project.is_none() {
                return Err(Failure::new("A new secret needs a project."));
            }
        }
        Verb::Edit(_) => {
            if change.key.as_deref() == Some("") {
                return Err(Failure::new("The key of a secret cannot be empty."));
            }
            if change == (Change { key: None, value: None, note: None, project: None }) {
                return Err(Failure::new("There is nothing to change."));
            }
        }
    }
    Ok(change)
}

/// The client's settings for `server`: Bitwarden's US cloud where there is
/// none, as bws goes there by itself, and otherwise the server's own /api and
/// /identity, which a self-hosted server and Bitwarden's EU cloud both answer
/// under the address the web vault is at.
///
/// An https address alone in a release build. The SDK's client refuses any
/// other scheme outside a debug build (`https_only` in bitwarden-api-base's
/// client.rs), which would come out as a server that could not be reached;
/// so it is said here, as what it is. A debug build, which the tests run,
/// takes http too, for a server of the tests' own on 127.0.0.1.
fn settings_for(server: Option<&str>) -> Result<ClientSettings, Failure> {
    let mut settings = ClientSettings {
        user_agent: concat!("jayos-bitwarden-sm/", env!("CARGO_PKG_VERSION")).to_owned(),
        device_type: DeviceType::SDK,
        ..ClientSettings::default()
    };
    let server = server.map(str::trim).unwrap_or("").trim_end_matches('/');
    if server.is_empty() {
        return Ok(settings);
    }
    let plain = server.starts_with("http://");
    if !(server.starts_with("https://") || plain) || server.contains(char::is_whitespace) {
        return Err(Failure::new("The Secrets Manager server is not an http or https address."));
    }
    if plain && !cfg!(debug_assertions) {
        return Err(Failure::new("The Secrets Manager server has to be an https address."));
    }
    settings.api_url = format!("{server}/api");
    settings.identity_url = format!("{server}/identity");
    Ok(settings)
}

/// Keeps this process from being read by another of the same account. The
/// value, the access token and the organisation's key are in its memory and
/// its environment, which /proc/<pid>/mem and /proc/<pid>/environ give the
/// account's every other process, and a crash would write them to a core
/// dump. Not dumpable, the kernel makes those files root's and writes no
/// core (prctl(2), PR_SET_DUMPABLE). bitwarden-crypto's zeroising allocator
/// already clears what is freed.
fn harden() {
    // SAFETY: PR_SET_DUMPABLE takes an integer and touches no memory of ours.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
    }
}

/// The sentence for a failed API call about `what`, "that secret" or "that
/// project".
fn api_failure(what: &str, error: &ApiError) -> Failure {
    match error {
        ApiError::Response(response) => match response.status.as_u16() {
            401 | 403 => Failure::new(format!("This access token may not change {what}.")),
            404 => Failure::new(format!(
                "This access token cannot see {what}, or there is no such thing."
            )),
            status => {
                let said = serde_json::from_str::<serde_json::Value>(&response.message)
                    .ok()
                    .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(str::to_owned))
                    .filter(|m| !m.trim().is_empty());
                match said {
                    Some(message) => {
                        Failure::new(format!("Bitwarden refused it: {}", message.trim()))
                    }
                    None => Failure::new(format!("Bitwarden refused it, answering {status}.")),
                }
            }
        },
        ApiError::Reqwest(_) | ApiError::ReqwestMiddleware(_) | ApiError::Io(_) => {
            Failure::new("Could not reach the Secrets Manager server.")
        }
        ApiError::Serde(_) => {
            Failure::new("The Secrets Manager server's answer could not be read.")
        }
    }
}

fn login_failure(error: &LoginError) -> Failure {
    match error {
        LoginError::AccessTokenInvalid(_) => Failure::new(
            "The access token kept here is not one Secrets Manager gives, so give one again.",
        ),
        LoginError::IdentityFail(_) => Failure::new(
            "Bitwarden did not take the access token. It may have been revoked or have expired.",
        ),
        LoginError::Api(api) => match api {
            ApiError::Response(_) | ApiError::Serde(_) => Failure::new(
                "Bitwarden did not take the access token. It may have been revoked or have expired.",
            ),
            other => api_failure("that secret", other),
        },
        _ => Failure::new("Could not sign in to Secrets Manager with the access token."),
    }
}

/// `text` encrypted under the organisation's key, as the string the API
/// takes.
fn seal(
    ctx: &mut KeyStoreContext<KeySlotIds>,
    key: SymmetricKeySlotId,
    text: &str,
) -> Result<String, Failure> {
    text.encrypt(ctx, key).map(|sealed| sealed.to_string()).map_err(|_| {
        Failure::new("This access token does not hold the key that secret is sealed with.")
    })
}

/// A client signed in with the access token, and the organisation the token
/// is for, which the sign-in reads from the session's token.
async fn sign_in(
    token: String,
    server: Option<String>,
) -> Result<(Client, OrganizationId), Failure> {
    let handler = Arc::new(SecretsManagerTokenHandler::default());
    let settings = settings_for(server.as_deref())?;
    // The SDK makes its HTTP client with the system's certificate
    // authorities, and panics where it can read none (bitwarden-api-base's
    // client.rs); said here as what is missing, rather than as a stopped
    // program.
    let token_handler = Arc::clone(&handler) as Arc<dyn bitwarden_core::auth::TokenHandler>;
    let client = std::panic::catch_unwind(AssertUnwindSafe(|| {
        Client::new_with_token_handler(Some(settings), token_handler)
    }))
    .map_err(|_| Failure::new(NO_AUTHORITIES))?;
    // No state file. bws keeps one under ~/.config/bws/state so that its next
    // run need not sign in again; this runs once a change, and the file would
    // be one more copy of a session token and the organisation's key on the
    // disk.
    let response = client
        .auth()
        .login_access_token(&AccessTokenLoginRequest { access_token: token, state_file: None })
        .await
        .map_err(|e| login_failure(&e))?;
    if !response.authenticated {
        return Err(Failure::new(
            "Bitwarden did not take the access token. It may have been revoked or have expired.",
        ));
    }
    let organization = handler.get_access_token_organization().ok_or_else(|| {
        Failure::new("Bitwarden did not say which organisation the access token is for.")
    })?;
    Ok((client, organization))
}

async fn create(
    client: &Client,
    token_org: OrganizationId,
    change: Change,
) -> Result<Uuid, Failure> {
    let api = client.internal.get_api_configurations();
    let project = change.project.ok_or_else(|| Failure::new("A new secret needs a project."))?;
    let found = api
        .api_client
        .projects_api()
        .get(project)
        .await
        .map_err(|e| api_failure("that project", &e))?;
    let organization = found
        .organization_id
        .ok_or_else(|| Failure::new("Bitwarden did not say whose that project is."))?;
    // The token holds one organisation's key, and a project of another is
    // said as such rather than found as a key the store lacks.
    if OrganizationId::new(organization) != token_org {
        return Err(Failure::new("This access token's organisation does not hold that project."));
    }
    let slot = SymmetricKeySlotId::Organization(token_org);
    // The store's context is a lock held while it lives, so the request is
    // sealed in a block of its own and the lock is let go before the send.
    let request = {
        let mut ctx = client.internal.get_key_store().context();
        SecretCreateRequestModel {
            key: seal(&mut ctx, slot, change.key.as_deref().unwrap_or(""))?,
            value: seal(&mut ctx, slot, change.value.as_deref().unwrap_or(""))?,
            note: seal(&mut ctx, slot, change.note.as_deref().unwrap_or(""))?,
            project_ids: Some(vec![project]),
            access_policies_requests: None,
        }
    };
    let made = api
        .api_client
        .secrets_api()
        .create(organization, Some(request))
        .await
        .map_err(|e| api_failure("that project", &e))?;
    made.id.ok_or_else(|| Failure::new("Bitwarden made the secret and did not say its id."))
}

/// A change to a secret, as the API takes it: what is given sealed afresh,
/// what is not sent back as the server holds it, sealed already, so that
/// nothing of it is decrypted here. The project is the one given, or the
/// projects the secret is in; valueChanged says whether the value is new.
async fn edit(client: &Client, id: Uuid, change: Change) -> Result<Uuid, Failure> {
    let api = client.internal.get_api_configurations();
    let current =
        api.api_client.secrets_api().get(id).await.map_err(|e| api_failure("that secret", &e))?;
    let organization = current
        .organization_id
        .ok_or_else(|| Failure::new("Bitwarden did not say whose that secret is."))?;
    let held = |field: Option<String>| {
        field.ok_or_else(|| Failure::new("Bitwarden sent that secret back without all of it."))
    };
    let projects = match change.project {
        Some(project) => vec![project],
        None => current.projects.unwrap_or_default().iter().filter_map(|p| p.id).collect(),
    };
    let value_changed = change.value.is_some();
    let slot = SymmetricKeySlotId::Organization(OrganizationId::new(organization));
    let request = {
        let mut ctx = client.internal.get_key_store().context();
        let mut fresh = |given: Option<String>, sealed: Option<String>| match given {
            Some(text) => seal(&mut ctx, slot, &text),
            None => held(sealed),
        };
        SecretUpdateRequestModel {
            key: fresh(change.key, current.key)?,
            value: fresh(change.value, current.value)?,
            note: fresh(change.note, current.note)?,
            project_ids: Some(projects),
            access_policies_requests: None,
            value_changed: Some(value_changed),
        }
    };
    let changed = api
        .api_client
        .secrets_api()
        .update_secret(id, Some(request))
        .await
        .map_err(|e| api_failure("that secret", &e))?;
    Ok(changed.id.unwrap_or(id))
}

fn run() -> Result<Uuid, Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verb = verb_of(&args)?;
    let token = std::env::var(TOKEN_VAR).ok().filter(|t| !t.is_empty()).ok_or_else(|| {
        Failure::new("There is no Secrets Manager access token kept here, so give one first.")
    })?;
    let server = std::env::var(SERVER_VAR).ok();
    let mut input = Vec::new();
    std::io::stdin()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut input)
        .map_err(|_| Failure::new("The secret could not be read from stdin."))?;
    if input.len() as u64 > MAX_INPUT {
        return Err(Failure::new("The secret is too long to send."));
    }
    let change = change_of(&verb, &input)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::new("Could not start to talk to the Secrets Manager server."))?;
    runtime.block_on(async {
        let (client, organization) = sign_in(token, server).await?;
        match verb {
            Verb::Create => create(&client, organization, change).await,
            Verb::Edit(id) => edit(&client, id, change).await,
        }
    })
}

/// What a panic left: its message where it is text.
fn panic_said(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}

fn main() -> ExitCode {
    harden();
    // A panic, the SDK's or this program's, ends as one sentence on stderr
    // like any other failure, since jayos-bitwarden says the first line it
    // finds there and Rust's own report would be a thread and a file.
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(run).unwrap_or_else(|payload| {
        Err(Failure::new(match panic_said(payload.as_ref()) {
            said if said.is_empty() => "jayos-bitwarden-sm stopped unexpectedly.".to_owned(),
            said => format!("jayos-bitwarden-sm stopped unexpectedly: {said}"),
        }))
    });
    match outcome {
        Ok(id) => {
            println!("{}", serde_json::json!({ "id": id.to_string() }));
            ExitCode::SUCCESS
        }
        Err(Failure(why)) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    const PROJECT: &str = "6c9e5e5e-0000-4000-8000-000000000001";

    #[test]
    fn verbs() {
        assert_eq!(verb_of(&args(&["create"])), Ok(Verb::Create));
        let id = Uuid::parse_str(PROJECT).unwrap();
        assert_eq!(verb_of(&args(&["edit", PROJECT])), Ok(Verb::Edit(id)));
        assert_eq!(
            verb_of(&args(&["edit", "-x"])),
            Err(Failure::new("That is not the id of a secret."))
        );
        for wrong in
            [&[][..], &["edit"], &["create", "x"], &["delete", PROJECT], &["edit", PROJECT, "x"]]
        {
            assert!(verb_of(&args(wrong)).unwrap_err().0.starts_with("usage:"), "{wrong:?}");
        }
    }

    fn create_says(input: &str) -> String {
        change_of(&Verb::Create, input.as_bytes()).unwrap_err().0
    }

    fn edit_says(input: &str) -> String {
        change_of(&Verb::Edit(Uuid::nil()), input.as_bytes()).unwrap_err().0
    }

    #[test]
    fn a_new_secret_needs_a_key_a_value_and_a_project() {
        let whole = format!(r#"{{"key":"K","value":"V","note":"N","projectId":"{PROJECT}"}}"#);
        let change = change_of(&Verb::Create, whole.as_bytes()).unwrap();
        assert_eq!(change.value.as_deref(), Some("V"));
        assert_eq!(change.project, Some(Uuid::parse_str(PROJECT).unwrap()));
        let no_note = format!(r#"{{"key":"K","value":"V","projectId":"{PROJECT}"}}"#);
        assert_eq!(change_of(&Verb::Create, no_note.as_bytes()).unwrap().note, None);
        assert_eq!(
            create_says(&format!(r#"{{"value":"V","projectId":"{PROJECT}"}}"#)),
            "A new secret needs a key."
        );
        assert_eq!(
            create_says(&format!(r#"{{"key":"","value":"V","projectId":"{PROJECT}"}}"#)),
            "A new secret needs a key."
        );
        assert_eq!(
            create_says(&format!(r#"{{"key":"K","projectId":"{PROJECT}"}}"#)),
            "A new secret needs a value."
        );
        assert_eq!(
            create_says(&format!(r#"{{"key":"K","value":"","projectId":"{PROJECT}"}}"#)),
            "A new secret needs a value."
        );
        assert_eq!(create_says(r#"{"key":"K","value":"V"}"#), "A new secret needs a project.");
        assert_eq!(
            create_says(r#"{"key":"K","value":"V","projectId":""}"#),
            "A new secret needs a project."
        );
        assert_eq!(
            create_says(r#"{"key":"K","value":"V","projectId":"-p"}"#),
            "projectId is not the id of a project."
        );
    }

    #[test]
    fn an_edit_changes_something_and_keeps_a_key() {
        let change = change_of(&Verb::Edit(Uuid::nil()), br#"{"value":"new"}"#).unwrap();
        assert_eq!(
            change,
            Change { key: None, value: Some("new".into()), note: None, project: None }
        );
        assert_eq!(
            change_of(&Verb::Edit(Uuid::nil()), br#"{"note":""}"#).unwrap().note.as_deref(),
            Some("")
        );
        assert_eq!(edit_says("{}"), "There is nothing to change.");
        assert_eq!(edit_says(r#"{"key":""}"#), "The key of a secret cannot be empty.");
        assert_eq!(edit_says(r#"{"projectId":""}"#), "A secret has to be in a project.");
    }

    #[test]
    fn anything_but_one_object_of_strings_is_refused() {
        for input in [
            r#"{"key":1}"#,
            r#"{"colour":"red"}"#,
            "[]",
            "",
            "{} {}",
            r#"{"value":null,"key":"K"}x"#,
        ] {
            assert!(edit_says(input).starts_with("The secret must come on stdin"), "{input}");
        }
    }

    #[test]
    fn the_server_is_the_us_cloud_or_its_own_api_and_identity() {
        let us = settings_for(None).unwrap();
        assert_eq!(us.api_url, ClientSettings::default().api_url);
        assert_eq!(us.identity_url, ClientSettings::default().identity_url);
        assert_eq!(settings_for(Some("  ")).unwrap().api_url, ClientSettings::default().api_url);
        let own = settings_for(Some("https://vault.example.org/")).unwrap();
        assert_eq!(own.api_url, "https://vault.example.org/api");
        assert_eq!(own.identity_url, "https://vault.example.org/identity");
        assert!(own.user_agent.starts_with("jayos-bitwarden-sm/"));
        for wrong in ["vault.example.org", "ftp://x", "https://a b"] {
            assert!(settings_for(Some(wrong)).is_err(), "{wrong}");
        }
        let plain = settings_for(Some("http://127.0.0.1:8080"));
        if cfg!(debug_assertions) {
            assert_eq!(plain.unwrap().api_url, "http://127.0.0.1:8080/api");
        } else {
            assert_eq!(
                plain.unwrap_err().0,
                "The Secrets Manager server has to be an https address."
            );
        }
    }

    #[test]
    fn refusals_say_what_was_refused() {
        use bitwarden_api_api::apis::ResponseContent;
        let refused = |status: u16, message: &str| {
            api_failure(
                "that secret",
                &ApiError::Response(ResponseContent {
                    status: reqwest_status(status),
                    message: message.to_owned(),
                }),
            )
            .0
        };
        assert_eq!(refused(403, ""), "This access token may not change that secret.");
        assert_eq!(
            refused(404, ""),
            "This access token cannot see that secret, or there is no such thing."
        );
        assert_eq!(
            refused(400, r#"{"message":"The key is too long."}"#),
            "Bitwarden refused it: The key is too long."
        );
        assert_eq!(refused(500, "<html>"), "Bitwarden refused it, answering 500.");
    }

    fn reqwest_status(code: u16) -> reqwest::StatusCode {
        reqwest::StatusCode::from_u16(code).unwrap()
    }
}
