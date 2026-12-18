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
//!
//! jayos-bitwarden names every path, so that where the files are is its to
//! say, once, beside its session's. Each verb exits 0 having done what it
//! says, and otherwise with a status that says why, and a sentence on
//! stderr: 1 anything else, 2 what was given is not what the verb takes, 3
//! no PIN record, 4 no sealed session, 5 the last wrong PIN, the sealed
//! session wiped, 6 a wrong PIN, 7 a right PIN whose sealed session did not
//! open, and wiped, 8 no key held for a face, 9 a face not recognised, 10 no
//! face service; face-has exits 0 or 8 and says nothing. A secret is never
//! an argument: the PIN and the session key come on stdin and the key leaves
//! on stdout, with no newline after it.

use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

use jayos_bitwarden_unlock::keyring::{self, Keyring, UserKeyring};
use jayos_bitwarden_unlock::{face, pam, pin};
use zeroize::Zeroizing;

/// The most stdin is read for: a PIN is at most 64 characters and a session
/// key under a hundred bytes, so past this is no input of this program's.
const MAX_INPUT: u64 = 16 * 1024;

/// Where Linux-PAM reads its services.
const PAM_DIR: &str = "/etc/pam.d";

fn stdin() -> Result<Zeroizing<Vec<u8>>, String> {
    let mut input = Zeroizing::new(Vec::new());
    std::io::stdin()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut input)
        .map_err(|e| format!("stdin could not be read: {e}"))?;
    if input.len() as u64 > MAX_INPUT {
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
         | face-get <service> | face-drop",
    )
}

fn pin_failed(failure: &pin::Failure) -> ExitCode {
    say(failure.status(), &failure.sentence())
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
