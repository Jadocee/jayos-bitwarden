//! The socket a chosen browser finds in the accessibility bus's place, and
//! who is let in at it.
//!
//! WHO THAT IS, THE KERNEL SAYS: the user, and the process itself, which runs
//! one of two browsers' own files, root's and nobody else's to write. Every
//! other program that comes is let go at once, and goes on as if there were
//! no accessibility bus.
//!
//! IT DOES NOTHING ELSE. This thread takes who comes, gives each a thread of
//! its own, and says that it is alive when the shell asks, so that an answer
//! to the shell is an answer a browser would have had. It waits for nobody.

use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::linux::fs::MetadataExt;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use jayos_bitwarden_suggest::program;

use crate::browser::{Browser, Kind};
use crate::in_place_of;
use crate::wire;

/// What whoever greets is told, once signed in as a browser is.
pub const GREETING: &[u8] = b"here\n";

/// How long whoever came may take to sign in.
const SIGNING_IN: Duration = Duration::from_secs(5);
/// The most that are let in at a time. A person's browsers are two, and a
/// greeting is over in a millisecond.
const MOST: usize = 32;
/// From <asm-generic/socket.h>, which libc has not: the peer's process, held.
const SO_PEERPIDFD: libc::c_int = 77;

/// The browser that process `pid` is, by the file it runs.
pub fn browser(proc: &Path, pid: u32) -> Option<Kind> {
    if let Some(kind) = stand_in(proc, pid) {
        return Some(kind);
    }
    Kind::of(&program::systems_browser(proc, pid)?)
}

/// The tests' own browser, which is no browser and no file of root's:
/// `<kind>=<path>`.
fn stand_in(proc: &Path, pid: u32) -> Option<Kind> {
    let named = in_place_of("STAND_IN")?;
    let (kind, path) = named.split_once('=')?;
    let its = fs::metadata(proc.join(pid.to_string()).join("exe")).ok()?;
    let there = fs::metadata(path).ok()?;
    let same = (its.st_dev(), its.st_ino()) == (there.st_dev(), there.st_ino());
    if same { Kind::of(kind) } else { None }
}

/// Whether the process a hold is on still runs.
pub fn lives(life: &OwnedFd) -> bool {
    let mut poll = libc::pollfd { fd: life.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one pollfd, of an open descriptor, not waited for.
    unsafe { libc::poll(&mut poll, 1, 0) == 0 }
}

/// The user and the process at the other end of `stream`, as it was when it
/// connected, and a hold on that process.
fn peer(stream: &UnixStream) -> Option<(u32, u32, OwnedFd)> {
    let mut who = libc::ucred { pid: 0, uid: u32::MAX, gid: u32::MAX };
    let mut held: RawFd = -1;
    let ask = |what: libc::c_int, into: *mut libc::c_void, size: usize| {
        let mut size = size as libc::socklen_t;
        // SAFETY: `into` is a value of `size` bytes, of the type `what` fills.
        unsafe {
            libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, what, into, &mut size) == 0
        }
    };
    let named = ask(libc::SO_PEERCRED, (&raw mut who).cast(), size_of::<libc::ucred>());
    let kept = ask(SO_PEERPIDFD, (&raw mut held).cast(), size_of::<RawFd>());
    if !named || !kept || held < 0 {
        return None;
    }
    // SAFETY: a descriptor the kernel has just made for this, and nobody else's.
    let life = unsafe { OwnedFd::from_raw_fd(held) };
    Some((who.uid, u32::try_from(who.pid).ok()?, life))
}

/// Whether process `pid` runs the file this one does: the one that greets
/// before a browser is sent here. After an upgrade that is the new file at
/// the same path, which is as good where both are the system's.
fn greets(pid: u32) -> bool {
    program::is_one_program(Path::new("/proc"), &pid.to_string(), "self")
}

/// What there is to do for the door from the rest of the program.
pub enum Bell {
    /// The shell asks whether it is answered.
    Ping(u64),
    /// That the socket goes, with everything.
    Shut,
}

/// Wakes the door's thread, for what was put where it looks.
#[derive(Clone)]
pub struct Ringer(Arc<OwnedFd>);

