//! jayos-bitwarden-sm run whole, against a server of the test's own that
//! answers as Bitwarden's identity and API servers do: an access token
//! signed in with, its organisation's key handed over encrypted under the
//! token's own, and the secret made or changed read back and decrypted here
//! with that key. What the server does with a secret is not this program's,
//! so the server here only answers; what is held is what the program sends.
//!
//! A debug build alone: the server here speaks http, which the SDK's client
//! takes only in a debug build, and which the program refuses outside one
//! (settings_for in src/main.rs; tests/release.rs holds that).
#![cfg(debug_assertions)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Output, Stdio};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use bitwarden_core::auth::AccessToken;
use bitwarden_crypto::{
    EncString, KeyDecryptable, KeyEncryptable, SymmetricCryptoKey, SymmetricKeyAlgorithm,
};
use bitwarden_encoding::{B64, B64Url};
use serde_json::{Value, json};

const ORG: &str = "0b5e7d3c-1111-4000-8000-000000000001";
const OTHER_ORG: &str = "0b5e7d3c-1111-4000-8000-000000000002";
const PROJECT: &str = "7a1c0e2d-2222-4000-8000-000000000001";
const NEW_PROJECT: &str = "7a1c0e2d-2222-4000-8000-000000000002";
const SECRET: &str = "5f3b9a10-3333-4000-8000-000000000001";
const MADE: &str = "5f3b9a10-3333-4000-8000-0000000000ff";
const TOKEN_ID: &str = "9d8c7b6a-4444-4000-8000-000000000001";

/// One request the server was sent.
#[derive(Clone, Debug)]
struct Seen {
    method: String,
    path: String,
    body: String,
    bearer: Option<String>,
}

type Answer = Box<dyn Fn(&Seen) -> (u16, String) + Send + Sync>;

/// A server on a port of its own that answers each request with `answer`
/// and keeps what it was sent. Each answer closes its connection, so every
/// request is one connection and nothing waits on a kept one.
fn serve(answer: Answer) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if let Some(request) = read_request(&stream) {
                let (status, body) = answer(&request);
                kept.lock().unwrap().push(request);
                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        }
    });
    (address, seen)
}

fn read_request(stream: &TcpStream) -> Option<Seen> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let (mut length, mut bearer) = (0usize, None);
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':')?;
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().ok()?,
            "authorization" => bearer = value.trim().strip_prefix("Bearer ").map(str::to_owned),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Seen { method, path, body: String::from_utf8(body).ok()?, bearer })
}

/// An access token, its organisation's key and what the identity server
/// answers it with.
struct Account {
    token: String,
    org_key: SymmetricCryptoKey,
    jwt: String,
}

impl Account {
    fn new() -> Self {
        let seed: Vec<u8> = (1..=16).collect();
        let token = format!("0.{TOKEN_ID}.a-client-secret:{}", B64::from(seed.as_slice()));
        let org_key = SymmetricCryptoKey::make(SymmetricKeyAlgorithm::Aes256CbcHmac);
        let exp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 3600;
        let claims =
            json!({ "exp": exp, "sub": TOKEN_ID, "organization": ORG, "scope": ["api.secrets"] });
        let jwt = format!("e30.{}.sig", B64Url::from(claims.to_string().as_bytes()));
        Self { token, org_key, jwt }
    }

    /// The identity server's answer to the token: a JWT naming the
    /// organisation, and the organisation's key encrypted under the key the
    /// access token carries.
    fn signed_in(&self) -> String {
        let carried = AccessToken::from_str(&self.token).unwrap().encryption_key;
        let payload =
            json!({ "encryptionKey": B64::from(self.org_key.to_encoded().as_ref()).to_string() });
        let sealed = payload.to_string().as_str().encrypt_with_key(&carried).unwrap();
        json!({
            "access_token": self.jwt,
            "expires_in": 3600,
            "refresh_token": null,
            "token_type": "Bearer",
            "scope": "api.secrets",
            "encrypted_payload": sealed.to_string(),
        })
        .to_string()
    }

    fn seal(&self, text: &str) -> String {
        text.encrypt_with_key(&self.org_key).unwrap().to_string()
    }

    fn open(&self, sealed: &Value) -> String {
        let sealed =
            EncString::from_str(sealed.as_str().expect("a sealed string")).expect("an EncString");
        sealed.decrypt_with_key(&self.org_key).expect("sealed under the organisation's key")
    }
}

