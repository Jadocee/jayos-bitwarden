//! One login, asked of the vault for the one press.
//!
//! The package's own command gets it from `bw`, as it does for a copy, and
//! hands it down a pipe that ends in locked memory here: a line of what is no
//! secret, the login's addresses and its name, and then the password and
//! nothing after it. It is not held, or passed, or written anywhere else.
//!
//! IT CAN BE CALLED OFF. The command and everything it started are a group of
//! their own, which is killed as soon as the page is not what it was, or the
//! window, or the time is up.

use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError};

use jayos_bitwarden_suggest::rule::Address;
use serde::Deserialize;

use crate::secret::Secret;
use crate::talk::With;

/// Room for what comes: a login's addresses and its password, each held by
/// Bitwarden to a few thousand letters.
const ROOM: usize = 128 * 1024;
/// The most that is read of why it would not be given.
const SENTENCE: u64 = 4 * 1024;

/// The command's statuses that mean more than that it did not work.
const ASKS: i32 = 3;
const WRONG: i32 = 4;

/// The one that was started last, for the end of the program to call off.
static LAST: Mutex<Option<Arc<Group>>> = Mutex::new(None);

/// The processes a fetch is made of, by the number they go by for as long as
/// the first of them has not been waited for. After that the number may be
/// anybody's, so both are done under the one lock.
struct Group(Mutex<Option<i32>>);

impl Group {
    fn kill(&self) {
        if let Some(group) = *self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            // SAFETY: a signal, to a group this made.
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
    }

    /// Waits for `child` and gives its number back.
    fn wait_for(&self, child: &mut Child) -> io::Result<ExitStatus> {
        // SAFETY: zeroed is a value of it, which the call then fills.
        let mut about: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let how = libc::WEXITED | libc::WNOWAIT;
        // SAFETY: a child of this process that nobody else waits for.
        while unsafe { libc::waitid(libc::P_PID, child.id(), &mut about, how) } != 0 {
            let why = io::Error::last_os_error();
            if why.kind() != io::ErrorKind::Interrupted {
                return Err(why);
            }
        }
        let mut group = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *group = None;
        child.wait()
    }
}

pub struct Login {
    pub uris: Vec<Address>,
    pub username: String,
    held: Secret,
    /// Where in it the password begins.
    from: usize,
}

impl Login {
    pub fn password(&self) -> &[u8] {
        &self.held.bytes()[self.from..]
    }

    fn of(held: Secret) -> Option<Self> {
        #[derive(Deserialize)]
        struct First {
            uris: Vec<Address>,
            username: String,
        }
        let end = held.bytes().iter().position(|byte| *byte == b'\n')?;
        let First { uris, username } = serde_json::from_slice(&held.bytes()[..end]).ok()?;
        let login = Self { uris, username, held, from: end + 1 };
        (!login.password().is_empty()).then_some(login)
    }
}

/// Why there is no login, with the command's own sentence.
#[derive(Debug, PartialEq, Eq)]
pub enum Not {
    Asked(String),
    Wrong(String),
    Given(String),
}

/// A command that is getting one. Dropped, it is called off.
pub struct Fetch(Arc<Group>);

impl Fetch {
    /// Has `command` get login `id`, with what was typed for it, and gives
    /// what came of it to `tell`. To be called from a thread that lives as
    /// long as the program does, whose end would be the command's.
    pub fn start(
        command: &Path,
        id: &str,
        with: Option<With>,
        typed: Option<Secret>,
        tell: impl FnOnce(Result<Login, Not>) + Send + 'static,
    ) -> io::Result<Self> {
        let mut run = Command::new(command);
        run.args(["fill-login", id]);
        run.args(with.map(|with| match with {
            With::Master => "--master",
            With::Pin => "--pin",
            With::Face => "--face",
        }));
        run.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        run.process_group(0);
        // SAFETY: calls that allocate nothing and take no lock.
        unsafe { run.pre_exec(as_a_command_of_ours) };
        let child = run.spawn()?;
        let group = Arc::new(Group(Mutex::new(i32::try_from(child.id()).ok())));
        *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some(group.clone());
        let fetch = Self(group.clone());
        std::thread::Builder::new()
            .name("fetch".into())
            .spawn(move || tell(follow(child, &group, typed)))?;
        Ok(fetch)
    }
}

/// What the command does before it is one: it ends with this program, however
/// that ends, and takes the signals this one keeps back for its own (main.rs),
/// which it and all it starts would keep back as well.
fn as_a_command_of_ours() -> io::Result<()> {
    // SAFETY: a set made here, and calls that take numbers and that set.
    let done = unsafe {
        let mut none: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut none);
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == 0
            && libc::sigprocmask(libc::SIG_SETMASK, &none, std::ptr::null_mut()) == 0
    };
    if done { Ok(()) } else { Err(io::Error::last_os_error()) }
}

impl Drop for Fetch {
    fn drop(&mut self) {
        self.0.kill();
    }
}

/// Calls off what is running, as the program ends.
pub fn call_off() {
    if let Some(last) = &*LAST.lock().unwrap_or_else(PoisonError::into_inner) {
        last.kill();
    }
}

fn follow(mut child: Child, group: &Group, typed: Option<Secret>) -> Result<Login, Not> {
    let not = || Not::Given(String::new());
    let says = child.stderr.take().map(|from| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = from.take(SENTENCE).read_to_end(&mut text);
            sentence(&text)
        })
    });
    if let (Some(mut to), Some(typed)) = (child.stdin.take(), typed) {
        // One that does not read it says why itself.
        let _ = to.write_all(typed.bytes()).and_then(|()| to.write_all(b"\n"));
    }
    let mut held = Secret::with_room(ROOM).map_err(|_| not())?;
    let whole = match &mut child.stdout {
        Some(from) => held.read_to_end(from).unwrap_or(false),
        None => false,
    };
    let status = group.wait_for(&mut child).map_err(|_| not())?;
    let says = says.and_then(|says| says.join().ok()).unwrap_or_default();
    match status.code() {
        Some(0) if whole => Login::of(held).ok_or_else(not),
        Some(ASKS) => Err(Not::Asked(says)),
        Some(WRONG) => Err(Not::Wrong(says)),
        _ => Err(Not::Given(says)),
    }
}

/// The last line of what a command said of itself.
fn sentence(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    let last = text.lines().map(str::trim).rfind(|line| !line.is_empty()).unwrap_or_default();
    last.chars().filter(|c| !c.is_control()).take(300).collect()
}
