//! The program a window's process runs, by what the kernel says of it and
//! never by what the window calls itself: any window may take any class.
//!
//! THE WINDOW'S PROCESS is the one the compositor names, which has it from
//! the socket the window's client came in on, or for an X11 window from the
//! X server's own record of its client. `/proc` then says what that process
//! runs, and the file is held to being the one at that path here, on this
//! system: a program in a file system of its own making can put a file at any
//! path it likes, and only the file itself tells the two apart.

use std::fs;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// What a window's process runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// A browser of the system's, or a Flatpak's.
    Browser,
    /// Any other program: the key it is remembered by, and its name.
    App { key: String, name: String },
}

/// Each browser by the name of the file its process runs, with its Flatpak's
/// name.
const BROWSERS: [&str; 20] = [
    "firefox",
    "firefox-bin",
    "firefox-esr",
    "zen",
    "zen-bin",
    "librewolf",
    "floorp",
    "floorp-bin",
    "waterfox",
    "waterfox-bin",
    "chromium",
    "chrome",
    "brave",
    "vivaldi-bin",
    "helium",
    "opera",
    "msedge",
    "thorium",
    "ungoogled-chromium",
    "cromite",
];
const FLATPAK_BROWSERS: [&str; 12] = [
    "org.mozilla.firefox",
    "app.zen_browser.zen",
    "io.gitlab.librewolf-community",
    "one.ablaze.floorp",
    "net.waterfox.waterfox",
    "org.chromium.Chromium",
    "io.github.ungoogled_software.ungoogled_chromium",
    "com.google.Chrome",
    "com.brave.Browser",
    "com.vivaldi.Vivaldi",
    "com.opera.Opera",
    "com.microsoft.Edge",
];

/// Programs that run other programs: the file says nothing of which
/// application a window is, and the argument that would is the process's own
/// to write over, so a window of one is nobody's.
const RUNNERS: [&str; 24] = [
    "electron",
    "java",
    "python",
    "node",
    "nodejs",
    "bun",
    "deno",
    "ruby",
    "perl",
    "lua",
    "luajit",
    "gjs",
    "gjs-console",
    "mono",
    "dotnet",
    "wine",
    "wine64",
    "wine-preloader",
    "wine64-preloader",
    "bash",
    "sh",
    "dash",
    "zsh",
    "fish",
];

/// Where anything may put a file.
const ANYBODYS: [&str; 4] = ["/tmp/", "/var/tmp/", "/dev/", "/proc/"];

/// The program of process `pid`, `/proc` being `proc`, or None where nothing
/// can be told of it.
pub fn of(proc: &Path, pid: u32) -> Option<Program> {
    if pid < 2 {
        return None;
    }
    let dir = proc.join(pid.to_string());
    if let Some(id) = flatpak(&dir) {
        if FLATPAK_BROWSERS.contains(&id.as_str()) {
            return Some(Program::Browser);
        }
        let name = id.rsplit('.').next().unwrap_or(&id).to_string();
        return Some(Program::App { key: format!("flatpak:{id}"), name });
    }

    let link = dir.join("exe");
    let path = fs::read_link(&link).ok()?;
    let text = path.to_str()?;
    // Replaced under it by an upgrade, the path is the old file's with
    // " (deleted)" after it.
    let (text, replaced) = match text.strip_suffix(" (deleted)") {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    at(text, replaced, &File::of(&link)?, &File::of(Path::new(text))?)
}

/// What is asked of a file: which it is, and who may write it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct File {
    which: (u64, u64),
    systems: bool,
}

impl File {
    fn of(path: &Path) -> Option<Self> {
        let about = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
        Some(Self {
            which: (about.dev(), about.ino()),
            systems: about.uid() == 0 && about.mode() & 0o022 == 0,
        })
    }
}

/// The program whose process runs the file `runs`, which the kernel says was
/// at `path`, where `here` is there now.
fn at(path: &str, replaced: bool, runs: &File, here: &File) -> Option<Program> {
    if ANYBODYS.iter().any(|dir| path.starts_with(dir)) {
        return None;
    }
    // After an upgrade there is no file to hold it to, but a program of the
    // system's is still at that path, in its new version.
    if runs.which != here.which && !(replaced && runs.systems && here.systems) {
        return None;
    }

    let name = Path::new(path).file_name()?.to_str()?.to_string();
    if BROWSERS.contains(&name.as_str()) {
        // A browser is the system's or it is not asked which site it is on:
        // a file of that name in a home is anybody's who can write there.
        return runs.systems.then_some(Program::Browser);
    }
    if is_runner(&name) {
        return None;
    }
    Some(Program::App { key: format!("exe:{path}"), name })
}

