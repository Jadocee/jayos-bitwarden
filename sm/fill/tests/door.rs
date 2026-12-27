//! The socket: when it is there, who is let in at it, and what becomes of
//! whoever waits at it when the helper is stopped or dead (made/mod.rs).
#![cfg(debug_assertions)]

mod made;

use std::fs;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use jayos_bitwarden_fill::{door, wire};
use made::{HELPER, LOGIN, Made, PATIENCE, Page, Standin, login, open, sign_in, state};
use serde_json::json;

const BANK: &str = "https://bank.test/login";
const FIREFOX: &str = "Sign in — Mozilla Firefox";
/// As long as a machine with other work may take over something that is done
/// at once.
const SOON: Duration = Duration::from_millis(1500);

/// Whether the helper answers at its socket, as launch.sh asks it: in a
/// process of its own, since this one is a browser to the helper.
fn answers(socket: &Path) -> bool {
    let mut greeting = Command::new(HELPER);
    greeting.arg("greet").arg(socket).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut greeting = greeting.spawn().unwrap();
    let by = Instant::now() + SOON;
    while greeting.try_wait().unwrap().is_none() {
        if Instant::now() > by {
            greeting.kill().unwrap();
            greeting.wait().unwrap();
            panic!("it goes on after {SOON:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let said = greeting.wait_with_output().unwrap();
    let there = said.status.success();
    let address = format!("unix:path={}\n", socket.display());
    assert_eq!(String::from_utf8(said.stdout).unwrap(), if there { address } else { "".into() });
    assert!(said.stderr.is_empty());
    there
}

fn wait_until(what: &str, is: impl Fn() -> bool) {
    let by = Instant::now() + PATIENCE;
    while !is() {
        assert!(Instant::now() < by, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether whoever is at the other end lets `stream` go.
fn is_let_go(mut stream: UnixStream, within: Duration) -> bool {
    stream.set_read_timeout(Some(within)).unwrap();
    let mut rest = Vec::new();
    match stream.read_to_end(&mut rest) {
        Ok(_) => rest.is_empty(),
        // Let go with something of ours unread.
        Err(e) => e.kind() == std::io::ErrorKind::ConnectionReset,
    }
}

/// Without the public suffix list two sites under one suffix would be one, and
/// without Hyprland no window is known to be in front.
#[test]
fn it_does_not_begin_without_what_it_goes_by() {
    type Without = fn(&mut std::process::Command, &Path);
    let cases: [(&str, Without); 4] = [
        ("public suffix list", |helper, dir| {
            helper.env("JAYOS_FILL_SUFFIXES", dir.join("none"));
        }),
        // As one that was cut short is.
        ("public suffix list", |helper, dir| {
            fs::write(dir.join("suffixes"), "// ===BEGIN ICANN DOMAINS===\n").unwrap();
            helper.env("JAYOS_FILL_SUFFIXES", dir.join("suffixes"));
        }),
        ("Hyprland is not running", |helper, _| {
            helper.env_remove("HYPRLAND_INSTANCE_SIGNATURE");
        }),
        ("Hyprland is not running", |helper, _| {
            helper.env("HYPRLAND_INSTANCE_SIGNATURE", "");
        }),
    ];
    for (says, without) in cases {
        let dir = made::directory();
        let socket = dir.join("run/quickshell/bitwarden/fill");
        let mut made = Made::started(&dir, &socket, |helper| without(helper, &dir));
        assert_eq!(made.end(), Some(1), "{says}");
        assert!(made.file("stderr").contains(says), "{}", made.file("stderr"));
        assert!(!socket.exists(), "{says}");
    }
}

#[test]
fn there_is_no_socket_until_it_is_said_who_may_come() {
    let mut made = Made::new();
    made.tell(&json!({ "offerUnlock": true, "quiet": false }));
    made.tell(&json!({ "logins": [login(LOGIN, "https://bank.test")], "ping": 1 }));
    assert!(made.within(SOON, |_| true).is_none());
    assert!(!made.socket.exists());
    made.tell(&json!({ "browsers": [] }));
    made.wait_for(|said| said["listening"] == true);
    let about = fs::symlink_metadata(&made.socket).unwrap();
    assert_eq!(about.permissions().mode() & 0o777, 0o600);
    // It is in its place whole, and nothing else is beside it.
    let there = fs::read_dir(made.socket.parent().unwrap()).unwrap();
    assert_eq!(there.count(), 1);
    // The question it was asked before that is answered now.
    made.wait_for(|said| said["pong"] == 1);
}

#[test]
fn the_socket_goes_with_the_helper() {
    type End = fn(&mut Made);
    let ends: [(&str, End); 6] = [
        ("the end of its stdin", |made| made.hang_up()),
        ("SIGTERM", |made| made.signal(libc::SIGTERM)),
        ("SIGINT", |made| made.signal(libc::SIGINT)),
        ("SIGHUP", |made| made.signal(libc::SIGHUP)),
        ("a line that is not the shell's", |made| made.tell_line("fill")),
        ("a shell that no longer listens", |made| {
            made.grow_deaf();
            for n in 1..=20 {
                made.tell(&json!({ "ping": n }));
                std::thread::sleep(Duration::from_millis(10));
            }
        }),
    ];
    for (what, end) in ends {
        let mut made = Made::new();
        made.begin();
        assert!(answers(&made.socket), "{what}");
        end(&mut made);
        assert_eq!(made.end(), Some(0), "{what}: {}", made.file("stderr"));
        assert!(!made.socket.exists(), "{what}");
        assert_eq!(made.file("stderr"), "", "{what}");
    }
}

/// The shell starts a second helper before the first has gone, as it starts
/// again.
#[test]
fn a_helper_takes_away_its_own_socket_and_no_other() {
    let mut first = Made::new();
    first.begin();
    let mut second = Made::started(&made::directory(), &first.socket, |_| ());
    second.begin();
    assert!(answers(&first.socket));
    first.hang_up();
    assert_eq!(first.end(), Some(0));
    assert!(first.socket.exists(), "the second one's socket went with the first");
    assert!(answers(&first.socket));
    second.hang_up();
    assert_eq!(second.end(), Some(0));
    assert!(!first.socket.exists());
}

/// A helper that is stopped takes nobody in, though its socket is there and
/// the kernel takes the connection: a browser sent to it would open no window.
/// So nobody is sent, a fifth of a second later.
#[test]
fn a_greeting_says_whether_a_browser_would_be_answered() {
    let mut made = Made::new();
    assert!(!answers(&made.socket), "nothing there");
    made.begin();
    assert!(answers(&made.socket));

    made.signal(libc::SIGSTOP);
    wait_until("it is stopped", || state(made.helper.id()) == 'T');
    let began = Instant::now();
    assert!(!answers(&made.socket));
    assert!(began.elapsed() >= Duration::from_millis(150), "it did not wait at all");
    // With more waiting there than the kernel keeps, the same and at once.
    let most = 100 + kept_waiting();
    if may_open(most + 500) {
        let waiting: Vec<_> = (0..most).map_while(|_| connect(&made.socket)).collect();
        assert!(waiting.len() < most, "the kernel keeps {most} waiting");
        assert!(!answers(&made.socket));
    } else {
        made::skip("a queue that is full not exercised: this account may not open enough files");
    }

    made.signal(libc::SIGCONT);
    wait_until("it goes on", || answers(&made.socket));

    // Killed, it leaves its socket behind, and nobody at it.
    made.signal(libc::SIGKILL);
    made.end();
    assert!(made.socket.exists());
    assert!(!answers(&made.socket));
}

/// Something else at that place is not the helper, whatever it says.
#[test]
fn a_greeting_takes_nobody_else_for_the_helper() {
    let dir = made::directory();
    let others = [
        "",
        "OK 0\r\n",
        "OK 0\r\nhere",
        "OK 0\r\nthere\n",
        "REJECTED EXTERNAL\r\n",
        "ERROR\r\nhere\n",
    ];
    for (n, says) in others.into_iter().enumerate() {
        let place = dir.join(format!("other-{n}"));
        let listener = UnixListener::bind(&place).unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.write_all(says.as_bytes());
            // It keeps whoever came, and says no more.
            std::thread::sleep(Duration::from_secs(2));
        });
        assert!(!answers(&place), "{says:?}");
    }
    // A path is told as D-Bus writes one.
    let odd = dir.join("a b,c=d%e;\u{e9}");
    fs::create_dir_all(&odd).unwrap();
    assert_eq!(
        door::address(&odd.join("fill")),
        format!("unix:path={}/a%20b%2cc%3dd%25e%3b%c3%a9/fill", dir.display())
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// Every pong comes from the thread that lets browsers in, so that a shell
/// that hears one knows that a browser would be.
#[test]
fn a_pong_says_that_a_browser_would_be_answered() {
    let mut made = Made::new();
    made.begin();
    let browser = open(&made, FIREFOX, BANK);
    let offer = made.offer();
    for n in 1..4 {
        made.tell(&json!({ "ping": n }));
        made.wait_for(|said| said["pong"] == n);
    }
    // While a press waits for the vault, and while its browser says nothing.
    made.holds_the_vault();
    made.press(&offer);
    made.vault_is_asked();
    browser.change(|page| page.hung = true);
    made.tell(&json!({ "ping": 4 }));
    assert!(made.within(SOON, |said| said["pong"] == 4).is_some());

    made.signal(libc::SIGSTOP);
    wait_until("it is stopped", || state(made.helper.id()) == 'T');
    made.tell(&json!({ "ping": 5 }));
    assert!(made.within(Duration::from_secs(1), |said| said["pong"] == 5).is_none());
    // Which the shell answers by killing it, and whoever waits is let go.
    let waits = connect(&made.socket).unwrap();
    made.signal(libc::SIGKILL);
    assert!(is_let_go(waits, PATIENCE));
}

#[test]
fn a_program_that_is_none_of_the_chosen_is_let_go_at_once() {
    // Firefox, where Zen alone was chosen.
    let mut made = Made::new();
    made.tell(&json!({ "browsers": ["zen"], "quiet": false }));
    made.tell(&json!({ "logins": [login(LOGIN, "https://bank.test")] }));
    made.wait_for(|said| said["listening"] == true);
    assert!(is_let_go(connect(&made.socket).unwrap(), SOON));
    // Chosen later, it is let in from then on; and no longer, once it is not.
    made.tell(&json!({ "browsers": ["zen", "firefox"], "ping": 1 }));
    made.wait_for(|said| said["pong"] == 1);
    let browser = open(&made, FIREFOX, BANK);
    made.offer();
    made.tell(&json!({ "browsers": ["zen"] }));
    made.wait_for(|said| said.get("offer").is_some_and(|offer| offer.is_null()));
    assert!(is_let_go(connect(&made.socket).unwrap(), SOON));
    drop(browser);

    // Another file, though it holds the very same program.
    let copy = made.dir.join("copy");
    copied(&std::env::current_exe().unwrap(), &copy);
    made.tell(&json!({ "browsers": ["firefox"], "ping": 2 }));
    made.wait_for(|said| said["pong"] == 2);
    let said = Command::new(&copy)
        .args(["--exact", "a_program_of_its_own", "--ignored", "--nocapture"])
        .env("JAYOS_FILL_SOCKET", &made.socket)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    assert!(said.contains("was let go"), "{said}");
    // The same file, run the same way, is let in.
    let said = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_program_of_its_own", "--ignored", "--nocapture"])
        .env("JAYOS_FILL_SOCKET", &made.socket)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    assert!(said.contains("was let in"), "{said}");
}

/// Run by the test above as a program of its own.
#[test]
#[ignore = "one of the tests runs it as a program of its own"]
fn a_program_of_its_own() {
    let socket = std::env::var_os("JAYOS_FILL_SOCKET").expect("a socket");
    let mut stream = connect(Path::new(&socket)).expect("the socket");
    stream.set_read_timeout(Some(SOON)).unwrap();
    let said = sign_in(&mut stream);
    println!("was let {}", if said.is_ok() { "in" } else { "go" });
}

/// Another person's program, where the directory would let it that far.
#[test]
fn another_persons_program_is_let_go() {
    let dir = made::directory();
    if !nobody_can_be(&dir) {
        made::skip("another person's program not exercised: nobody cannot be one here");
        return;
    }
    let mut made = Made::with(&dir);
    made.begin();
    for dir in made.socket.ancestors().take_while(|dir| dir.starts_with(&made.dir)) {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o777)).unwrap();
    }
    // Taken in by the kernel for this one's, and then not.
    let stream = as_another(&made.socket);
    assert!(is_let_go(stream, SOON));
    assert!(!is_let_go(connect(&made.socket).unwrap(), Duration::from_millis(300)));
}

/// A connection made by a process of nobody's, which has gone since: the end
/// of it that the kernel names is the one that connected.
fn as_another(socket: &Path) -> UnixStream {
    connected_by(socket, |fd, to, size| {
        // SAFETY: calls that take numbers, in a child of one thread.
        unsafe {
            libc::setresgid(65534, 65534, 65534);
            libc::setresuid(65534, 65534, 65534);
            let done = libc::connect(fd, to, size);
            // The helper has the time to ask who it is.
            libc::usleep(300_000);
            libc::_exit(i32::from(done != 0));
        }
    })
    .0
}

/// A connection whose other end is, for the kernel, a child of this process.
fn connected_by(
    socket: &Path,
    child: impl FnOnce(i32, *const libc::sockaddr, libc::socklen_t),
) -> (UnixStream, i32) {
    let mut to: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    to.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (into, byte) in to.sun_path.iter_mut().zip(socket.to_str().unwrap().bytes()) {
        *into = byte as libc::c_char;
    }
    // SAFETY: a new descriptor, checked; a child that makes system calls
    // alone before it ends; an address made above.
    unsafe {
        let fd = libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0);
        assert!(fd >= 0);
        let pid = libc::fork();
        if pid == 0 {
            child(fd, (&raw const to).cast(), size_of::<libc::sockaddr_un>() as u32);
            libc::_exit(1);
        }
        assert!(pid > 0);
        let stream = UnixStream::from_raw_fd(fd);
        wait_until("the child connects", || stream.peer_addr().is_ok());
        (stream, pid)
    }
}

/// The process that connected ends, and another has its socket still: a
/// number is no proof of a process, and what the file was that it ran is none
/// of what is at the other end now.
#[test]
fn a_browser_that_has_ended_gets_nothing_through_who_has_its_socket() {
    written_after_it_ends(false);
}

/// The same where its number is a browser's again by then.
#[test]
fn nor_does_one_whose_number_is_a_browsers_again() {
    written_after_it_ends(true);
}

fn written_after_it_ends(again: bool) {
    let mut made = Made::new();
    made.begin();
    let (stream, child) = connected_by(&made.socket, |fd, to, size| {
        // SAFETY: calls that take numbers, in a child of one thread.
        unsafe {
            if libc::connect(fd, to, size) == 0 {
                loop {
                    libc::pause();
                }
            }
        }
    });
    let browser = Standin::over(stream, Page::signin(FIREFOX, BANK));
    made.desktop.front(FIREFOX);
    made.desktop.change(|_, front| front["pid"] = json!(child));
    let offer = made.offer();
    // It ends as the name lands.
    let (by_then, then) = std::sync::mpsc::channel();
    let change: made::Change = Box::new(move |_| {
        ended(child);
        let _ = by_then.send(if again { numbered(child) } else { None });
    });
    browser.change(|page| page.at_writing.push(("n".into(), change)));
    made.press(&offer);
    let how = made.ended();
    let other = then.recv().unwrap();
    if let Some(other) = other {
        ended(other);
    } else if again {
        made::skip("a browser with an ended one's number not exercised: none can be chosen here");
    }
    assert_eq!(how, "changed");
    let written = browser.change(|page| page.written.len());
    assert_eq!(written, 1, "the password went to whoever has the socket");
}

/// Ends a child of this process, whose number is then anybody's.
fn ended(child: i32) {
    // SAFETY: a signal to a child of ours, which is then waited for.
    unsafe {
        libc::kill(child, libc::SIGKILL);
        libc::waitpid(child, std::ptr::null_mut(), 0);
    }
}

/// The process that connected has gone before the helper looks, and its number
/// is a browser's by then. Whoever has its socket is not that browser.
#[test]
fn a_number_that_is_a_browsers_by_now_lets_nobody_in() {
    let mut made = Made::new();
    made.begin();
    made.signal(libc::SIGSTOP);
    wait_until("the helper is stopped", || state(made.helper.id()) == 'T');
    let (stream, gone) = connected_by(&made.socket, |fd, to, size| {
        // SAFETY: calls that take numbers, in a child of one thread.
        unsafe { libc::_exit(i32::from(libc::connect(fd, to, size) != 0)) };
    });
    let mut how = 1;
    // SAFETY: a child of this test's, waited for once, whose number is then
    // anybody's.
    assert_eq!(unsafe { libc::waitpid(gone, &mut how, 0) }, gone);
    assert_eq!(how, 0, "it did not connect");
    let Some(browser) = numbered(gone) else {
        made::skip("a browser with another's number not exercised: no number can be chosen here");
        made.signal(libc::SIGCONT);
        return;
    };
    made.signal(libc::SIGCONT);
    let let_go = is_let_go(stream, SOON);
    ended(browser);
    assert!(let_go, "the socket of one process was taken for another's");
}

/// A child of this process with the number `pid`, which waits to be ended, or
/// None where the kernel lets nobody here say what number one gets.
fn numbered(pid: i32) -> Option<i32> {
    let wanted = [pid];
    // SAFETY: zeroed is a value of it. The child has a copy of this process's
    // memory and one thread, and makes one system call over and over.
    unsafe {
        let mut how: libc::clone_args = std::mem::zeroed();
        how.exit_signal = libc::SIGCHLD as u64;
        how.set_tid = wanted.as_ptr() as u64;
        how.set_tid_size = 1;
        let child = libc::syscall(libc::SYS_clone3, &raw const how, size_of::<libc::clone_args>());
        if child == 0 {
            loop {
                libc::pause();
            }
        }
        (child == i64::from(pid)).then_some(pid)
    }
}

/// However many come, a browser's place is not taken for good.
#[test]
fn no_more_are_let_in_than_there_is_room_for() {
    let mut made = Made::new();
    made.begin();
    let mut inside = Vec::new();
    let turned_away = loop {
        let mut stream = connect(&made.socket).unwrap();
        stream.set_read_timeout(Some(SOON)).unwrap();
        if sign_in(&mut stream).is_err() {
            break stream;
        }
        inside.push(stream);
        assert!(inside.len() < 100, "a hundred are let in");
    };
    drop(turned_away);
    assert_eq!(inside.len(), 32);
    drop(inside);
    wait_until("there is room again", || {
        let mut stream = connect(&made.socket).unwrap();
        stream.set_read_timeout(Some(SOON)).unwrap();
        sign_in(&mut stream).is_ok()
    });
}

/// One that says nothing, or nothing that is a sign-in, does not stay.
#[test]
fn whoever_does_not_sign_in_is_let_go() {
    let mut made = Made::new();
    made.begin();
    let quiet = connect(&made.socket).unwrap();
    for says in ["GET / HTTP/1.1\r\n\r\n", "\0", "\0AUTH EXTERNAL 30\r\nBEGIN\r\nnot a message"] {
        let mut stream = connect(&made.socket).unwrap();
        stream.write_all(says.as_bytes()).unwrap();
        if says.len() > 1 {
            stream.shutdown(std::net::Shutdown::Write).unwrap();
        }
        let mut said = Vec::new();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        let _ = stream.read_to_end(&mut said);
        assert!(!said.windows(5).any(|five| five == b"hello"), "{says:?}");
    }
    assert!(is_let_go(quiet, Duration::from_secs(8)));
    // And none of it got in the way of the next.
    assert!(answers(&made.socket));
    // What it reads of a message is held to what one can be.
    let mut stream = connect(&made.socket).unwrap();
    sign_in(&mut stream).unwrap();
    let mut huge = wire::call(1, "/", "a.b", "C", &Default::default());
    huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    stream.write_all(&huge).unwrap();
    assert!(is_let_go(stream, SOON));
}

/// The shell is killed, and a helper that is stopped would not see its stdin
/// end: it goes with whoever started it.
#[test]
fn a_helper_goes_with_the_shell_that_started_it() {
    let dir = made::directory();
    let socket = dir.join("run/quickshell/bitwarden/fill");
    let mut made = Made::started(&dir, &socket, |command| {
        // A process between the test and the helper, for the shell.
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", r#""$@" <&3 & echo $! > "$0"; wait"#]);
        shell.arg(dir.join("helper")).arg(HELPER).args(command.get_args());
        for (name, value) in command.get_envs() {
            shell.env(name, value.unwrap());
        }
        shell.stdin(Stdio::piped()).stdout(Stdio::piped());
        // SAFETY: one call that makes the helper's stdin the shell's third.
        unsafe {
            shell.pre_exec(|| if libc::dup2(0, 3) == 3 { Ok(()) } else { Err(last()) });
        }
        *command = shell;
    });
    made.begin();
    let pid: u32 = made.file("helper").trim().parse().unwrap();
    // SAFETY: signals to a process the test started, by way of the shell.
    unsafe { libc::kill(pid as i32, libc::SIGSTOP) };
    wait_until("it is stopped", || state(pid) == 'T');
    made.signal(libc::SIGKILL);
    wait_until("the helper goes on without a shell", || matches!(state(pid), 'Z' | ' '));
}

/// A program's file copied, by a process of its own: one that this process
/// had open to write to, any other test's child would have open as well, and
/// a file somebody writes to cannot be run.
fn copied(from: &Path, to: &Path) {
    assert!(Command::new("cp").arg(from).arg(to).status().unwrap().success());
}

/// Whether a process of this one's can be nobody's, and still get to `dir`.
fn nobody_can_be(dir: &Path) -> bool {
    // SAFETY: a call that asks and changes nothing.
    let root = unsafe { libc::geteuid() } == 0;
    root && dir
        .ancestors()
        .all(|one| fs::metadata(one).is_ok_and(|about| about.permissions().mode() & 0o1 != 0))
}

fn last() -> std::io::Error {
    std::io::Error::last_os_error()
}

/// No other program of the person's reads its memory or what it was started
/// with: the kernel gives both to root alone.
#[test]
fn nobody_reads_the_helpers_memory() {
    let dir = made::directory();
    let socket = dir.join("run/quickshell/bitwarden/fill");
    // SAFETY: a call that asks and changes nothing.
    let root = unsafe { libc::geteuid() } == 0;
    if root && !nobody_can_be(&dir) {
        made::skip("whose the helper's memory is not exercised: nobody cannot run it here");
        return;
    }
    if root {
        // As somebody else, since what is root's is told from the person's by
        // whose it is, and from a place they may read.
        copied(Path::new(HELPER), &dir.join("helper"));
        for one in ["", "run", "run/quickshell", "run/quickshell/bitwarden"] {
            std::os::unix::fs::chown(dir.join(one), Some(65534), Some(65534)).unwrap();
        }
    }
    let mut made = Made::started(&dir, &socket, |command| {
        if root {
            let mut theirs = Command::new(dir.join("helper"));
            theirs.args(command.get_args()).uid(65534).gid(65534);
            for (name, value) in command.get_envs() {
                theirs.env(name, value.unwrap());
            }
            theirs.stdin(Stdio::piped()).stdout(Stdio::piped());
            *command = theirs;
        }
    });
    made.tell(&json!({ "browsers": ["firefox"] }));
    made.wait_for(|said| said["listening"] == true);
    let of = format!("/proc/{}", made.helper.id());
    assert_eq!(fs::metadata(format!("{of}/mem")).unwrap().uid(), 0);
    assert_eq!(fs::metadata(format!("{of}/environ")).unwrap().uid(), 0);
}

/// No core file is written of it, nor of the vault's command and what that
/// starts, which have the password as well.
#[test]
fn no_core_file_is_written_of_it_or_of_what_it_starts() {
    // Let to first, which each has from whoever started it.
    let some = libc::rlimit { rlim_cur: 1 << 20, rlim_max: 1 << 20 };
    // SAFETY: a call that takes a struct made above.
    if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &some) } != 0 {
        made::skip("core files are not exercised: nobody here may let a program write one");
        return;
    }
    let mut made = Made::new();
    made.begin();
    let _browser = open(&made, FIREFOX, BANK);
    let offer = made.offer();
    made.holds_the_vault();
    made.press(&offer);
    made.vault_is_asked();
    let core = |pid: &str| {
        let limits = fs::read_to_string(format!("/proc/{pid}/limits")).unwrap();
        let line = limits.lines().find(|line| line.starts_with("Max core file size")).unwrap();
        line.split_whitespace().skip(4).take(2).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(core("self"), "1048576 1048576");
    assert_eq!(core(&made.helper.id().to_string()), "0 0");
    assert_eq!(core(made.file("pid").trim()), "0 0");
}

/// What the helper starts is started as anything is: the signals the helper
/// keeps back for itself are not kept back from it.
#[test]
fn the_vaults_command_has_its_signals() {
    let mut made = Made::new();
    made.begin();
    let _browser = open(&made, FIREFOX, BANK);
    let offer = made.offer();
    made.holds_the_vault();
    made.press(&offer);
    made.vault_is_asked();
    let pid = made.file("pid").trim().to_string();
    let ours = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];
    let kept = ours.iter().fold(0_u64, |kept, signal| kept | 1 << (signal - 1));
    // A shell keeps two of them back itself, for as long as it takes to start
    // something.
    wait_until("a signal is kept back from the vault's command", || {
        let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
        let blocked = status.lines().find_map(|line| line.strip_prefix("SigBlk:")).unwrap();
        u64::from_str_radix(blocked.trim(), 16).unwrap() & kept == 0
    });
}

/// What the vault's command started, which has the password first, goes with
/// it as the helper ends.
#[test]
fn all_the_vaults_command_started_goes_with_the_helper() {
    let mut made = Made::new();
    made.begin();
    let _browser = open(&made, FIREFOX, BANK);
    let offer = made.offer();
    made.holds_the_vault();
    made.press(&offer);
    made.vault_is_asked();
    wait_until("the vault's command starts nothing", || made.runs("its-own"));
    made.signal(libc::SIGTERM);
    assert_eq!(made.end(), Some(0));
    wait_until("the vault's command goes on", || !made.vault_runs());
    wait_until("what it started goes on", || !made.runs("its-own"));
}

/// Killed, the helper calls nothing off itself, and the vault's command goes
/// all the same: nobody is left whom a password could be for.
#[test]
fn a_helper_that_is_killed_takes_the_vaults_command_with_it() {
    let mut made = Made::new();
    made.begin();
    let _browser = open(&made, FIREFOX, BANK);
    let offer = made.offer();
    made.holds_the_vault();
    made.press(&offer);
    made.vault_is_asked();
    assert!(made.vault_runs());
    made.signal(libc::SIGKILL);
    assert_eq!(made.end(), None);
    wait_until("the vault's command goes on", || !made.vault_runs());
}

/// How many the kernel keeps waiting at a socket, at most.
fn kept_waiting() -> usize {
    let most = fs::read_to_string("/proc/sys/net/core/somaxconn").unwrap();
    most.trim().parse().unwrap()
}

/// Whether this process may have `files` open, once it is let have as many as
/// it may ask for: a login's own limit is 1024, fewer than wait at a socket.
fn may_open(files: usize) -> bool {
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: a limit of this process's read into one of ours, and set from it.
    unsafe {
        assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit), 0, "{}", last());
        limit.rlim_cur = limit.rlim_max;
        assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &limit), 0, "{}", last());
    }
    limit.rlim_cur >= files as libc::rlim_t
}

/// A connection, or none where whoever listens has as many as are kept for it.
fn connect(socket: &Path) -> Option<UnixStream> {
    // SAFETY: a new descriptor, checked, made to not wait before it connects.
    let stream = unsafe {
        let kind = libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC;
        let fd = libc::socket(libc::AF_UNIX, kind, 0);
        assert!(fd >= 0, "{}", last());
        UnixStream::from_raw_fd(fd)
    };
    let mut to: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    to.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (into, byte) in to.sun_path.iter_mut().zip(socket.to_str().unwrap().bytes()) {
        *into = byte as libc::c_char;
    }
    // SAFETY: an address made above, of the size it is.
    let done = unsafe {
        let size = size_of::<libc::sockaddr_un>() as u32;
        libc::connect(stream.as_raw_fd(), (&raw const to).cast(), size)
    };
    if done != 0 {
        return None;
    }
    stream.set_nonblocking(false).unwrap();
    Some(stream)
}
