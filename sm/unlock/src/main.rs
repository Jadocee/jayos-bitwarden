//! jayos-bitwarden-unlock: the steps of jayos-bitwarden's PIN and face
//! unlock that hold a secret, each a verb. src/lib.rs says how they work.
//!
//!   jayos-bitwarden-unlock pin-set <record> <tries>     stdin: the PIN
//!   jayos-bitwarden-unlock seal <record> <sealed> <tries>
//!                                                       stdin: the session key
//!   jayos-bitwarden-unlock open <record> <sealed> <tries> <limit>
//!                                                       stdin: the PIN;
//!                                                       stdout: the session key
//!   jayos-bitwarden-unlock face-put <seconds>           stdin: the session key
//!   jayos-bitwarden-unlock face-has
//!   jayos-bitwarden-unlock face-get <service>           stdout: the session key
//!   jayos-bitwarden-unlock face-drop
//!   jayos-bitwarden-unlock offline-make                 stdout: a new offline
//!                                                       key pair, as JSON
//!   jayos-bitwarden-unlock offline-bind <keyfile> <id>  stdin: the vault's
//!                                                       private half
//!   jayos-bitwarden-unlock offline-seal <keyfile> <out> stdin: the private
//!                                                       half, a line, then an
//!                                                       item's JSON
//!   jayos-bitwarden-unlock offline-open <held>...       stdin: the private
//!                                                       half; stdout: a line
//!                                                       of JSON each
//!
//! jayos-bitwarden names every path, so that where the files are is its to
//! say, once, beside its session's. Each verb exits 0 having done what it
//! says, and otherwise with a status that says why, and a sentence on
//! stderr: 1 anything else, 2 what was given is not what the verb takes, 3
//! no PIN record, 4 no sealed session, 5 the last wrong PIN, the sealed
//! session wiped, 6 a wrong PIN, 7 a right PIN whose sealed session did not
//! open, and wiped, 8 no key held for a face, 9 a face not recognised, 10 no
//! face service; face-has exits 0 or 8 and says nothing; and from 1.5.0, 11
//! the offline key's file is not the vault's (offline-bind has written it
//! again, offline-seal has sealed nothing), 12 no offline key, 13 a held key
//! that did not open. A secret is never an argument: the PIN, the session
//! key and the offline key's private half come on stdin, and the session key
//! leaves on stdout with no newline after it, a held key's item in
//! offline-open's lines. src/offline.rs says what the offline verbs keep.

use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

use jayos_bitwarden_unlock::keyring::{self, Keyring, UserKeyring};
use jayos_bitwarden_unlock::{face, offline, pam, pin};
use zeroize::Zeroizing;

/// The most stdin is read for: a PIN is at most 64 characters and a session
/// key under a hundred bytes, so past this is no input of this program's.
const MAX_INPUT: u64 = 16 * 1024;

/// Where Linux-PAM reads its services.
const PAM_DIR: &str = "/etc/pam.d";

fn stdin() -> Result<Zeroizing<Vec<u8>>, String> {
    stdin_up_to(MAX_INPUT)
}

/// stdin, at most `most` bytes: offline-seal's item can be larger than a PIN
/// or a session key.
fn stdin_up_to(most: u64) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut input = Zeroizing::new(Vec::new());
    std::io::stdin()
        .take(most + 1)
        .read_to_end(&mut input)
        .map_err(|e| format!("stdin could not be read: {e}"))?;
    if input.len() as u64 > most {
        return Err("What came on stdin is too long.".into());
    }
    Ok(input)
}

/// The session key on stdin: all of it, without the newline a line ends in.
fn session_from(input: &[u8]) -> Result<&[u8], String> {
    let key = input.strip_suffix(b"\n").unwrap_or(input);
    if key.is_empty() || key.len() > 4096 || key.iter().any(|b| b.is_ascii_control()) {
        return Err("There was no session key on stdin.".into());
    }
    Ok(key)
}

fn say(status: u8, why: &str) -> ExitCode {
    eprintln!("{why}");
    ExitCode::from(status)
}

fn give(key: &[u8]) -> ExitCode {
    let mut out = std::io::stdout().lock();
    match out.write_all(key).and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => say(1, &format!("The session key could not be written: {e}")),
    }
}