/// Whether a file's name is a runner's, its version aside: `python3.14`,
/// `electron43`.
fn is_runner(name: &str) -> bool {
    let plain = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-');
    RUNNERS.contains(&name) || RUNNERS.contains(&plain)
}

/// The application's name where the process is a Flatpak's, from the file
/// Flatpak puts at the root of each one's file system, which the portals ask
/// in the same way.
fn flatpak(dir: &Path) -> Option<String> {
    let mut text = String::new();
    fs::File::open(dir.join("root/.flatpak-info"))
        .ok()?
        .take(64 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    let mut in_application = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_application = line == "[Application]";
        } else if in_application && let Some(name) = line.strip_prefix("name=") {
            let fine = !name.is_empty()
                && name.len() <= 255
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
            return fine.then(|| name.to_string());
        }
    }
    None
}

/// The directories process `pid` holds a file named `file` open in, its links
/// in `/proc` read, each as the process sees it, and the root it sees it from.
pub fn directories_holding(proc: &Path, pid: u32, file: &str) -> Vec<PathBuf> {
    let dir = proc.join(pid.to_string());
    let Ok(entries) = fs::read_dir(dir.join("fd")) else { return Vec::new() };
    let mut found: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let Ok(path) = fs::read_link(entry.path()) else { continue };
        if path.file_name().is_none_or(|name| name != file) || !path.is_absolute() {
            continue;
        }
        let Some(parent) = path.parent() else { continue };
        if !found.iter().any(|p| p == parent) {
            found.push(parent.to_path_buf());
        }
    }
    found
}

