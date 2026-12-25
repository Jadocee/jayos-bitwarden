//! The helper with the package's own command behind it, `fill-login` of
//! src/jayos-bitwarden, where every other test has one made up: what the one
//! prints is what the other reads, to the byte, and what each status of the
//! one means is what the other says of it. The `bw` behind that is made up.
#![cfg(debug_assertions)]

mod made;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use made::{LOGIN, Made, PASSWORD, Page, show};
use serde_json::{Value as Json, json};

const REAL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/jayos-bitwarden");
const FIREFOX: &str = "Sign in — Mozilla Firefox";
const MASTER: &str = "correct horse 7f";

/// The one login there is, and one master password.
const BW: &str = r#"#!/usr/bin/env bash
d="${0%/*}"
printf '%s\n' "$*" >> "$d/asked"
case "$1" in
    get) [[ "$BW_SESSION" == KEY ]] || { echo "Vault is locked." >&2; exit 1; }
         cat "$d/item.json" ;;
    unlock) IFS= read -r typed
            [[ "$typed" == "$(cat "$d/master")" ]] || { echo "Invalid master password." >&2; exit 1; }
            echo ANOTHERKEY ;;
esac
"#;

/// The command runs in bash and reads bw's answers with jq.
fn it_can_run() -> bool {
    let there = |program: &str| {
        let mut run = Command::new(program);
        run.arg("--version").stdout(Stdio::null()).stderr(Stdio::null());
        run.status().is_ok_and(|status| status.success())
    };
    let missing: Vec<&str> = ["bash", "jq"].into_iter().filter(|one| !there(one)).collect();
    if !missing.is_empty() {
        made::skip(&format!(
            "the package's own command behind the helper not exercised: no {}",
            missing.join(", ")
        ));
    }
    missing.is_empty()
}

/// A desktop whose vault is the real command, over a `bw` with `item` in it.
fn with_the_command(item: &Json) -> Made {
    let dir = made::directory();
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("bw"), BW).unwrap();
    fs::set_permissions(bin.join("bw"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(bin.join("item.json"), item.to_string()).unwrap();
    fs::write(bin.join("master"), MASTER).unwrap();
    let state = dir.join("run/quickshell/bitwarden");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    fs::write(state.join("session"), format!("{}\nKEY\n", now + 3600)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let made = Made::started(&dir, &state.join("fill"), |helper| {
        helper
            .env("PATH", path)
            .env("HOME", &dir)
            .env("BITWARDENCLI_APPDATA_DIR", &dir)
            .env_remove("BW_LOCK_ON")
            .env_remove("XDG_STATE_HOME");
    });
    let data = r#"{"user_made-up_token_accessToken":"t"}"#;
    fs::write(dir.join("data.json"), data).unwrap();
    // By a link, as a command in /usr/bin that is somewhere else is.
    fs::remove_file(dir.join("vault")).unwrap();
    symlink(Path::new(REAL).canonicalize().unwrap(), dir.join("vault")).unwrap();
    made
}

fn item(password: &str, reprompt: u8) -> Json {
    json!({
        "id": LOGIN, "type": 1, "name": "First National", "reprompt": reprompt,
        "login": {
            "username": "me \"at\" the b\u{e4}nk", "password": password, "totp": "JBSWY3DPEHPK3PXP",
            "uris": [{ "uri": "https://bank.test", "match": null }],
        },
    })
}

/// How a press with this shown for it ends, and everything written by then.
fn pressed(made: &mut Made, with: Option<&str>) -> (Json, Vec<(String, String)>) {
    made.begin();
    let browser = show(made, FIREFOX, Page::signin(FIREFOX, "https://bank.test/login"));
    let offer = made.offer();
    std::thread::sleep(Duration::from_millis(600));
    let (how, typed) = (with.map(|_| "master"), with.is_some());
    made.tell(&json!({ "press": {
        "offer": offer["number"], "id": LOGIN, "from": "pill", "with": how, "typed": typed,
    } }));
    if let Some(typed) = with {
        made.tell_line(typed);
    }
    let ended = made.ended_with();
    (ended, browser.change(|page| page.written.clone()))
}

#[test]
fn what_the_command_prints_is_what_is_written() {
    if !it_can_run() {
        return;
    }
    let odd = "  p\"a\\s's $HOME %s\tw\u{f6}rd \u{1f511}\n{\"uris\":[]}\n";
    for password in [PASSWORD, odd] {
        let mut made = with_the_command(&item(password, 0));
        let (ended, written) = pressed(&mut made, None);
        assert_eq!(ended["why"], "filled", "{ended}");
        let name = "me \"at\" the b\u{e4}nk".to_string();
        assert_eq!(written, [("n".into(), name), ("x".into(), password.into())]);
        assert_eq!(made.file("bin/asked"), format!("get item {LOGIN}\n"));
        assert_eq!(made.file("stderr"), "");
    }
}

/// Each status the command has of its own, in its own words.
#[test]
fn what_the_command_will_not_give_is_said_as_it_says_it() {
    if !it_can_run() {
        return;
    }
    let none = |what: &str, with: Option<&str>, item: Json, why: &str, says: &str| {
        let mut made = with_the_command(&item);
        if what == "a locked vault" {
            fs::remove_file(made.dir.join("run/quickshell/bitwarden/session")).unwrap();
        }
        let (ended, written) = pressed(&mut made, with);
        assert_eq!((&ended["why"], &ended["says"]), (&json!(why), &json!(says)), "{what}");
        assert!(written.is_empty(), "{what}");
    };
    let asks = "This item asks for your master password again.";
    none("an item that asks", None, item(PASSWORD, 1), "asks", asks);
    none("asked, and typed as nothing", Some(""), item(PASSWORD, 1), "asks", asks);
    let wrong = "That is not the master password for this account.";
    none("a wrong one", Some("wrong"), item(PASSWORD, 1), "wrong", wrong);
    let empty = "That login has no password saved.";
    let locked = "The vault has locked, so unlock it to go on.";
    none("a login with no password", None, item("", 0), "failed", empty);
    none("a locked vault", None, item(PASSWORD, 0), "failed", locked);

    let mut made = with_the_command(&item(PASSWORD, 1));
    let (ended, written) = pressed(&mut made, Some(MASTER));
    assert_eq!((&ended["why"], written.len()), (&json!("filled"), 2), "{ended}");
    // What was typed is in nothing that was run, and nothing is left of it.
    assert!(!made.file("bin/asked").contains(MASTER));
    let left: Vec<_> = fs::read_dir(made.dir.join("run/quickshell/bitwarden")).unwrap().collect();
    let left: Vec<_> = left.into_iter().map(|one| one.unwrap().file_name()).collect();
    assert_eq!(left.len(), 2, "{left:?}: the session and the socket");
}