impl Ringer {
    pub fn new() -> io::Result<Self> {
        // SAFETY: a new descriptor, checked, and nobody else's.
        unsafe {
            let fd = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(Arc::new(OwnedFd::from_raw_fd(fd))))
        }
    }

    pub fn ring(&self) {
        let one = 1u64.to_ne_bytes();
        // SAFETY: eight bytes to an eventfd of ours, which never fills.
        unsafe { libc::write(self.0.as_raw_fd(), one.as_ptr().cast(), one.len()) };
    }

    /// How many rings there were says nothing, and is thrown away.
    fn quieten(&self) {
        let mut count = [0; 8];
        // SAFETY: eight bytes from an eventfd of ours, which does not wait.
        unsafe { libc::read(self.0.as_raw_fd(), count.as_mut_ptr().cast(), count.len()) };
    }
}

/// The socket, listening, at its place.
pub struct Door {
    listener: UnixListener,
    path: PathBuf,
    /// Which file it is, so that it is not another's that is taken away.
    which: (u64, u64),
}

impl Door {
    /// Listens at `path`, over whatever a helper before this one left there.
    pub fn at(path: &Path) -> io::Result<Self> {
        let mut beside = path.as_os_str().to_owned();
        beside.push(format!(".{}", std::process::id()));
        let beside = PathBuf::from(beside);
        let _ = fs::remove_file(&beside);
        let listener = UnixListener::bind(&beside)?;
        // One that listens, put in the old one's place in one step: a browser
        // that starts meanwhile finds the one or the other.
        let place = || -> io::Result<(u64, u64)> {
            fs::set_permissions(&beside, fs::Permissions::from_mode(0o600))?;
            listener.set_nonblocking(true)?;
            let about = fs::symlink_metadata(&beside)?;
            fs::rename(&beside, path)?;
            Ok((about.st_dev(), about.st_ino()))
        };
        match place() {
            Ok(which) => Ok(Self { listener, path: path.to_path_buf(), which }),
            Err(why) => {
                let _ = fs::remove_file(&beside);
                Err(why)
            }
        }
    }

    /// Takes away the socket, where it is still this one's.
    fn shut(&self) {
        let ours =
            fs::symlink_metadata(&self.path).is_ok_and(|m| (m.st_dev(), m.st_ino()) == self.which);
        if ours {
            let _ = fs::remove_file(&self.path);
        }
    }

    /// Lets in who may come, until it is told to shut or the program is told
    /// to end by one of `signals`. `chosen` says which browsers may, `came` is
    /// given each that has, and `pong` says that this thread is here.
    pub fn keep(
        self,
        ringer: &Ringer,
        bells: &Receiver<Bell>,
        signals: &OwnedFd,
        chosen: impl Fn(Kind) -> bool,
        came: impl Fn(Arc<Browser>) + Clone + Send + 'static,
        pong: impl Fn(u64),
    ) {
        let inside = Arc::new(AtomicUsize::new(0));
        let mut number = 0;
        loop {
            let mut fds = [self.listener.as_raw_fd(), ringer.0.as_raw_fd(), signals.as_raw_fd()]
                .map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
            // SAFETY: three pollfds of descriptors this holds open.
            let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
            if ready < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                break;
            }
            if fds[2].revents != 0 {
                break;
            }
            if fds[1].revents != 0 {
                ringer.quieten();
                let mut over = false;
                for bell in bells.try_iter() {
                    match bell {
                        Bell::Ping(n) => pong(n),
                        Bell::Shut => over = true,
                    }
                }
                if over {
                    break;
                }
            }
            if fds[0].revents != 0
                && let Ok((stream, _)) = self.listener.accept()
            {
                number += 1;
                let_in(stream, number, &inside, &chosen, came.clone());
            }
        }
        self.shut();
    }
}

/// Whoever came, given a thread of their own where they may come in, and let
/// go where not.
fn let_in(
    stream: UnixStream,
    number: u32,
    inside: &Arc<AtomicUsize>,
    chosen: impl Fn(Kind) -> bool,
    came: impl Fn(Arc<Browser>) + Send + 'static,
) {
    // SAFETY: a call that asks and changes nothing.
    let me = unsafe { libc::geteuid() };
    let Some((user, pid, life)) = peer(&stream) else { return };
    if user != me || inside.load(Ordering::Relaxed) >= MOST {
        return;
    }
    let kind = browser(Path::new("/proc"), pid).filter(|kind| chosen(*kind));
    // Read after the process it is asked of was held: one that has gone since
    // may have left its number to another.
    if !lives(&life) || (kind.is_none() && !greets(pid)) {
        return;
    }
    let count = inside.clone();
    count.fetch_add(1, Ordering::Relaxed);
    let work = move || {
        serve(stream, number, kind, pid, life, came);
        count.fetch_sub(1, Ordering::Relaxed);
    };
    if std::thread::Builder::new().name("browser".into()).spawn(work).is_err() {
        // The stream went with what could not be started, and is closed.
        inside.fetch_sub(1, Ordering::Relaxed);
    }
}