/// A path as process `pid` sees it, from here.
pub fn from_its_root(proc: &Path, pid: u32, path: &Path) -> PathBuf {
    let inside = path.strip_prefix("/").unwrap_or(path);
    proc.join(pid.to_string()).join("root").join(inside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::Made;

    const SYSTEMS: File = File { which: (1, 1), systems: true };
    const PERSONS: File = File { which: (1, 2), systems: false };

    fn app(key: &str, name: &str) -> Option<Program> {
        Some(Program::App { key: key.into(), name: name.into() })
    }

    #[test]
    fn a_browser_is_the_systems_own() {
        for path in [
            "/usr/lib/firefox/firefox",
            "/opt/zen-browser-bin/zen-bin",
            "/usr/lib/chromium/chromium",
            "/opt/google/chrome/chrome",
        ] {
            assert_eq!(at(path, false, &SYSTEMS, &SYSTEMS), Some(Program::Browser));
            assert_eq!(at(path, false, &PERSONS, &PERSONS), None, "{path}");
        }
        // By the whole of its name.
        assert_eq!(
            at("/usr/bin/firefoxy", false, &SYSTEMS, &SYSTEMS),
            app("exe:/usr/bin/firefoxy", "firefoxy")
        );
    }

    #[test]
    fn a_program_is_the_file_at_its_path_here() {
        let path = "/usr/bin/signal-desktop";
        let want = app("exe:/usr/bin/signal-desktop", "signal-desktop");
        assert_eq!(at(path, false, &SYSTEMS, &SYSTEMS), want);
        assert_eq!(
            at("/home/a/bin/tool", false, &PERSONS, &PERSONS),
            app("exe:/home/a/bin/tool", "tool")
        );
        // The path said by a file system of the program's own making.
        assert_eq!(at(path, false, &PERSONS, &SYSTEMS), None);
        let other = File { which: (9, 9), systems: true };
        assert_eq!(at(path, false, &other, &SYSTEMS), None);
        // Replaced by an upgrade since it started, where both are the
        // system's, and by anybody where either is not.
        assert_eq!(at(path, true, &other, &SYSTEMS), want);
        assert_eq!(at(path, true, &PERSONS, &SYSTEMS), None);
        assert_eq!(at(path, true, &other, &PERSONS), None);
    }

    #[test]
    fn a_file_where_anybody_may_put_one_is_nobodys() {
        for path in [
            "/tmp/firefox",
            "/tmp/x/tool",
            "/var/tmp/tool",
            "/dev/shm/tool",
            "/proc/9/root/usr/bin/tool",
        ] {
            assert_eq!(at(path, false, &SYSTEMS, &SYSTEMS), None, "{path}");
        }
        assert!(at("/tmpfs/tool", false, &SYSTEMS, &SYSTEMS).is_some());
    }

    #[test]
    fn a_runner_says_nothing_of_what_it_runs() {
        for name in
            ["python3.14", "python3", "electron43", "java", "bash", "node", "wine64-preloader"]
        {
            assert_eq!(at(&format!("/usr/bin/{name}"), false, &SYSTEMS, &SYSTEMS), None, "{name}");
        }
        for name in ["steam", "signal-desktop", "Discord", "electrum", "pythonista"] {
            assert!(at(&format!("/usr/bin/{name}"), false, &SYSTEMS, &SYSTEMS).is_some(), "{name}");
        }
    }

    #[test]
    fn a_file_others_may_write_is_not_the_systems() {
        // Whoever runs this: a file of root's is not enough where anybody may
        // write it, and one of a person's never is.
        use std::os::unix::fs::PermissionsExt;
        let made = Made::new();
        let file = made.proc().join("a-file");
        fs::write(&file, "").expect("written");
        for mode in [0o775, 0o757, 0o777] {
            fs::set_permissions(&file, fs::Permissions::from_mode(mode)).expect("set");
            assert!(!File::of(&file).expect("a file").systems, "{mode:o}");
        }
        assert!(File::of(Path::new("/usr/bin/env")).expect("a file").systems);
    }

    #[test]
    fn a_process_by_what_the_kernel_says_of_it() {
        let made = Made::new();
        // A file every machine this is built on has.
        made.runs("/usr/bin/env");
        assert_eq!(of(&made.proc(), Made::PID), app("exe:/usr/bin/env", "env"));
        made.runs("/usr/bin/env (deleted)");
        assert_eq!(of(&made.proc(), Made::PID), None);
        made.runs("/usr/bin/no-such-program-here");
        assert_eq!(of(&made.proc(), Made::PID), None);
        made.runs("/usr");
        assert_eq!(of(&made.proc(), Made::PID), None);
        assert_eq!(of(&made.proc(), Made::PID + 1), None);
        for pid in [0, 1] {
            assert_eq!(of(Path::new("/proc"), pid), None);
        }
    }

    #[test]
    fn a_flatpak_is_the_name_flatpak_gave_it() {
        let made = Made::new();
        made.runs("/app/bin/thing");
        made.flatpak("[Application]\nname=org.example.Mail\nruntime=runtime/x\n");
        assert_eq!(of(&made.proc(), Made::PID), app("flatpak:org.example.Mail", "Mail"));
        made.flatpak("[Application]\nname=app.zen_browser.zen\n");
        assert_eq!(of(&made.proc(), Made::PID), Some(Program::Browser));
        // A name under another heading, and one that is no name.
        for text in [
            "[Instance]\nname=org.mozilla.firefox\n",
            "[Application]\nname=a/../b\n",
            "[Application]\nname=\n",
            "",
        ] {
            made.flatpak(text);
            assert_eq!(of(&made.proc(), Made::PID), None, "{text}");
        }
    }

    #[test]
    fn where_a_process_holds_a_file_open() {
        let made = Made::new();
        made.holds("/home/a/.zen/one/.parentlock");
        made.holds("/home/a/.zen/one/.parentlock");
        made.holds("/home/a/.zen/two/places.sqlite");
        made.holds("socket:[123]");
        assert_eq!(
            directories_holding(&made.proc(), Made::PID, ".parentlock"),
            [PathBuf::from("/home/a/.zen/one")]
        );
        assert!(directories_holding(&made.proc(), Made::PID + 1, ".parentlock").is_empty());
        assert_eq!(
            from_its_root(Path::new("/proc"), 42, Path::new("/home/a/x")),
            PathBuf::from("/proc/42/root/home/a/x")
        );
    }
}