fn usage() -> ExitCode {
    say(
        2,
        "usage: jayos-bitwarden-unlock pin-set <record> <tries> | seal <record> <sealed> <tries> \
         | open <record> <sealed> <tries> <limit> | face-put <seconds> | face-has \
         | face-get <service> | face-drop | offline-make | offline-bind <keyfile> <id> \
         | offline-seal <keyfile> <out> | offline-open <held>...",
    )
}

fn pin_failed(failure: &pin::Failure) -> ExitCode {
    say(failure.status(), &failure.sentence())
}

fn offline_failed(failure: &offline::Failure) -> ExitCode {
    say(failure.status(), &failure.sentence())
}

/// The offline verbs: src/offline.rs says what each keeps and why.
fn offline_verb(verb: &str, rest: &[&str]) -> ExitCode {
    match (verb, rest) {
        ("offline-make", []) => match offline::make() {
            Ok(pair) => {
                let text = Zeroizing::new(format!(
                    "{{\"privateKey\":\"{}\",\"publicKey\":\"{}\"}}",
                    pair.private.as_str(),
                    pair.public
                ));
                give(text.as_bytes())
            }
            Err(why) => say(1, &why),
        },
        ("offline-bind", [keyfile, id]) => {
            let input = match stdin() {
                Ok(input) => input,
                Err(why) => return say(1, &why),
            };
            let secret = match offline::private_from(&input) {
                Ok(secret) => secret,
                Err(failure) => return offline_failed(&failure),
            };
            match offline::bind(Path::new(keyfile), id, &secret) {
                Ok(offline::Bound::Same | offline::Bound::Written) => ExitCode::SUCCESS,
                Ok(offline::Bound::Changed) => say(
                    offline::Failure::Changed.status(),
                    "The offline key's public half on this computer was not the one the vault holds, \
                     so it is written again from the vault.",
                ),
                Err(failure) => offline_failed(&failure),
            }
        }
        ("offline-seal", [keyfile, out]) => {
            let mut input = match stdin_up_to(offline::MAX_ITEM as u64 + 128) {
                Ok(input) => input,
                Err(why) => return say(2, &why),
            };
            match offline::seal_held(Path::new(keyfile), Path::new(out), &mut input) {
                Ok(()) => ExitCode::SUCCESS,
                Err(failure) => offline_failed(&failure),
            }
        }
        ("offline-open", held) if !held.is_empty() => {
            let input = match stdin() {
                Ok(input) => input,
                Err(why) => return say(1, &why),
            };
            let secret = match offline::private_from(&input) {
                Ok(secret) => secret,
                Err(failure) => return offline_failed(&failure),
            };
            open_each(&secret, held)
        }
        _ => usage(),
    }
}

/// Each held key opened, a line of JSON each on stdout, in the order given:
/// `{"held":<name>,"item":<its item>}`, or `{"held":<name>,"opened":false}`
/// for one that does not open, whose status is then 13 once every other is
/// written. The name is the file's own without `.sealed`. The item is written
/// as it was sealed, one JSON object, checked so when it was, and never
/// through a JSON value that would keep a copy unwiped.
fn open_each(secret: &x25519_dalek::StaticSecret, held: &[&str]) -> ExitCode {
    let mut out = std::io::stdout().lock();
    let mut all = true;
    for path in held {
        let path = Path::new(path);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let name = name.strip_suffix(".sealed").unwrap_or(&name).to_string();
        let name_json = serde_json::to_string(&name).unwrap_or_else(|_| "\"\"".into());
        let opened = jayos_bitwarden_unlock::files::read(path)
            .ok()
            .flatten()
            .and_then(|sealed| offline::open_held(secret, &sealed).ok());
        let written = match opened {
            Some(item) => {
                let mut line =
                    Zeroizing::new(Vec::with_capacity(item.len() + name_json.len() + 24));
                line.extend_from_slice(b"{\"held\":");
                line.extend_from_slice(name_json.as_bytes());
                line.extend_from_slice(b",\"item\":");
                line.extend_from_slice(&item);
                line.extend_from_slice(b"}\n");
                out.write_all(&line)
            }
            None => {
                all = false;
                writeln!(out, "{{\"held\":{name_json},\"opened\":false}}")
            }
        };
        if let Err(e) = written {
            return say(1, &format!("A held key could not be written: {e}"));
        }
    }
    if out.flush().is_err() {
        return say(1, "The held keys could not be written.");
    }
    if all { ExitCode::SUCCESS } else { offline_failed(&offline::Failure::Unopened) }
}

