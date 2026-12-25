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
use std::os::fd::AsRawFd;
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

/// Where the package manager puts a program.
const PACKAGED: [&str; 2] = ["/usr", "/opt"];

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

    let (path, replaced, runs, here) = running(&dir)?;
    at(&path, replaced, &runs, &here)
}

/// The name of the file process `pid` runs, where that is a browser's and the
/// system's own, which nobody but root can write.
///
/// ONLY WHERE IT SEES THE FILES THIS PROCESS DOES. Any program can have file
/// systems of its own making, and put a file of root's, an interpreter for
/// one, where a browser that was just upgraded would have been. `of` lets that
/// be, whose answer is a row of a list; this one's is who may be given a
/// password. A Flatpak's browser has files of its own as well, and is not one.
/// Nor may it have started its file from such a place and be back outside it
/// (`came_through_here`). And only where the package manager put it
/// (`is_packaged`).
pub fn systems_browser(proc: &Path, pid: u32) -> Option<String> {
    let dir = proc.join(pid.to_string());
    let mounts = |dir: &Path| {
        let about = fs::metadata(dir.join("ns/mnt")).ok()?;
        Some((about.dev(), about.ino()))
    };
    if mounts(&dir)? != mounts(&proc.join("self"))? {
        return None;
    }
    let (path, replaced, runs, here) = running(&dir)?;
    let path = Path::new(&path);
    if at(path.to_str()?, replaced, &runs, &here)? != Program::Browser || !is_packaged(path) {
        return None;
    }
    if replaced && !came_through_here(&dir.join("exe"), path) {
        return None;
    }
    path.file_name()?.to_str().map(str::to_string)
}

/// Whether the file a process runs, at `link`, was opened through the very
/// mount that `path` is on here.
///
/// ALL ELSE THAT CAN BE ASKED OF A FILE THAT IS GONE CAN BE MADE TO LOOK RIGHT.
/// Its path is only where it was in the mount it was opened through, and any
/// program can have mounts of its own: it lays a file system over the
/// browser's directory, or binds an interpreter of root's over the browser's
/// file and waits for that to be upgraded, opens what it finds there, and hands
/// it to a process outside to run. That one then runs a file of root's, was at
/// the browser's path by the kernel's word, and sees the files this one does;
/// bound, it is on the same device as well. But through the mount that is here
/// nobody but root has had a file at that path.
fn came_through_here(link: &Path, path: &Path) -> bool {
    // Both are held until both are asked of, so that neither mount can go and
    // leave its number to the other.
    let (Ok(runs), Ok(here)) = (fs::File::open(link), fs::File::open(path)) else { return false };
    mount_of(&runs).is_some_and(|mount| Some(mount) == mount_of(&here))
}

/// The number of the mount a file was opened through, which no two mounts have
/// at one time, whoever made them.
fn mount_of(file: &fs::File) -> Option<u64> {
    let about = fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd())).ok()?;
    about.lines().find_map(|line| line.strip_prefix("mnt_id:")?.trim().parse().ok())
}

/// Whether nobody but root can have put the file at `path` there: it is in one
/// of the package manager's places, and every directory down to it is root's
/// alone to write.
///
/// WHOSE THE FILE IS SAYS TOO LITTLE. A file system says of its files whatever
/// it was made to say, and a program of the person's can have one mounted with
/// no password: over a directory of theirs, or from a file and under
/// /run/media, where every directory on the way is root's.
fn is_packaged(path: &Path) -> bool {
    let roots = |dir: &Path| {
        fs::metadata(dir).is_ok_and(|about| about.uid() == 0 && about.mode() & 0o022 == 0)
    };
    PACKAGED.iter().any(|place| path.starts_with(place)) && path.ancestors().skip(1).all(roots)
}

/// Whether processes `one` and `other` of `proc` run one program: the same
/// file, or, where an upgrade replaced it under the older of them, the
/// system's own at the same path.
pub fn is_one_program(proc: &Path, one: &str, other: &str) -> bool {
    let of = |who| running(&proc.join(who));
    let (Some((path, _, one, _)), Some((others, _, other, _))) = (of(one), of(other)) else {
        return false;
    };
    path == others && (one.which == other.which || (one.systems && other.systems))
}