/// The program run against `server` with `env` added to an environment of
/// nothing else: no proxy of the machine's reaches it.
fn run(args: &[&str], env: &[(&str, &str)], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_jayos-bitwarden-sm"))
        .args(args)
        .env_clear()
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A program that refuses before it reads closes stdin under the write.
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

fn printed(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("one JSON object on stdout")
}

/// An answer that signs `account` in and hands every other request to
/// `api`.
fn bitwarden(
    account: Arc<Account>,
    api: impl Fn(&Seen) -> (u16, String) + Send + Sync + 'static,
) -> Answer {
    Box::new(move |seen| {
        if seen.path == "/identity/connect/token" {
            return (200, account.signed_in());
        }
        api(seen)
    })
}

fn project_in(org: &str) -> (u16, String) {
    (200, json!({ "id": PROJECT, "organizationId": org, "name": "Deploy" }).to_string())
}

fn held_secret(account: &Account) -> String {
    json!({
        "id": SECRET,
        "organizationId": ORG,
        "key": account.seal("DB_PASSWORD"),
        "value": account.seal("old value"),
        "note": account.seal("the note"),
        "projects": [{ "id": PROJECT, "name": "Deploy" }],
    })
    .to_string()
}

fn body_of(seen: &[Seen], method: &str) -> Value {
    let request = seen
        .iter()
        .find(|s| s.method == method && s.path.starts_with("/api/"))
        .unwrap_or_else(|| panic!("no {method} to the API in {seen:?}"));
    serde_json::from_str(&request.body).unwrap()
}

#[test]
fn a_secret_is_made_sealed_under_its_projects_organisation() {
    let account = Arc::new(Account::new());
    let (server, seen) =
        serve(bitwarden(Arc::clone(&account), |s| match (s.method.as_str(), s.path.as_str()) {
            ("GET", p) if p == format!("/api/projects/{PROJECT}") => project_in(ORG),
            ("POST", p) if p == format!("/api/organizations/{ORG}/secrets") => {
                (200, json!({ "id": MADE, "organizationId": ORG }).to_string())
            }
            _ => (500, String::new()),
        }));
    let input = json!({ "key": "API_KEY", "value": "s3cr3t value\nwith a line", "note": "for deploys", "projectId": PROJECT });
    let output = run(
        &["create"],
        &[("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", &format!("{server}/"))],
        input.to_string().as_bytes(),
    );
    assert!(output.status.success(), "{}", said(&output));
    assert_eq!(printed(&output), json!({ "id": MADE }));

    let seen = seen.lock().unwrap().clone();
    let paths: Vec<_> = seen.iter().map(|s| format!("{} {}", s.method, s.path)).collect();
    assert_eq!(
        paths,
        [
            "POST /identity/connect/token".to_owned(),
            format!("GET /api/projects/{PROJECT}"),
            format!("POST /api/organizations/{ORG}/secrets")
        ]
    );
    assert!(seen[0].body.contains(TOKEN_ID), "the token's id is the client's: {}", seen[0].body);
    assert!(
        seen[0].body.contains("api.secrets"),
        "the scope is Secrets Manager's: {}",
        seen[0].body
    );
    for request in &seen[1..] {
        assert_eq!(
            request.bearer.as_deref(),
            Some(account.jwt.as_str()),
            "{} carries the session",
            request.path
        );
    }
    let made = body_of(&seen, "POST");
    for (field, plain) in
        [("key", "API_KEY"), ("value", "s3cr3t value\nwith a line"), ("note", "for deploys")]
    {
        assert!(
            made[field].as_str().unwrap().starts_with("2."),
            "{field} is an AES-CBC-HMAC EncString"
        );
        assert_eq!(account.open(&made[field]), plain, "{field}");
    }
    assert_eq!(made["projectIds"], json!([PROJECT]));
    let whole: String = seen.iter().map(|s| s.body.as_str()).collect();
    assert!(!whole.contains("s3cr3t"), "the value never leaves in the clear");
}

#[test]
fn a_new_secret_with_no_note_has_an_empty_one() {
    let account = Arc::new(Account::new());
    let (server, seen) = serve(bitwarden(Arc::clone(&account), |s| match s.method.as_str() {
        "GET" => project_in(ORG),
        _ => (200, json!({ "id": MADE }).to_string()),
    }));
    let input = json!({ "key": "K", "value": "V", "projectId": PROJECT });
    let output = run(
        &["create"],
        &[("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", &server)],
        input.to_string().as_bytes(),
    );
    assert!(output.status.success(), "{}", said(&output));
    assert_eq!(account.open(&body_of(&seen.lock().unwrap(), "POST")["note"]), "");
}

#[test]
fn a_new_value_is_sealed_and_what_is_not_given_goes_back_as_held() {
    let account = Arc::new(Account::new());
    // Sealed once and served as it is, since each sealing has an IV of its
    // own and what goes back has to be what was held, byte for byte.
    let served = held_secret(&account);
    let held: Value = serde_json::from_str(&served).unwrap();
    let (server, seen) = serve(bitwarden(Arc::clone(&account), move |s| match s.method.as_str() {
        "GET" => (200, served.clone()),
        _ => (200, json!({ "id": SECRET }).to_string()),
    }));
    let output = run(
        &["edit", SECRET],
        &[("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", &server)],
        br#"{"value":"new value"}"#,
    );
    assert!(output.status.success(), "{}", said(&output));
    assert_eq!(printed(&output), json!({ "id": SECRET }));
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().any(|s| s.method == "GET" && s.path == format!("/api/secrets/{SECRET}")));
    let put = seen.iter().find(|s| s.method == "PUT").expect("a PUT");
    assert_eq!(put.path, format!("/api/secrets/{SECRET}"));
    let changed: Value = serde_json::from_str(&put.body).unwrap();
    assert_eq!(account.open(&changed["value"]), "new value");
    assert_eq!(changed["key"], held["key"], "the key goes back exactly as held");
    assert_eq!(changed["note"], held["note"], "the note goes back exactly as held");
    assert_eq!(changed["valueChanged"], json!(true));
    assert_eq!(changed["projectIds"], json!([PROJECT]), "the project it is in stays");
}

