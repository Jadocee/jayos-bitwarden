//! A desktop made up for one test: a Hyprland that says what it is told to, a
//! browser with a page that can be changed at any moment, a vault with one
//! command, and the real helper between them, started as the shell starts it.
//!
//! The browser is this very process. It speaks to the helper as a real one
//! does, over the socket the helper made, and the helper takes it for one by
//! the file it runs, which a build made for tests alone lets a test name
//! (src/door.rs, `stand_in`).

#![allow(dead_code)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jayos_bitwarden_fill::wire::{self, Message, Values};
use jayos_bitwarden_suggest::dbus::Value;
use serde_json::{Value as Json, json};

pub const HELPER: &str = env!("CARGO_BIN_EXE_jayos-bitwarden-fill");
/// Long enough for anything that is to happen, on a machine with other work.
pub const PATIENCE: Duration = Duration::from_secs(12);

pub const PASSWORD: &str = "made-up-9c1f \u{e9}";
pub const NAME: &str = "somebody-4e7a";
pub const LOGIN: &str = "11111111-2222-4333-8444-555555555555";
pub const OTHER: &str = "99999999-2222-4333-8444-555555555555";

/// The margin of a tiled window's, as Firefox and Zen both have it.
pub const TILED: [i32; 2] = [20, 20];

pub const SEEN: u64 = 1 << 7 | 1 << 8 | 1 << 11 | 1 << 25 | 1 << 30;
pub const FOCUSED: u64 = 1 << 12;
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const NOBODY: &str = "/org/a11y/atspi/null";

static BOXES: Mutex<u32> = Mutex::new(0);

/// One object of the browser's.
#[derive(Clone, Default, Debug)]
pub struct Object {
    pub path: String,
    pub within: String,
    /// What it says that it is in, where that is something else.
    pub says_within: Option<String>,
    /// Whose it says that it is, where that is another program.
    pub whose: Option<String>,
    pub kind: u64,
    pub states: u64,
    pub place: [i32; 4],
    pub name: String,
    pub address: Option<String>,
    pub shows: Option<String>,
    pub text: String,
    /// The most it keeps of what is written into it.
    pub most: Option<usize>,
    /// What it answers a write with.
    pub refuses: bool,
}

pub type Change = Box<dyn FnOnce(&mut Page) + Send>;

/// The browser's windows, and what is in them.
#[derive(Default)]
pub struct Page {
    pub objects: Vec<Object>,
    /// Every text written, and into which object.
    pub written: Vec<(String, String)>,
    /// How often each thing was asked.
    pub asked: Vec<String>,
    /// What changes the next time the page is gone through, which every look
    /// at the whole of it begins with, once there is this file: so that it is
    /// the very question that is under way that the change comes in on.
    pub at_going_through: Option<(PathBuf, Change)>,
    /// What changes as something is written into an object.
    pub at_writing: Vec<(String, Change)>,
    /// Whether it answers at all.
    pub hung: bool,
    /// How long going through a page takes it.
    pub slow: Duration,
    /// How far before its window what it draws on begins, which it counts
    /// every place from.
    pub margin: [i32; 2],
    /// What the browser was told it is called.
    pub me: String,
}

impl Page {
    /// A sign-in at `address` in a window titled `title`.
    pub fn signin(title: &str, address: &str) -> Self {
        let mut page = Self { margin: TILED, ..Self::default() };
        page.window("w", title);
        page.document("d", "w", address);
        page.form("d");
        page.at("w").shows = Some("d".into());
        page.at("x").states |= FOCUSED;
        page
    }

    pub fn add(&mut self, path: &str, within: &str, kind: u64) -> &mut Object {
        let (path, within) = (path.to_string(), within.to_string());
        self.objects.push(Object { path, within, kind, states: SEEN, ..Object::default() });
        self.objects.last_mut().unwrap()
    }

    pub fn window(&mut self, path: &str, title: &str) {
        let window = self.add(path, "root", 23);
        window.name = title.into();
        window.place = [0, 0, 800, 600];
    }

    pub fn document(&mut self, path: &str, within: &str, address: &str) {
        // A document is in a frame of the browser's own, in whatever holds it.
        let frame = format!("{path}-frame");
        self.add(&frame, within, 28);
        self.add(path, &frame, 95).address = Some(address.into());
    }