/// The path of the file a process runs, whether it was replaced under it, that
/// file and the one at the path now.
fn running(dir: &Path) -> Option<(String, bool, File, File)> {
    let link = dir.join("exe");
    let path = fs::read_link(&link).ok()?;
    let text = path.to_str()?;
    // Replaced under it by an upgrade, the path is the old file's with
    // " (deleted)" after it.
    let (text, replaced) = match text.strip_suffix(" (deleted)") {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    Some((text.to_string(), replaced, File::of(&link)?, File::of(Path::new(text))?))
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
    fn a_file_is_packaged_where_nobody_but_root_can_put_one() {
        assert!(is_packaged(Path::new("/usr/bin/env")));
        // Every directory on the way to these is root's alone as well.
        for path in ["/etc/passwd", "/firefox", "/opting/firefox", ""] {
            assert!(!is_packaged(Path::new(path)), "{path}");
        }
        assert!(!is_packaged(Path::new("/usr/there-is-no-such-place/firefox")));
    }

    /// The one place a case can have a file of root's under a browser's name:
    /// beside the test's own program, where that is one of the package
    /// manager's places and root's to write.
    fn a_place_of_roots() -> Option<PathBuf> {
        let here = std::env::current_exe().ok()?.parent()?.to_path_buf();
        if !is_packaged(&here.join("firefox")) {
            return None;
        }
        let place = here.join(format!("systems-browser-{}", std::process::id()));
        fs::create_dir(&place).ok()?;
        Some(place)
    }

    #[test]
    fn a_browser_to_be_given_something_is_roots_file_where_it_is_seen_from_here() {
        use std::os::unix::fs::{PermissionsExt, chown, symlink};
        let Some(place) = a_place_of_roots() else {
            let what = "a file of root's under a browser's name";
            let why = "not exercised: no place for one here, as root and under /opt";
            let _ = std::io::Write::write_all(
                &mut std::io::stdout(),
                format!("  skip {what} {why}\n").as_bytes(),
            );
            return;
        };
        let made = Made::new();
        let ns = |who: &str, which: &str| {
            let dir = made.proc().join(who).join("ns");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(which), "").unwrap();
            let _ = fs::remove_file(dir.join("mnt"));
            symlink(dir.join(which), dir.join("mnt")).unwrap();
            dir
        };
        let file = |name: &str| {
            let path = place.join(name);
            fs::write(&path, "").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            made.runs(path.to_str().unwrap());
            path
        };
        let own = ns("self", "ours").join("ours");
        let theirs = ns("42", "its").join("mnt");
        let told = || systems_browser(&made.proc(), Made::PID);

        // In mounts of its own, whatever its file is.
        let firefox = file("firefox");
        assert_eq!(told(), None);
        fs::remove_file(&theirs).unwrap();
        assert_eq!(told(), None);
        // In these.
        symlink(&own, &theirs).unwrap();
        assert_eq!(told().as_deref(), Some("firefox"));
        file("zen-bin");
        assert_eq!(told().as_deref(), Some("zen-bin"));
        // Not one of a browser's name that somebody else may write, or has.
        file("firefox");
        fs::set_permissions(&firefox, fs::Permissions::from_mode(0o775)).unwrap();
        assert_eq!(told(), None);
        fs::set_permissions(&firefox, fs::Permissions::from_mode(0o755)).unwrap();
        chown(&firefox, Some(65534), None).unwrap();
        assert_eq!(told(), None);
        chown(&firefox, Some(0), None).unwrap();
        assert_eq!(told().as_deref(), Some("firefox"));
        // Nor one where somebody else may put another.
        for (mode, owner) in [(0o775, 0), (0o757, 0), (0o755, 65534)] {
            fs::set_permissions(&place, fs::Permissions::from_mode(mode)).unwrap();
            chown(&place, Some(owner), None).unwrap();
            assert_eq!(told(), None, "{mode:o} {owner}");
        }
        fs::set_permissions(&place, fs::Permissions::from_mode(0o755)).unwrap();
        chown(&place, Some(0), None).unwrap();
        assert_eq!(told().as_deref(), Some("firefox"));
        // Nor one of another name, a program's of its own or a runner's.
        for name in ["gimp", "python3.14"] {
            file(name);
            assert_eq!(told(), None, "{name}");
        }

        // Replaced by an upgrade since it started, which is told by the end of
        // its path alone: so nobody else's word for it is taken.
        let gone = file("firefox (deleted)");
        assert_eq!(told().as_deref(), Some("firefox"));
        // One of root's that came through another mount, whatever its path.
        fs::remove_file(&gone).unwrap();
        symlink(ELSEWHERE, &gone).unwrap();
        assert!(File::of(&gone).unwrap().systems);
        assert_eq!(told(), None);
        fs::remove_file(&gone).unwrap();
        file("firefox (deleted)");
        assert_eq!(told().as_deref(), Some("firefox"));
        ns("42", "its");
        assert_eq!(told(), None);
        fs::remove_dir_all(&place).unwrap();
    }

    /// A file of root's that is on another mount than any browser's.
    const ELSEWHERE: &str = "/proc/version";

    #[test]
    fn a_file_came_through_the_mount_it_was_opened_through() {
        let made = Made::new();
        let (one, other) = (made.proc().join("one"), made.proc().join("other"));
        fs::write(&one, "").unwrap();
        fs::write(&other, "").unwrap();
        // Two files, and one: through one mount either way.
        assert!(came_through_here(&one, &other));
        assert!(came_through_here(&one, &one));
        let elsewhere = Path::new(ELSEWHERE);
        assert!(came_through_here(elsewhere, elsewhere));
        assert!(!came_through_here(elsewhere, &one));
        assert!(!came_through_here(&one, elsewhere));
        // What cannot be opened came through none.
        let none = made.proc().join("none");
        assert!(!came_through_here(&none, &one));
        assert!(!came_through_here(&one, &none));
        assert!(!came_through_here(&none, &none));
    }

    #[test]
    fn one_program_is_one_file_or_an_upgrade_of_it() {
        let made = Made::new();
        let (one, other) = (made.proc().join("one"), made.proc().join("other"));
        fs::write(&one, "").unwrap();
        fs::write(&other, "").unwrap();
        fs::create_dir(made.proc().join("self")).unwrap();
        let this = |path: &Path| {
            let link = made.proc().join("self/exe");
            let _ = fs::remove_file(&link);
            std::os::unix::fs::symlink(path, link).unwrap();
        };
        let same = || is_one_program(&made.proc(), "42", "self");
        this(&one);
        made.runs(one.to_str().unwrap());
        assert!(same());
        made.runs(other.to_str().unwrap());
        assert!(!same());
        // Replaced under the older of the two, it is one still where both are
        // the system's, which a file of the test's own is not taken for.
        let old = made.proc().join("one (deleted)");
        fs::write(&old, "").unwrap();
        fs::set_permissions(&old, std::os::unix::fs::PermissionsExt::from_mode(0o666)).unwrap();
        made.runs(old.to_str().unwrap());
        assert!(!same());
        // And of a process that is not there nothing is said.
        assert!(!is_one_program(&made.proc(), "43", "self"));
        assert!(!is_one_program(&made.proc(), "42", "43"));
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