#[test]
fn a_key_and_a_project_change_and_the_value_does_not() {
    let account = Arc::new(Account::new());
    // Sealed once and served as it is, since each sealing has an IV of its
    // own and what goes back has to be what was held, byte for byte.
    let served = held_secret(&account);
    let held: Value = serde_json::from_str(&served).unwrap();
    let (server, seen) = serve(bitwarden(Arc::clone(&account), move |s| match s.method.as_str() {
        "GET" => (200, served.clone()),
        _ => (200, json!({ "id": SECRET }).to_string()),
    }));
    let input = json!({ "key": "DB_PASS", "note": "", "projectId": NEW_PROJECT });
    let output = run(
        &["edit", SECRET],
        &[("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", &server)],
        input.to_string().as_bytes(),
    );
    assert!(output.status.success(), "{}", said(&output));
    let changed = body_of(&seen.lock().unwrap(), "PUT");
    assert_eq!(account.open(&changed["key"]), "DB_PASS");
    assert_eq!(account.open(&changed["note"]), "", "a note emptied is a note sealed empty");
    assert_eq!(changed["value"], held["value"]);
    assert_eq!(changed["valueChanged"], json!(false));
    assert_eq!(changed["projectIds"], json!([NEW_PROJECT]));
}

#[test]
fn a_project_of_another_organisation_is_refused_before_anything_is_sent() {
    let account = Arc::new(Account::new());
    let (server, seen) = serve(bitwarden(Arc::clone(&account), |s| match s.method.as_str() {
        "GET" => project_in(OTHER_ORG),
        _ => (200, json!({ "id": MADE }).to_string()),
    }));
    let input = json!({ "key": "K", "value": "V", "projectId": PROJECT });
    let output = run(
        &["create"],
        &[("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", &server)],
        input.to_string().as_bytes(),
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(said(&output), "This access token's organisation does not hold that project.");
    assert!(
        seen.lock().unwrap().iter().all(|s| s.method != "POST" || s.path.starts_with("/identity"))
    );
}

#[test]
fn a_secret_it_cannot_see_is_said_and_nothing_is_changed() {
    let account = Arc::new(Account::new());
    let (server, seen) = serve(bitwarden(Arc::clone(&account), |_| (404, String::new())));
    let output = run(
        &["edit", SECRET],
        &[("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", &server)],
        br#"{"value":"v"}"#,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        said(&output),
        "This access token cannot see that secret, or there is no such thing."
    );
    assert!(seen.lock().unwrap().iter().all(|s| s.method != "PUT"));
}

#[test]
fn a_secret_it_may_not_change_is_said() {
    let account = Arc::new(Account::new());
    let answer_account = Arc::clone(&account);
    let (server, _) = serve(bitwarden(Arc::clone(&account), move |s| match s.method.as_str() {
        "GET" => (200, held_secret(&answer_account)),
        _ => (403, String::new()),
    }));
    let output = run(
        &["edit", SECRET],
        &[("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", &server)],
        br#"{"value":"v"}"#,
    );
    assert_eq!(said(&output), "This access token may not change that secret.");
}

#[test]
fn a_token_the_identity_server_refuses_is_said() {
    let account = Account::new();
    let (server, seen) =
        serve(Box::new(|_| (400, json!({ "error": "invalid_client" }).to_string())));
    let output = run(
        &["edit", SECRET],
        &[("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", &server)],
        br#"{"value":"v"}"#,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        said(&output),
        "Bitwarden did not take the access token. It may have been revoked or have expired."
    );
    assert_eq!(seen.lock().unwrap().len(), 1, "nothing is asked of the API");
}

/// The arguments, the environment, stdin and the sentence said.
type Case<'a> = (&'a [&'a str], Vec<(&'a str, &'a str)>, Vec<u8>, &'a str);

#[test]
fn refusals_before_the_server_send_nothing() {
    let account = Account::new();
    let (server, seen) = serve(Box::new(|_| (500, String::new())));
    let cases: [Case; 5] = [
        (
            &["edit", SECRET],
            vec![("BWS_ACCESS_TOKEN", "0.not-a-token"), ("BWS_SERVER_URL", &server)],
            br#"{"value":"v"}"#.to_vec(),
            "The access token kept here is not one Secrets Manager gives, so give one again.",
        ),
        (
            &["edit", SECRET],
            vec![("BWS_SERVER_URL", &server)],
            br#"{"value":"v"}"#.to_vec(),
            "There is no Secrets Manager access token kept here, so give one first.",
        ),
        (
            &["create"],
            vec![("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", &server)],
            vec![b'"'; (1 << 20) + 1],
            "The secret is too long to send.",
        ),
        (
            &["create"],
            vec![("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", &server)],
            br#"{"key":"K","value":"V"}"#.to_vec(),
            "A new secret needs a project.",
        ),
        (
            &["edit", SECRET],
            vec![("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", "ftp://example.org")],
            br#"{"value":"v"}"#.to_vec(),
            "The Secrets Manager server is not an http or https address.",
        ),
    ];
    for (args, env, input, why) in cases {
        let output = run(args, &env, &input);
        assert_eq!(output.status.code(), Some(1), "{why}");
        assert_eq!(said(&output), why);
        assert!(output.stdout.is_empty(), "{why}: nothing on stdout");
    }
    assert!(seen.lock().unwrap().is_empty(), "no case reached the server");
}

#[test]
fn a_server_not_there_is_said() {
    let account = Account::new();
    // A port bound and let go: nothing listens there.
    let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let output = run(
        &["edit", SECRET],
        &[("BWS_ACCESS_TOKEN", &account.token), ("BWS_SERVER_URL", &format!("http://{gone}"))],
        br#"{"value":"v"}"#,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(said(&output), "Could not reach the Secrets Manager server.");
}

#[test]
fn no_certificate_authorities_is_said_as_such() {
    let account = Account::new();
    let (server, seen) = serve(Box::new(|_| (500, String::new())));
    // rustls-native-certs reads these two alone where either is set, so a
    // file of none and a directory of none are a system with no
    // authorities.
    let dir = std::env::temp_dir().join(format!("jayos-bitwarden-sm-no-ca-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("none.pem");
    std::fs::write(&file, "").unwrap();
    let output = run(
        &["edit", SECRET],
        &[
            ("BWS_ACCESS_TOKEN", &account.token),
            ("BWS_SERVER_URL", &server),
            ("SSL_CERT_FILE", file.to_str().unwrap()),
            ("SSL_CERT_DIR", dir.to_str().unwrap()),
        ],
        br#"{"value":"v"}"#,
    );
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        said(&output),
        "The system's certificate authorities could not be read, so no server can be trusted. They come with ca-certificates (pacman -S ca-certificates)."
    );
    assert!(seen.lock().unwrap().is_empty());
}