    /// Two fields, one over the other: `n` and `x`.
    pub fn form(&mut self, document: &str) {
        self.add("form", document, 87);
        self.add("n", "form", 79).place = [100, 200, 300, 30];
        self.add("x", "form", 40).place = [100, 260, 300, 30];
    }

    pub fn at(&mut self, path: &str) -> &mut Object {
        self.objects.iter_mut().find(|one| one.path == path).expect("an object of the page's")
    }

    pub fn take_away(&mut self, path: &str) {
        self.objects.retain(|one| one.path != path);
    }

    /// Has the focus go from wherever it is to `path`.
    pub fn focus(&mut self, path: &str) {
        self.objects.iter_mut().for_each(|one| one.states &= !FOCUSED);
        if !path.is_empty() {
            self.at(path).states |= FOCUSED;
        }
    }

    pub fn times(&self, what: &str) -> usize {
        self.asked.iter().filter(|one| *one == what).count()
    }

    fn under(&self, path: &str, found: &mut Vec<Object>) {
        for one in self.objects.iter().filter(|one| one.within == path) {
            found.push(one.clone());
            self.under(&one.path, found);
        }
    }

    fn answer(&mut self, call: &Message) -> Option<Values> {
        self.asked.push(call.member.clone());
        if call.member == "GetMatches" {
            std::thread::sleep(self.slow);
        }
        if call.member == "GetMatches"
            && self.at_going_through.as_ref().is_some_and(|(once, _)| once.exists())
            && let Some((_, change)) = self.at_going_through.take()
        {
            change(self);
        }
        let me = self.me.clone();
        let path = if call.path == ROOT { "root" } else { call.path.trim_start_matches("/o/") };
        let words = call.values()?;
        let word = |n: usize| words.get(n).and_then(Value::text).unwrap_or_default().to_string();
        let whole = |path: &str| {
            if path == "root" { ROOT.to_string() } else { format!("/o/{path}") }
        };
        let list = |found: &[Object]| {
            let paths: Vec<String> = found.iter().map(|one| whole(&one.path)).collect();
            let whose = found.iter().find_map(|one| one.whose.as_deref()).unwrap_or(&me);
            Values::default().objects(whose, &paths.iter().map(String::as_str).collect::<Vec<_>>())
        };
        if call.member == "GetChildren" {
            let inside: Vec<Object> =
                self.objects.iter().filter(|one| one.within == path).cloned().collect();
            return Some(list(&inside));
        }
        if call.member == "GetMatches" {
            let rule = words.first()?.items();
            let states = rule.first()?.items().first()?.number()?;
            let roles: Vec<u64> = rule.get(4)?.items().iter().filter_map(Value::number).collect();
            let mut found = Vec::new();
            self.under(path, &mut found);
            found.retain(|one| {
                one.states & states == states
                    && roles[(one.kind / 32) as usize] >> (one.kind % 32) & 1 == 1
            });
            return Some(list(&found));
        }
        let one = self.objects.iter_mut().find(|one| one.path == path)?;
        Some(match (call.member.as_str(), word(1).as_str()) {
            ("GetRole", _) => Values::default().number(one.kind as u32),
            ("GetState", _) => {
                Values::default().numbers(&[one.states as u32, (one.states >> 32) as u32])
            }
            ("GetExtents", _) => {
                let ([x, y, wide, high], [left, top]) = (one.place, self.margin);
                Values::default().place([x + left, y + top, wide, high])
            }
            ("GetText", _) => {
                let bullets = "\u{2022}".repeat(one.text.chars().count());
                Values::default().text(if one.kind == 40 { &bullets } else { &one.text })
            }
            ("GetAttributeValue", _) => Values::default().text(one.address.as_deref()?),
            ("GetRelationSet", _) => {
                let shows = one.shows.as_deref().map(whole);
                let to = shows.as_deref().unwrap_or(NOBODY);
                Values::default().related(&[(7, &me, &whole("root")), (13, &me, to)])
            }
            ("Get", "Name") => Values::default().boxed(|inside| inside.text(&one.name)),
            ("Get", "Parent") => {
                let within = one.says_within.as_ref().unwrap_or(&one.within);
                Values::default().boxed(|inside| inside.object(&me, &whole(within)))
            }
            ("Get", "CharacterCount") => {
                let long = one.text.chars().count() as i32;
                Values::default().boxed(|inside| inside.int(long))
            }
            ("SetTextContents", _) => {
                let text = word(0);
                let took = !one.refuses;
                if took {
                    one.text = text.chars().take(one.most.unwrap_or(usize::MAX)).collect();
                }
                self.written.push((path.to_string(), text));
                let path = path.to_string();
                while let Some(which) = self.at_writing.iter().position(|(at, _)| *at == path) {
                    let (_, change) = self.at_writing.remove(which);
                    change(self);
                }
                Values::default().yes(took)
            }
            _ => return None,
        })
    }
}

