//! jayos-bitwarden-fill: src/lib.rs says what it is.
//!
//!   jayos-bitwarden-fill run <socket> <jayos-bitwarden> <bw's data file>
//!       listens at <socket> and minds what goes on, until stdin ends. What
//!       comes on stdin and goes to stdout is src/talk.rs's, a line of JSON
//!       at a time.
//!   jayos-bitwarden-fill greet <socket>
//!       prints the address a browser finds <socket> by, where one of these
//!       answers there within a fifth of a second. Nothing, and 1, where not.
//!
//! It exits 0 where it was told to end, 1 where it could not go on and 2 where
//! it was not asked for either of these, with a sentence on stderr.

use std::ffi::OsString;
use std::io;
use std::os::fd::{FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use jayos_bitwarden_fill::desktop::Hyprland;
use jayos_bitwarden_fill::door::{self, Bell, Door, Ringer};
use jayos_bitwarden_fill::fetch;
use jayos_bitwarden_fill::in_place_of;
use jayos_bitwarden_fill::mind::{Chosen, Event, Mind};
use jayos_bitwarden_fill::talk::{self, Lines, Say};
use jayos_bitwarden_suggest::suffix::{self, Suffixes};

const USAGE: &str = "usage: jayos-bitwarden-fill run <socket> <jayos-bitwarden> <bw's data file>
       jayos-bitwarden-fill greet <socket>";

fn say(status: u8, why: &str) -> ExitCode {
    eprintln!("{why}");
    ExitCode::from(status)
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let words: Vec<&Path> = args.iter().skip(1).map(Path::new).collect();
    match (args.first().and_then(|word| word.to_str()), words.as_slice()) {
        (Some("greet"), [socket]) => {
            if !door::answers(socket) {
                return ExitCode::FAILURE;
            }
            println!("{}", door::address(socket));
            ExitCode::SUCCESS
        }
        (Some("run"), [socket, command, data]) => match run(socket, command, data) {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => say(1, &why),
        },
        _ => say(2, USAGE),
    }
}

/// Leaves nothing of this process for another of the person's to read: no
/// core file, no memory and no tracing. And nothing of it behind the shell: a
/// helper that had been stopped would otherwise go on listening for nobody.
fn alone() -> io::Result<()> {
    let none = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: calls that take numbers, and one a struct made above.
    let done = unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0) == 0
            && libc::setrlimit(libc::RLIMIT_CORE, &none) == 0
            && libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == 0
    };
    if done { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// The signals that ask a program to end, to be read where the door waits.
fn signals() -> io::Result<OwnedFd> {
    // SAFETY: a set made here, and a new descriptor, checked.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::sigaddset(&mut set, signal);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        let fd = libc::signalfd(-1, &set, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK);
        if fd < 0 { Err(io::Error::last_os_error()) } else { Ok(OwnedFd::from_raw_fd(fd)) }
    }
}

fn thread(name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), String> {
    let made = std::thread::Builder::new().name(name.into()).spawn(work);
    made.map(drop).map_err(|e| format!("The helper that fills could not start: {e}"))
}

fn run(socket: &Path, command: &Path, data: &Path) -> Result<(), String> {
    // Where, and never what: a panic's words may be of anything.
    std::panic::set_hook(Box::new(|about| {
        let place = about.location().map(|l| format!("{}:{}", l.file(), l.line()));
        eprintln!("jayos-bitwarden-fill gave up at {}", place.unwrap_or_default());
        std::process::exit(1);
    }));
    let not = |e: io::Error| format!("The helper that fills could not start: {e}");
    alone().map_err(not)?;
    let signals = signals().map_err(not)?;
    // Without it two sites under one public suffix are one, so there is
    // nothing to fall back on.
    let list = in_place_of("SUFFIXES").unwrap_or_else(|| suffix::LIST.to_string());
    let suffixes = Suffixes::read(Path::new(&list))
        .ok_or("The public suffix list is not installed, and nothing is filled without it.")?;
    let desktop = Hyprland::here()
        .ok_or("Hyprland is not running here, and says which window is in front.")?;

    let ringer = Ringer::new().map_err(not)?;
    let (ring, bells) = mpsc::channel();
    let (say, said) = mpsc::channel();
    let (tell, told) = mpsc::channel();
    let (choose, choice) = mpsc::channel();
    let chosen = Chosen::default();
    let moved = Arc::new(AtomicBool::new(false));

    let end = {
        let (ring, ringer) = (ring.clone(), ringer.clone());
        move || {
            let _ = ring.send(Bell::Shut);
            ringer.ring();
        }
    };
    let ended = end.clone();
    thread("say", move || {
        talk::say(&said, io::stdout());
        ended();
    })?;

    let mut lines = Lines::of(Stdin).map_err(not)?;
    {
        let (tell, chosen, ringer) = (tell.clone(), chosen.clone(), ringer.clone());
        thread("hear", move || {
            while let Some((mut line, typed)) = lines.hear() {
                if let Some(kinds) = line.browsers.take() {
                    chosen.set(kinds);
                    let _ = choose.send(());
                }
                // After who may come is set: a pong says that the browsers this
                // very line chose would be answered.
                if let Some(ping) = line.ping {
                    let _ = ring.send(Bell::Ping(ping));
                    ringer.ring();
                }
                let _ = tell.send(Event::Said(line, typed));
            }
            end();
        })?;
    }

    // Nobody is let in before it is known who may be.
    if choice.recv().is_err() {
        return Ok(());
    }
    let door = Door::at(socket)
        .map_err(|e| format!("The socket for the browsers could not be made: {e}"))?;
    {
        let (desktop, moved, tell) = (desktop.clone(), moved.clone(), tell.clone());
        thread("desktop", move || {
            desktop.follow(|| {
                // One on its way already says as much as two.
                if !moved.swap(true, Ordering::SeqCst) {
                    let _ = tell.send(Event::Moved);
                }
            });
        })?;
    }
    let (say_pong, say_first) = (say.clone(), say.clone());
    let came = tell.clone();
    let mind = Mind {
        desktop,
        suffixes,
        data: Some(PathBuf::from(data)),
        command: command.to_path_buf(),
        chosen: chosen.clone(),
        say,
        tell,
        moved,
        now: Default::default(),
    };
    thread("mind", move || mind.mind(&told))?;
    let _ = say_first.send(Say::Listening(true));
    door.keep(
        &ringer,
        &bells,
        &signals,
        |kind| chosen.has(kind),
        move |browser| drop(came.send(Event::Came(browser))),
        |ping| drop(say_pong.send(Say::Pong(ping))),
    );
    fetch::call_off();
    Ok(())
}

/// Stdin as it comes. The library's own keeps what it has read in memory that
/// is neither locked nor wiped.
struct Stdin;

impl io::Read for Stdin {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        // SAFETY: as many bytes as there are of `into`, into it.
        let n = unsafe { libc::read(libc::STDIN_FILENO, into.as_mut_ptr().cast(), into.len()) };
        usize::try_from(n).map_err(|_| io::Error::last_os_error())
    }
}
