//! jayos-bitwarden-unlock as jayos-bitwarden runs it: the PIN and the session
//! key on stdin, the key back on stdout, and a status that says what
//! happened, at the cost the program derives at. The face's verbs are run by
//! src/face.rs's tests behind a stand-in PAM and keyring, since this one
//! would reach the person's own keyring and camera.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn dir() -> Dir {
    let mut tag = [0u8; 8];
    getrandom::fill(&mut tag).unwrap();
    let path = std::env::temp_dir()
        .join(format!("jayos-bitwarden-unlock-program-{}", u64::from_ne_bytes(tag)));
    fs::create_dir(&path).unwrap();
    Dir(path)
}

fn run(args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_jayos-bitwarden-unlock"))
        .args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(stdin);
    child.wait_with_output().unwrap()
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_string()
}

#[test]
fn a_pin_set_seals_and_opens_and_five_wrong_ones_wipe() {
    let d = dir();
    let (record, sealed, tries) = (d.0.join("pin"), d.0.join("sealed"), d.0.join("pin-tries"));
    let set = run(&["pin-set", s(&record), s(&tries)], b"8642\n");
    assert_eq!(set.status.code(), Some(0), "{}", said(&set));
    assert!(set.stdout.is_empty());
    let kept: serde_json::Value = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    assert_eq!(kept["memoryKiB"], 192 * 1024);
    assert_eq!(kept["iterations"], 3);
    assert_eq!(kept["parallelism"], 1);

    let seal = run(&["seal", s(&record), s(&sealed), s(&tries)], b"the-session-key\n");
    assert_eq!(seal.status.code(), Some(0), "{}", said(&seal));
    assert!(!fs::read(&sealed).unwrap().windows(15).any(|w| w == b"the-session-key"));

    let open = run(&["open", s(&record), s(&sealed), s(&tries), "5"], b"8642\n");
    assert_eq!(open.status.code(), Some(0), "{}", said(&open));
    assert_eq!(open.stdout, b"the-session-key", "the key alone, with no newline");

    for left in [4, 3, 2, 1] {
        let wrong = run(&["open", s(&record), s(&sealed), s(&tries), "5"], b"1111\n");
        assert_eq!(wrong.status.code(), Some(6));
        assert!(wrong.stdout.is_empty());
        let sentence = if left == 1 {
            "That is not the PIN. One try is left.".to_string()
        } else {
            format!("That is not the PIN. {left} tries are left.")
        };
        assert_eq!(said(&wrong), sentence);
        assert_eq!(fs::read_to_string(&tries).unwrap().trim(), (5 - left).to_string());
    }
    let last = run(&["open", s(&record), s(&sealed), s(&tries), "5"], b"1111\n");
    assert_eq!(last.status.code(), Some(5));
    assert!(!sealed.exists());
    assert!(record.exists());
    let none = run(&["open", s(&record), s(&sealed), s(&tries), "5"], b"8642\n");
    assert_eq!(none.status.code(), Some(4));
}

#[test]
fn what_is_not_a_pin_or_a_key_is_refused_before_anything_is_written() {
    let d = dir();
    let (record, sealed, tries) = (d.0.join("pin"), d.0.join("sealed"), d.0.join("pin-tries"));
    assert_eq!(run(&["pin-set", s(&record), s(&tries)], b"12\n").status.code(), Some(2));
    assert!(!record.exists());
    assert_eq!(run(&["seal", s(&record), s(&sealed), s(&tries)], b"k").status.code(), Some(3));
    assert_eq!(
        run(&["open", s(&record), s(&sealed), s(&tries), "5"], b"1234\n").status.code(),
        Some(3)
    );
    assert_eq!(run(&["pin-set", s(&record), s(&tries)], b"1234\n").status.code(), Some(0));
    assert_eq!(run(&["seal", s(&record), s(&sealed), s(&tries)], b"").status.code(), Some(2));
    assert_eq!(
        run(&["open", s(&record), s(&sealed), s(&tries), "5"], b"1234\n").status.code(),
        Some(4)
    );
    assert_eq!(
        run(&["open", s(&record), s(&sealed), s(&tries), "0"], b"1234\n").status.code(),
        Some(2)
    );
    assert_eq!(run(&["open", s(&record), s(&sealed), s(&tries)], b"1234\n").status.code(), Some(2));
    assert_eq!(run(&["frobnicate"], b"").status.code(), Some(2));
    assert_eq!(run(&[], b"").status.code(), Some(2));
    assert_eq!(run(&["face-put", "soon"], b"k").status.code(), Some(2));
}

#[test]
fn a_try_is_spent_before_argon2_has_run() {
    // A run killed while Argon2 works -- the way to try a PIN for free, were
    // the count written after -- has spent its try: the count is on the disk
    // long before a derivation at the program's cost could have ended.
    let d = dir();
    let (record, sealed, tries) = (d.0.join("pin"), d.0.join("sealed"), d.0.join("pin-tries"));
    assert_eq!(run(&["pin-set", s(&record), s(&tries)], b"8642\n").status.code(), Some(0));
    assert_eq!(run(&["seal", s(&record), s(&sealed), s(&tries)], b"key\n").status.code(), Some(0));
    let started = Instant::now();
    let mut child = Command::new(env!("CARGO_BIN_EXE_jayos-bitwarden-unlock"))
        .args(["open", s(&record), s(&sealed), s(&tries), "5"])
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"1111\n").unwrap();
    while !tries.exists() {
        assert!(started.elapsed() < Duration::from_secs(10), "no try was ever counted");
        std::thread::sleep(Duration::from_millis(1));
    }
    let counted_at = started.elapsed();
    let _ = child.kill();
    let _ = child.wait();
    assert!(
        counted_at < Duration::from_millis(150),
        "the try was counted {counted_at:?} in, which is after Argon2 ran"
    );
    assert_eq!(fs::read_to_string(&tries).unwrap().trim(), "1");
}