/// A browser that has connected.
pub struct Standin {
    pub page: Arc<Mutex<Page>>,
    stream: UnixStream,
}

/// What a process is doing: 'T' for stopped, 'Z' for one that has ended and
/// nobody waited for, and a space for none.
pub fn state(pid: u32) -> char {
    let said = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    said.rsplit_once(") ").and_then(|(_, rest)| rest.chars().next()).unwrap_or(' ')
}

/// Says that a case was not asked here, where the package's check counts it:
/// past what the tests' own runner keeps to itself.
pub fn skip(what: &str) {
    let _ = writeln!(std::io::stdout(), "  skip {what}");
}

/// Signs in at `socket` as a browser does, and says what it is told there.
pub fn sign_in(stream: &mut UnixStream) -> std::io::Result<String> {
    stream.write_all(b"\0AUTH EXTERNAL 30\r\n")?;
    let line = |stream: &mut UnixStream| {
        wire::line(stream).map_err(|_| std::io::Error::from(std::io::ErrorKind::ConnectionReset))
    };
    let said = line(stream)?;
    stream.write_all(b"NEGOTIATE_UNIX_FD\r\n")?;
    assert_eq!(line(stream)?, "ERROR");
    stream.write_all(b"BEGIN\r\n")?;
    Ok(said)
}

impl Standin {
    pub fn at(socket: &Path, page: Page) -> Self {
        Self::over(UnixStream::connect(socket).expect("the helper's socket"), page)
    }

    /// The same over a connection that is made already.
    pub fn over(mut stream: UnixStream, mut page: Page) -> Self {
        assert!(sign_in(&mut stream).unwrap().starts_with("OK "));
        let mut ask = |serial, path: &str, interface: &str, member: &str, values: Values| {
            stream.write_all(&wire::call(serial, path, interface, member, &values)).unwrap();
            let said = wire::read(&mut stream).expect("an answer");
            assert_eq!((said.kind, said.to), (wire::ANSWER, Some(serial)), "{member}");
            said.values().expect("values")
        };
        let bus = "org.freedesktop.DBus";
        let named = ask(1, "/org/freedesktop/DBus", bus, "Hello", Values::default());
        page.me = named[0].text().expect("a name").to_string();
        assert!(page.me.starts_with(":1."), "{}", page.me);
        let events = ask(
            2,
            "/org/a11y/atspi/registry",
            "org.a11y.atspi.Registry",
            "GetRegisteredEvents",
            Values::default(),
        );
        assert_eq!(events, [Value::List(vec![])]);
        let keys = "/org/a11y/atspi/registry/deviceeventcontroller";
        for list in ["GetKeystrokeListeners", "GetDeviceEventListeners"] {
            let none = Values::default();
            let listeners = ask(3, keys, "org.a11y.atspi.DeviceEventController", list, none);
            assert_eq!(listeners, [Value::List(vec![])], "{list}");
        }
        // A key that is told of all the same is the browser's own to act on.
        let none = Values::default();
        let taken =
            ask(3, keys, "org.a11y.atspi.DeviceEventController", "NotifyListenersSync", none);
        assert_eq!(taken, [Value::Bool(false)]);
        let me = Values::default().object(&page.me, ROOT);
        let to = ask(4, ROOT, "org.a11y.atspi.Socket", "Embed", me);
        assert_eq!(to[0].items()[1], Value::Text(ROOT.into()));

        let page = Arc::new(Mutex::new(page));
        let mut reading = stream.try_clone().unwrap();
        let mut writing = stream.try_clone().unwrap();
        let model = page.clone();
        std::thread::spawn(move || {
            let mut serial = 100;
            while let Ok(call) = wire::read(&mut reading) {
                serial += 1;
                let mut page = model.lock().unwrap();
                if page.hung {
                    continue;
                }
                let bytes = match page.answer(&call) {
                    Some(values) => wire::answer(serial, call.serial, &values),
                    None => wire::refusal(serial, call.serial),
                };
                drop(page);
                if writing.write_all(&bytes).is_err() {
                    return;
                }
            }
        });
        Self { page, stream }
    }

