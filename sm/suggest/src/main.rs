//! jayos-bitwarden-suggest: which of a vault's items belong to the window a
//! person came from, for jayos-bitwarden's `suggest`. src/lib.rs says how, and
//! src/rule.rs holds what is asked and answered.
//!
//!   jayos-bitwarden-suggest [<bw's data file>]
//!       stdin: one JSON object, the window, the items and what was learned;
//!       stdout: one JSON object, the answer.
//!
//! It exits 0 with an answer, which is an empty one where nothing is known;
//! 2 where what came on stdin is not that object, and 1 where stdin could not
//! be read or the answer not written, each with a sentence on stderr. No
//! secret comes to it or leaves it, and it runs nothing.

use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use jayos_bitwarden_suggest::rule::{self, Ask, Machine};
use jayos_bitwarden_suggest::suffix::{self, Suffixes};
use jayos_bitwarden_suggest::{atspi, equal};

/// The most stdin is read for: ten thousand items' addresses are a tenth of
/// it.
const MAX_INPUT: u64 = 32 * 1024 * 1024;

/// How long the whole of it may take: a list waits for it, and a browser that
/// has hung answers nothing.
const LONGEST: Duration = Duration::from_millis(400);

fn say(status: u8, why: &str) -> ExitCode {
    eprintln!("{why}");
    ExitCode::from(status)
}

fn main() -> ExitCode {
    let by = Instant::now() + LONGEST;
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if args.len() > 1 {
        return say(2, "usage: jayos-bitwarden-suggest [<bw's data file>]");
    }

    let mut input = Vec::new();
    if let Err(e) = std::io::stdin().take(MAX_INPUT + 1).read_to_end(&mut input) {
        return say(1, &format!("stdin could not be read: {e}"));
    }
    if input.len() as u64 > MAX_INPUT {
        return say(2, "What came on stdin is too long.");
    }
    let ask: Ask = match serde_json::from_slice(&input) {
        Ok(ask) => ask,
        // Where in it, and never what: it names every site of a vault.
        Err(e) => {
            return say(
                2,
                &format!(
                    "What came on stdin is not a window and its items: line {}, column {}.",
                    e.line(),
                    e.column()
                ),
            );
        }
    };
    drop(input);

    let machine = Machine {
        proc: Path::new("/proc"),
        suffixes: Suffixes::read(Path::new(suffix::LIST)).unwrap_or_default(),
        equal: args.first().map(|file| equal::read(Path::new(file))).unwrap_or_default(),
        session: atspi::session_bus(),
        by,
    };
    let answer = rule::answer(&ask, &machine);
    let text = match serde_json::to_string(&answer) {
        Ok(text) => text,
        Err(e) => return say(1, &format!("The answer could not be written: {e}")),
    };
    let mut out = std::io::stdout().lock();
    match writeln!(out, "{text}").and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => say(1, &format!("The answer could not be written: {e}")),
    }
}