fn main() -> ExitCode {
    // Undumpable, so that no core file is written of a process holding a
    // PIN or a session key, and no other process of the person's that is not
    // root may attach to it with ptrace and read one.
    // SAFETY: PR_SET_DUMPABLE takes an integer and touches no memory of ours.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["pin-set", record, tries] => {
            let input = match stdin() {
                Ok(input) => input,
                Err(why) => return say(1, &why),
            };
            let pin = match pin::pin_from(&input) {
                Ok(pin) => pin,
                Err(failure) => return pin_failed(&failure),
            };
            match pin::set(Path::new(record), Path::new(tries), &pin, pin::COST) {
                Ok(()) => ExitCode::SUCCESS,
                Err(failure) => pin_failed(&failure),
            }
        }
        ["seal", record, sealed, tries] => {
            let input = match stdin() {
                Ok(input) => input,
                Err(why) => return say(1, &why),
            };
            let key = match session_from(&input) {
                Ok(key) => key,
                Err(why) => return say(2, &why),
            };
            match pin::seal(Path::new(record), Path::new(sealed), Path::new(tries), key) {
                Ok(()) => ExitCode::SUCCESS,
                Err(failure) => pin_failed(&failure),
            }
        }
        ["open", record, sealed, tries, limit] => {
            let Ok(limit) = limit.parse::<u32>() else { return usage() };
            if !(1..=100).contains(&limit) {
                return usage();
            }
            let input = match stdin() {
                Ok(input) => input,
                Err(why) => return say(1, &why),
            };
            let pin = match pin::pin_from(&input) {
                Ok(pin) => pin,
                Err(failure) => return pin_failed(&failure),
            };
            match pin::open(
                Path::new(record),
                Path::new(sealed),
                Path::new(tries),
                &pin,
                limit,
                pin::COST,
            ) {
                Ok(key) => give(&key),
                Err(failure) => pin_failed(&failure),
            }
        }
        [verb @ ("offline-make" | "offline-bind" | "offline-seal" | "offline-open"), rest @ ..] => {
            offline_verb(verb, rest)
        }
        [verb @ ("face-put" | "face-has" | "face-get" | "face-drop"), rest @ ..] => {
            let ring = match UserKeyring::new(keyring::NAME) {
                Ok(ring) => ring,
                Err(e) => return say(1, &e.to_string()),
            };
            match (*verb, rest) {
                ("face-put", [seconds]) => {
                    let Ok(seconds) = seconds.parse::<u32>() else { return usage() };
                    let input = match stdin() {
                        Ok(input) => input,
                        Err(why) => return say(1, &why),
                    };
                    let key = match session_from(&input) {
                        Ok(key) => key,
                        Err(why) => return say(2, &why),
                    };
                    match ring.put(key, seconds) {
                        Ok(()) => ExitCode::SUCCESS,
                        Err(e) => {
                            say(1, &format!("The kernel's keyring did not take the key: {e}"))
                        }
                    }
                }
                ("face-has", []) => {
                    if ring.has() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(8)
                    }
                }
                ("face-drop", []) => match ring.forget() {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(e) => {
                        say(1, &format!("The kernel's keyring did not let go of the key: {e}"))
                    }
                },
                ("face-get", [service]) => {
                    let who = match pam::user_name() {
                        Ok(who) => who,
                        Err(why) => return say(1, &why),
                    };
                    match face::unlock(&ring, &pam::LinuxPam, Path::new(PAM_DIR), service, 0, &who)
                    {
                        Ok(key) => give(&key),
                        Err(failure) => say(failure.status(), &failure.sentence()),
                    }
                }
                _ => usage(),
            }
        }
        _ => usage(),
    }
}