    pub fn change<T>(&self, how: impl FnOnce(&mut Page) -> T) -> T {
        how(&mut self.page.lock().unwrap())
    }

    pub fn close(&self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

/// What the made-up Hyprland says.
#[derive(Clone)]
pub struct Desktop(Arc<Mutex<(bool, Json)>>, Arc<Mutex<Vec<UnixStream>>>);

impl Desktop {
    fn at(dir: &Path) -> Self {
        fs::create_dir_all(dir).unwrap();
        let said = Arc::new(Mutex::new((false, json!({}))));
        let listeners = Arc::new(Mutex::new(Vec::new()));
        let asked = UnixListener::bind(dir.join(".socket.sock")).unwrap();
        let events = UnixListener::bind(dir.join(".socket2.sock")).unwrap();
        let says = said.clone();
        std::thread::spawn(move || {
            for stream in asked.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut question = [0; 256];
                let n = stream.read(&mut question).unwrap_or(0);
                assert_eq!(&question[..n], b"[[BATCH]]j/locked;j/activewindow");
                let (locked, front) = says.lock().unwrap().clone();
                let locked = json!({ "locked": locked });
                let _ = write!(stream, "{locked:#}\n\n\n\n{front:#}");
            }
        });
        let joined = listeners.clone();
        std::thread::spawn(move || {
            for stream in events.incoming().flatten() {
                joined.lock().unwrap().push(stream);
            }
        });
        Self(said, listeners)
    }

    /// Something happens, which the helper hears of.
    pub fn happen(&self) {
        for stream in self.1.lock().unwrap().iter_mut() {
            let _ = stream.write_all(b"activewindowv2>>55d0c0ffee00\n");
        }
    }

    pub fn change(&self, how: impl FnOnce(&mut bool, &mut Json)) {
        {
            let mut said = self.0.lock().unwrap();
            let (locked, front) = &mut *said;
            how(locked, front);
        }
        self.happen();
    }

    /// A window of this process's in front.
    pub fn front(&self, title: &str) {
        self.change(|_, front| {
            *front = json!({
                "address": "0x55d0c0ffee00", "mapped": true, "hidden": false,
                "at": [1000, 50], "size": [800, 600], "title": title,
                "pid": std::process::id(), "xwayland": false,
            });
        });
    }
}

/// The shell's end of the helper's stdin, for whoever else is to say
/// something there.
pub struct Pipe(Arc<Mutex<Option<ChildStdin>>>);

impl Pipe {
    pub fn tell(&self, line: &str) {
        let mut held = self.0.lock().unwrap();
        let to = held.as_mut().expect("the helper's stdin");
        // One that has ended is what some of the tests are about.
        let _ = to.write_all(format!("{line}\n").as_bytes()).and_then(|()| to.flush());
    }
}

/// All of it.
pub struct Made {
    pub dir: PathBuf,
    pub socket: PathBuf,
    pub desktop: Desktop,
    pub helper: Child,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    says: Receiver<Json>,
    deaf: Arc<AtomicBool>,
    /// Everything it has said, in order.
    pub said: Vec<Json>,
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = self.helper.kill();
        let _ = self.helper.wait();
        // Which outlives a command that was killed alone.
        if let (true, Ok(pid)) = (self.runs("its-own"), self.file("its-own").trim().parse()) {
            // SAFETY: a signal to a process a test of this one started.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

/// A login of the vault's, as the shell tells of it.
pub fn login(id: &str, uri: &str) -> Json {
    json!({ "id": id, "uris": [{ "uri": uri, "match": null }] })
}

/// How many files this process may have open, once it is let have as many as
/// it may ask for: a login's own limit is 1024, fewer than all the tests of a
/// program take at a time on a machine with many processors.
pub fn may_open() -> usize {
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: a limit of this process's read into one of ours, and set from it.
    unsafe {
        assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit), 0);
        limit.rlim_cur = limit.rlim_max;
        assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &limit), 0);
    }
    usize::try_from(limit.rlim_cur).unwrap_or(usize::MAX)
}

