//! What Hyprland says of the desktop: which window is in front, whose it is
//! and where, and whether the session is locked.
//!
//! ASKED OF HYPRLAND ITSELF, over its own sockets, and not told by the shell:
//! the shell knows both, and a mistake in it would then be a password written
//! under a window nobody looks at. Both come in one answer, so that they are
//! of one moment.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::Deserialize;

/// The question of both at once, each answer a value of its own.
const QUESTION: &[u8] = b"[[BATCH]]j/locked;j/activewindow";
/// What stands between the two answers.
const BETWEEN: &str = "\n\n\n";
/// The most an answer is read for: a title is a few thousand letters at most.
const MOST: u64 = 256 * 1024;
/// How long Hyprland is waited for. It answers in less than a millisecond, or
/// is busy with something that a pill can wait for.
const LONGEST: Duration = Duration::from_millis(300);

/// The window in front, of a session that is not locked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Front {
    /// Hyprland's own name for it, which no other window has.
    pub address: String,
    pub pid: u32,
    pub title: String,
    pub at: [i32; 2],
    pub size: [i32; 2],
    mapped: bool,
    hidden: bool,
    xwayland: bool,
}

#[derive(Default, Deserialize)]
struct Locked {
    locked: Option<bool>,
}

/// Where Hyprland's two sockets are.
#[derive(Debug, Clone)]
pub struct Hyprland {
    dir: PathBuf,
}

impl Hyprland {
    /// The one this session is in, or None outside of one.
    pub fn here() -> Option<Self> {
        let run = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty())?;
        let which = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").filter(|v| !v.is_empty())?;
        Some(Self { dir: PathBuf::from(run).join("hypr").join(which) })
    }

    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The window in front, or None where the session is locked, where there
    /// is none, where it is one this has nothing to do with, and where
    /// Hyprland did not say.
    pub fn front(&self) -> Option<Front> {
        let by = Instant::now() + LONGEST;
        let mut stream = UnixStream::connect(self.dir.join(".socket.sock")).ok()?;
        stream.set_write_timeout(Some(LONGEST)).ok()?;
        stream.write_all(QUESTION).ok()?;
        let mut said = Vec::new();
        let mut part = [0; 4096];
        loop {
            let left = by.saturating_duration_since(Instant::now());
            if left.is_zero() || said.len() as u64 > MOST {
                return None;
            }
            stream.set_read_timeout(Some(left)).ok()?;
            match stream.read(&mut part).ok()? {
                0 => break,
                n => said.extend_from_slice(&part[..n]),
            }
        }
        read(std::str::from_utf8(&said).ok()?)
    }

    /// Calls `moved` at each thing that happens on the desktop, for as long as
    /// Hyprland runs. What happened is not read: which window is in front, and
    /// under what title, is asked for anew.
    pub fn follow(&self, moved: impl Fn()) {
        let Ok(mut events) = UnixStream::connect(self.dir.join(".socket2.sock")) else { return };
        let mut part = [0; 4096];
        while matches!(events.read(&mut part), Ok(n) if n > 0) {
            moved();
        }
    }
}

/// Two answers as one: no window where the session is locked, or where
/// whether it is was not said.
fn read(said: &str) -> Option<Front> {
    let (locked, front) = said.split_once(BETWEEN)?;
    if serde_json::from_str::<Locked>(locked).ok()?.locked != Some(false) {
        return None;
    }
    let front: Front = serde_json::from_str(front).ok()?;
    let fine = front.mapped
        && !front.hidden
        // XWayland's windows can be read, typed into and drawn over by any
        // other of them.
        && !front.xwayland
        && front.pid > 1
        && !front.address.is_empty();
    fine.then_some(front)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: &str = r#"{
    "address": "0x55d0c0ffee00",
    "mapped": true,
    "hidden": false,
    "visible": true,
    "acceptsInput": true,
    "at": [20, 60],
    "size": [1240, 900],
    "workspace": { "address": "0x1", "id": 1, "type": "numbered", "name": "1" },
    "class": "zen",
    "title": "Sign in \"now\"\n\n\n — Zen Browser",
    "pid": 4242,
    "xwayland": false,
    "fullscreen": 0
}"#;

    fn said(locked: &str, window: &str) -> Option<Front> {
        read(&format!("{{\n    \"locked\": {locked}\n}}\n{BETWEEN}{window}"))
    }

    #[test]
    fn both_answers_are_read_as_hyprland_writes_them() {
        let front = said("false", WINDOW).unwrap();
        assert_eq!(front.address, "0x55d0c0ffee00");
        assert_eq!((front.pid, front.at, front.size), (4242, [20, 60], [1240, 900]));
        assert!(front.title.ends_with("— Zen Browser"));
    }

    #[test]
    fn a_locked_session_has_no_window_in_front() {
        assert_eq!(said("true", WINDOW), None);
        // Nor one that does not say whether it is.
        for locked in ["null", "\"no\"", "0", ""] {
            assert_eq!(said(locked, WINDOW), None, "{locked}");
        }
        assert_eq!(read(&format!("{{}}{BETWEEN}{WINDOW}")), None);
        assert_eq!(read(&format!("unknown request{BETWEEN}{WINDOW}")), None);
        assert_eq!(read(WINDOW), None);
        assert_eq!(read(""), None);
    }

    #[test]
    fn a_window_this_has_nothing_to_do_with_is_none() {
        for (from, to) in [
            ("\"xwayland\": false", "\"xwayland\": true"),
            ("\"mapped\": true", "\"mapped\": false"),
            ("\"hidden\": false", "\"hidden\": true"),
            ("\"pid\": 4242", "\"pid\": -1"),
            ("\"pid\": 4242", "\"pid\": 1"),
            ("\"address\": \"0x55d0c0ffee00\",", ""),
        ] {
            assert!(WINDOW.contains(from));
            assert_eq!(said("false", &WINDOW.replacen(from, to, 1)), None, "{to}");
        }
        assert_eq!(said("false", "{}"), None);
    }
}