fn serve(
    mut stream: UnixStream,
    number: u32,
    kind: Option<Kind>,
    pid: u32,
    life: OwnedFd,
    came: impl Fn(Arc<Browser>),
) {
    let timed = stream.set_nonblocking(false).is_ok()
        && stream.set_read_timeout(Some(SIGNING_IN)).is_ok()
        && stream.set_write_timeout(Some(SIGNING_IN)).is_ok();
    if !timed || wire::sign_in(&mut stream).is_err() {
        return;
    }
    let Some(kind) = kind else {
        let _ = stream.write_all(GREETING);
        return;
    };
    if stream.set_read_timeout(None).is_err() {
        return;
    }
    let Ok(browser) = Browser::new(number, kind, pid, life, stream) else { return };
    let browser = Arc::new(browser);
    let told = browser.clone();
    browser.serve(|| came(told.clone()));
}

/// How long whoever answers at a socket has for all of it. A person waits for
/// their browser meanwhile.
const GREETING_BY: Duration = Duration::from_millis(200);

/// Whether this program answers at `path`, as it would answer a browser: let
/// in, signed in and spoken to. A browser sent to one that does not would open
/// no window for as long as that went on.
pub fn answers(path: &Path) -> bool {
    let by = Instant::now() + GREETING_BY;
    let greeted = || -> io::Result<bool> {
        let mut stream = connect(path)?;
        let left = |stream: &UnixStream| {
            // Nothing left is an error of its own, and as good as one.
            let left = by.saturating_duration_since(Instant::now());
            stream.set_read_timeout(Some(left))?;
            stream.set_write_timeout(Some(left))
        };
        left(&stream)?;
        // SAFETY: a call that asks and changes nothing.
        let me = unsafe { libc::geteuid() }.to_string();
        let hex: String = me.bytes().map(|byte| format!("{byte:02x}")).collect();
        stream.write_all(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes())?;
        let mut said = Vec::new();
        let mut one = [0];
        while !said.ends_with(b"\r\n") && said.len() < 256 {
            left(&stream)?;
            stream.read_exact(&mut one)?;
            said.push(one[0]);
        }
        if !said.starts_with(b"OK ") {
            return Ok(false);
        }
        stream.write_all(b"BEGIN\r\n")?;
        let mut greeting = [0; GREETING.len()];
        left(&stream)?;
        stream.read_exact(&mut greeting)?;
        Ok(greeting == GREETING)
    };
    greeted().unwrap_or(false)
}

/// A connection to `path`, or an error at once: where whoever listens there
/// takes nobody in, an ordinary one would wait to be.
fn connect(path: &Path) -> io::Result<UnixStream> {
    // SAFETY: zeroed is a value of it.
    let mut to: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    to.sun_family = libc::AF_UNIX as libc::sa_family_t;
    let bytes = path.as_os_str().as_bytes();
    if bytes.is_empty() || bytes.len() >= to.sun_path.len() || bytes.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    for (into, byte) in to.sun_path.iter_mut().zip(bytes) {
        *into = *byte as libc::c_char;
    }
    // SAFETY: a new descriptor, checked and owned at once; and an address made
    // above, of the size it is.
    let stream = unsafe {
        let kind = libc::SOCK_STREAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK;
        let fd = libc::socket(libc::AF_UNIX, kind, 0);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let stream = UnixStream::from_raw_fd(fd);
        let size = size_of::<libc::sockaddr_un>() as libc::socklen_t;
        if libc::connect(fd, (&raw const to).cast(), size) != 0 {
            return Err(io::Error::last_os_error());
        }
        stream
    };
    stream.set_nonblocking(false)?;
    Ok(stream)
}

/// Where a browser finds the socket at `path`, as D-Bus writes an address.
pub fn address(path: &Path) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_/.\\*".contains(&byte);
    path.as_os_str().as_bytes().iter().fold("unix:path=".to_string(), |mut all, byte| {
        if plain(*byte) {
            all.push(char::from(*byte));
        } else {
            all.push_str(&format!("%{byte:02x}"));
        }
        all
    })
}