/// A directory of a test's own, gone with its box.
pub fn directory() -> PathBuf {
    may_open();
    let mut boxes = BOXES.lock().unwrap();
    *boxes += 1;
    let dir = std::env::temp_dir().join(format!("jayos-fill-{}-{boxes}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("run/quickshell/bitwarden")).unwrap();
    dir
}

/// The vault's command: it says what it was asked for in `asked`, waits for
/// `go` where there is a `wait`, with a program of `its-own` meanwhile, gives what is in `given` and `password`, says
/// in `over` that it did, puts `another` in the browser's place where there is
/// one, which it may be ended for at once, and ends with what `ends` has where
/// there is one.
const VAULT: &str = r#"#!/usr/bin/env bash
d="${0%/*}"
printf '%s\n' "$$" > "$d/pid"
printf '%s\n' "$*" >> "$d/asked"
case " $* " in *" --master "* | *" --pin "*) IFS= read -r typed; printf '%s' "$typed" > "$d/typed" ;; esac
if [ -e "$d/wait" ]; then sleep 60 & printf '%s\n' "$!" > "$d/its-own"; fi
while [ -e "$d/wait" ] && [ ! -e "$d/go" ]; do sleep 0.02; done
if [ -e "$d/its-own" ]; then kill "$(cat "$d/its-own")"; fi
if [ -e "$d/status" ]; then cat "$d/says" >&2; exit "$(cat "$d/status")"; fi
cat "$d/given" "$d/password"
: > "$d/over"
if [ -e "$d/browser" ] && [ -e "$d/another" ]; then rm "$d/browser"; ln -s another "$d/browser"; fi
if [ -e "$d/ends" ]; then exit "$(cat "$d/ends")"; fi
"#;

impl Made {
    /// The helper, started and told of nothing yet but the browser.
    pub fn new() -> Self {
        Self::with(&directory())
    }

    pub fn with(dir: &Path) -> Self {
        Self::started(dir, &dir.join("run/quickshell/bitwarden/fill"), |_| ())
    }

    /// The same, with its socket at another place, and `how` to say more of
    /// how the helper is started.
    pub fn started(dir: &Path, socket: &Path, how: impl FnOnce(&mut Command)) -> Self {
        let run = dir.join("run");
        let desktop = Desktop::at(&run.join("hypr/made-up"));
        let vault = dir.join("vault");
        fs::write(&vault, VAULT).unwrap();
        fs::set_permissions(&vault, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(dir.join("data.json"), "{}").unwrap();
        fs::write(dir.join("suffixes"), "com\ntest\nexample\norg\n").unwrap();
        // By a link of the test's own, which can lead somewhere else later.
        let browser = dir.join("browser");
        std::os::unix::fs::symlink(std::env::current_exe().unwrap(), &browser).unwrap();
        let mut helper = Command::new(HELPER);
        helper
            .arg("run")
            .args([socket, &vault, &dir.join("data.json")])
            .env("XDG_RUNTIME_DIR", &run)
            .env("HYPRLAND_INSTANCE_SIGNATURE", "made-up")
            .env("JAYOS_FILL_STAND_IN", format!("firefox={}", browser.display()))
            .env("JAYOS_FILL_SUFFIXES", dir.join("suffixes"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(fs::File::create(dir.join("stderr")).unwrap());
        how(&mut helper);
        let mut helper = helper.spawn().expect("the helper");
        let (tell, says) = mpsc::channel();
        let stdout = helper.stdout.take().unwrap();
        let deaf = Arc::new(AtomicBool::new(false));
        let hears = deaf.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let _ = tell.send(serde_json::from_str(&line).expect("a line of JSON"));
                if hears.load(Ordering::SeqCst) {
                    return;
                }
            }
        });
        let stdin = Arc::new(Mutex::new(helper.stdin.take()));
        let (dir, socket, said) = (dir.into(), socket.into(), Vec::new());
        let mut made = Self { dir, socket, desktop, helper, stdin, says, deaf, said };
        made.gives(&login(LOGIN, "https://bank.test"), PASSWORD);
        made
    }

    /// What the vault gives for a login, by the addresses of `login`.
    pub fn gives(&mut self, login: &Json, password: &str) {
        let given = json!({ "uris": login["uris"], "username": NAME });
        fs::write(self.dir.join("given"), format!("{given}\n")).unwrap();
        fs::write(self.dir.join("password"), password).unwrap();
    }

    /// Has the vault give nothing until it is let to.
    pub fn holds_the_vault(&self) {
        fs::write(self.dir.join("wait"), "").unwrap();
    }

    pub fn lets_the_vault_go(&self) {
        fs::write(self.dir.join("go"), "").unwrap();
    }

    pub fn file(&self, name: &str) -> String {
        fs::read_to_string(self.dir.join(name)).unwrap_or_default()
    }

    pub fn tell(&mut self, what: &Json) {
        self.tell_line(&what.to_string());
    }

    pub fn tell_line(&mut self, line: &str) {
        self.pipe().tell(line);
    }

    pub fn pipe(&self) -> Pipe {
        Pipe(self.stdin.clone())
    }

    /// Lets the helper's stdin end.
    pub fn hang_up(&mut self) {
        *self.stdin.lock().unwrap() = None;
    }

    /// Stops listening after the next thing it says, for good.
    pub fn grow_deaf(&self) {
        self.deaf.store(true, Ordering::SeqCst);
    }

    /// Everything the shell says as it starts one, over an open vault.
    pub fn begin(&mut self) {
        self.begin_with(&json!({ "logins": [login(LOGIN, "https://bank.test")] }));
    }

    pub fn begin_with(&mut self, vault: &Json) {
        self.tell(&json!({
            "browsers": ["firefox"], "offerUnlock": true, "askFirst": false, "quiet": false,
        }));
        self.tell(vault);
        self.wait_for(|said| said["listening"] == true);
    }

    /// The first thing it says that is what is waited for.
    pub fn wait_for(&mut self, what: impl Fn(&Json) -> bool) -> Json {
        self.within(PATIENCE, what).unwrap_or_else(|| {
            panic!("not said; it said {:#?}, and {}", self.said, self.file("stderr"))
        })
    }

    pub fn within(&mut self, long: Duration, what: impl Fn(&Json) -> bool) -> Option<Json> {
        let by = Instant::now() + long;
        while let Ok(said) = self.says.recv_timeout(by.saturating_duration_since(Instant::now())) {
            self.said.push(said.clone());
            if what(&said) {
                return Some(said);
            }
        }
        None
    }

    /// The next offer there is.
    pub fn offer(&mut self) -> Json {
        self.wait_for(|said| said["offer"].is_object())["offer"].clone()
    }

    /// Whether an offer comes in as long as it would take one twice over.
    pub fn no_offer(&mut self) -> bool {
        self.within(Duration::from_millis(1800), |said| said["offer"].is_object()).is_none()
    }

    /// Presses the pill of `offer`, once it can be.
    pub fn press(&mut self, offer: &Json) {
        std::thread::sleep(Duration::from_millis(600));
        self.press_now(offer);
    }

    pub fn press_now(&mut self, offer: &Json) {
        let id = offer["logins"][0]["id"].clone();
        self.tell(&json!({ "press": { "offer": offer["number"], "id": id, "from": "pill" } }));
    }

    /// How a press ended.
    pub fn ended(&mut self) -> String {
        self.ended_with()["why"].as_str().unwrap().to_string()
    }

    pub fn ended_with(&mut self) -> Json {
        self.wait_for(|said| said["fill"].is_object())["fill"].clone()
    }

    /// Whether the command the vault was asked with still runs.
    pub fn vault_runs(&self) -> bool {
        self.runs("pid")
    }

    /// Whether the process whose number is in the file `name` still runs.
    pub fn runs(&self, name: &str) -> bool {
        let Ok(pid) = self.file(name).trim().parse() else { return false };
        !matches!(state(pid), 'Z' | ' ')
    }

    /// Waits until the vault has been asked for a login.
    pub fn vault_is_asked(&self) {
        let by = Instant::now() + PATIENCE;
        while self.file("asked").is_empty() {
            assert!(Instant::now() < by, "the vault was not asked");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Waits for the helper to end, and says with what.
    pub fn end(&mut self) -> Option<i32> {
        let by = Instant::now() + PATIENCE;
        loop {
            if let Some(status) = self.helper.try_wait().unwrap() {
                return status.code();
            }
            assert!(Instant::now() < by, "the helper goes on");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn signal(&self, signal: i32) {
        // SAFETY: a signal to a child that has not been waited for.
        assert_eq!(unsafe { libc::kill(self.helper.id() as i32, signal) }, 0);
    }
}

/// A sign-in in the window in front, and the browser that shows it.
pub fn open(made: &Made, title: &str, address: &str) -> Standin {
    show(made, title, Page::signin(title, address))
}

pub fn show(made: &Made, title: &str, page: Page) -> Standin {
    let standin = Standin::at(&made.socket, page);
    made.desktop.front(title);
    standin
}
