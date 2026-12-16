//! jayos-bitwarden-sm as packaged, built in the release profile: an http
//! server refused before anything is sent, since the SDK's client there
//! speaks https alone. tests/server.rs runs the rest against a server of
//! its own, in a debug build, where http is taken.
#![cfg(not(debug_assertions))]

use std::io::Write;
use std::net::TcpListener;
use std::process::{Command, Stdio};

#[test]
fn a_plain_http_server_is_refused_and_nothing_is_sent() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let mut child = Command::new(env!("CARGO_BIN_EXE_jayos-bitwarden-sm"))
        .args(["edit", "5f3b9a10-3333-4000-8000-000000000001"])
        .env_clear()
        .env(
            "BWS_ACCESS_TOKEN",
            "0.9d8c7b6a-4444-4000-8000-000000000001.secret:AQIDBAUGBwgJCgsMDQ4PEA==",
        )
        .env("BWS_SERVER_URL", &server)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(br#"{"value":"v"}"#);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).trim(),
        "The Secrets Manager server has to be an https address."
    );
    assert!(output.stdout.is_empty());
    assert!(listener.accept().is_err(), "nothing connected to the server");
}
