//! A browser at the other end of the socket: what it asks as it starts, which
//! is answered here and at once, and what it is asked.
//!
//! ANSWERED AT ONCE, BY A THREAD THAT DOES NOTHING ELSE. A browser asks for
//! its accessibility bus as it starts and opens no window until it has an
//! answer, so nothing that could keep one waiting is in that thread's way: no
//! lock held over a question, no vault, no compositor.
//!
//! TOLD THAT NOBODY LISTENS, for anything (`GetRegisteredEvents` and the two
//! lists of key listeners, each empty). A browser with one listener sends it
//! every key that is pressed in it, and one whose listener dies goes down with
//! it. So this asks, and is told nothing it did not ask for.

use std::collections::HashMap;
use std::io::Write;
use std::net::Shutdown;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use jayos_bitwarden_suggest::dbus::Value;
use serde::{Deserialize, Serialize};

use crate::door;
use crate::secret::Secret;
use crate::wire::{self, Gone, Message, Values};

const REGISTRY: &str = "org.a11y.atspi.Registry";
/// What the registry is called where there is only one end to call.
const REGISTRYS: &str = ":1.1";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const NOBODY: &str = "/org/a11y/atspi/null";
/// How long a browser may take to read what it was sent.
const READING: Duration = Duration::from_secs(1);

/// The two browsers there are fields of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Firefox,
    Zen,
}

impl Kind {
    /// The one whose program's file has this name.
    pub fn of(file: &str) -> Option<Self> {
        match file {
            "firefox" | "firefox-bin" => Some(Self::Firefox),
            "zen" | "zen-bin" => Some(Self::Zen),
            _ => None,
        }
    }

    /// Whether a window of this title is an ordinary one, by how the browser
    /// ends it. A private window is told by its title alone, and there in the
    /// browser's own language, so what is looked for is the ordinary ending
    /// and not the private one: a title in no words known here is refused.
    pub fn has_ordinary(self, title: &str) -> bool {
        let brand = match self {
            Self::Firefox => "Mozilla Firefox",
            Self::Zen => "Zen Browser",
        };
        let (rest, last) = title.rsplit_once(" — ").unwrap_or(("", title));
        if last == brand {
            return true;
        }
        // The small window Zen opens for a link from another program puts its
        // own name in the brand's place, and would leave a private window's
        // words before it.
        self == Self::Zen && last == "Little Zen" && !rest.contains(brand)
    }
}

/// One thing asked: a method of an object's, and its arguments.
pub struct Question {
    path: String,
    interface: &'static str,
    member: &'static str,
    values: Values,
}

pub fn question(
    path: &str,
    interface: &'static str,
    member: &'static str,
    values: Values,
) -> Question {
    Question { path: path.to_string(), interface, member, values }
}

/// What came back to one: its values, or None where the browser would not
/// say.
pub type Said = Option<Vec<Value>>;

/// Who waits for an answer, and which of their questions it is to.
type Waits = (usize, Sender<(usize, Option<Message>)>);

#[derive(Default)]
struct State {
    serial: u32,
    /// Who waits for the answer to each question.
    waiting: HashMap<u32, Waits>,
    /// What the browser calls itself, and its first object.
    root: Option<(String, String)>,
    gone: bool,
}

/// One connection to a browser's process.
pub struct Browser {
    /// Its number among all there have been, which no other has.
    pub number: u32,
    pub kind: Kind,
    pub pid: u32,
    /// The kernel's hold on that very process, which another of the same
    /// number is not.
    life: OwnedFd,
    stream: UnixStream,
    writing: Mutex<()>,
    state: Mutex<State>,
}

/// A lock whose holder may have panicked, which ends the program anyway.
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Browser {
    pub fn new(
        number: u32,
        kind: Kind,
        pid: u32,
        life: OwnedFd,
        stream: UnixStream,
    ) -> std::io::Result<Self> {
        stream.set_write_timeout(Some(READING))?;
        let (writing, state) = Default::default();
        Ok(Self { number, kind, pid, life, stream, writing, state })
    }

    /// Whether the other end is still the process it was, running the
    /// browser's own file.
    pub fn is_itself(&self) -> bool {
        door::lives(&self.life) && door::browser(Path::new("/proc"), self.pid) == Some(self.kind)
    }

    pub fn is_gone(&self) -> bool {
        held(&self.state).gone
    }

    /// Whether it has said where to begin asking.
    pub fn has_joined(&self) -> bool {
        held(&self.state).root.is_some()
    }

    pub fn root(&self) -> Option<String> {
        held(&self.state).root.as_ref().map(|(_, path)| path.clone())
    }

    /// The path of an object of its own, or None for a reference to nobody or
    /// to an object of some other program's.
    pub fn own(&self, reference: &Value) -> Option<String> {
        let [name, path] = reference.items() else { return None };
        let (name, path) = (name.text()?, path.text()?);
        let state = held(&self.state);
        let (own, _) = state.root.as_ref()?;
        (name == own && path != NOBODY).then(|| path.to_string())
    }

    /// Lets the connection go. Its thread ends, and the browser goes on
    /// without anybody to tell.
    pub fn leave(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
        let mut state = held(&self.state);
        state.gone = true;
        state.waiting.clear();
    }

    fn send(&self, bytes: &[u8]) -> Result<(), Gone> {
        let writing = held(&self.writing);
        // What was cut short leaves the browser reading the middle of
        // something, so it is the last that is sent.
        let sent = (&self.stream).write_all(bytes);
        drop(writing);
        sent.map_err(|_| {
            self.leave();
            Gone
        })
    }

    /// Asks everything in `questions` in one go, and waits for every answer
    /// until `by`. None where one did not come.
    pub fn ask(&self, questions: &[Question], by: Instant) -> Option<Vec<Said>> {
        let (tell, told) = mpsc::channel();
        let mut calls = Vec::new();
        let mut serials = Vec::new();
        {
            let mut state = held(&self.state);
            if state.gone {
                return None;
            }
            for (which, q) in questions.iter().enumerate() {
                let serial = state.next();
                state.waiting.insert(serial, (which, tell.clone()));
                serials.push(serial);
                calls.extend(wire::call(serial, &q.path, q.interface, q.member, &q.values));
            }
        }
        drop(tell);
        let answers = self.send(&calls).ok().and_then(|()| {
            let mut answers: Vec<Said> = vec![None; questions.len()];
            for _ in questions {
                let left = by.saturating_duration_since(Instant::now());
                let (which, answer) = told.recv_timeout(left).ok()?;
                answers[which] = answer.and_then(|a| a.values());
            }
            Some(answers)
        });
        if answers.is_none() {
            // What comes for these now is nobody's.
            let mut state = held(&self.state);
            serials.iter().for_each(|serial| drop(state.waiting.remove(serial)));
        }
        answers
    }

    /// Hands `secret` to one method of one object, and says whether the
    /// browser said it took it. The one message it is in is made in locked
    /// memory and written from there.
    pub fn hand(
        &self,
        path: &str,
        interface: &str,
        member: &str,
        secret: &[u8],
        by: Instant,
    ) -> Option<bool> {
        let (tell, told) = mpsc::channel();
        let serial = {
            let mut state = held(&self.state);
            if state.gone {
                return None;
            }
            let serial = state.next();
            state.waiting.insert(serial, (0, tell));
            serial
        };
        let message: Secret = wire::call_with(serial, path, interface, member, secret)?;
        let sent = self.send(message.bytes());
        drop(message);
        sent.ok()?;
        let left = by.saturating_duration_since(Instant::now());
        let (_, answer) = told.recv_timeout(left).ok()?;
        Some(matches!(answer?.values()?.first(), Some(Value::Bool(true))))
    }

    /// Reads what the browser says until it goes: answers what it asks, and
    /// hands each answer to whoever waits for it. `joined` is told once there
    /// is something to ask about.
    pub fn serve(self: &Arc<Self>, joined: impl Fn()) {
        let mut reading = &self.stream;
        while let Ok(message) = wire::read(&mut reading) {
            match message.kind {
                wire::CALL => {
                    let before = self.has_joined();
                    let answer = self.answer(&message);
                    if message.waits && self.send(&answer).is_err() {
                        break;
                    }
                    if !before && self.has_joined() {
                        joined();
                    }
                }
                wire::ANSWER | wire::ERROR => {
                    let who = message.to.and_then(|to| held(&self.state).waiting.remove(&to));
                    if let Some((which, tell)) = who {
                        let said = (message.kind == wire::ANSWER).then_some(message);
                        let _ = tell.send((which, said));
                    }
                }
                // A signal, or nothing there is.
                _ => {}
            }
        }
        self.leave();
    }

    /// The answer to what a browser asks of a bus, and of the registry on it,
    /// where there is neither.
    fn answer(&self, call: &Message) -> Vec<u8> {
        let mine = format!(":1.{}", u64::from(self.number) + 1);
        let words = call.values().unwrap_or_default();
        let first = words.first().and_then(Value::text).unwrap_or_default();
        let known = [REGISTRY, REGISTRYS].contains(&first);
        let none = Values::default;
        let said = match (call.interface.as_str(), call.member.as_str()) {
            ("org.freedesktop.DBus", member) => match member {
                "Hello" => Some(none().text(&mine)),
                "AddMatch" | "RemoveMatch" => Some(none()),
                "NameHasOwner" => Some(none().yes(known || first == mine)),
                "GetNameOwner" if known => Some(none().text(REGISTRYS)),
                "GetNameOwner" if first == mine => Some(none().text(&mine)),
                "StartServiceByName" | "RequestName" | "ReleaseName" => Some(none().number(1)),
                "ListNames" => Some(none().texts(&[REGISTRY, REGISTRYS, &mine])),
                "GetId" => Some(none().text(&"0".repeat(32))),
                _ => None,
            },
            ("org.freedesktop.DBus.Peer", "Ping") => Some(none()),
            ("org.a11y.atspi.Socket", "Embed") => {
                if let Some([Value::Text(name), Value::Text(path)]) =
                    words.first().map(Value::items)
                {
                    held(&self.state).root = Some((name.clone(), path.clone()));
                }
                Some(none().object(REGISTRYS, ROOT))
            }
            ("org.a11y.atspi.Socket", "Unembed") => Some(none()),
            ("org.a11y.atspi.Registry", "GetRegisteredEvents") => Some(none().none_of("(ss)")),
            ("org.a11y.atspi.DeviceEventController", member) => match member {
                "GetKeystrokeListeners" => Some(none().none_of("(souua(iisi)u(bbb))")),
                "GetDeviceEventListeners" => Some(none().none_of("(sou)")),
                // Nobody asked for one, so none comes. One that did is let go
                // unread, and the browser told to go on with it.
                "NotifyListenersSync" => Some(none().yes(false)),
                "NotifyListenersAsync" => Some(none()),
                _ => None,
            },
            _ => None,
        };
        let serial = held(&self.state).next();
        match said {
            Some(said) => wire::answer(serial, call.serial, &said),
            None => wire::refusal(serial, call.serial),
        }
    }
}

impl State {
    /// The number of the next message to go out, which is never nought.
    fn next(&mut self) -> u32 {
        self.serial = self.serial.checked_add(1).unwrap_or(1);
        self.serial
    }
}

impl AsRawFd for Browser {
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.stream.as_raw_fd()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_is_told_by_the_whole_name_of_its_file() {
        for (file, kind) in [
            ("firefox", Some(Kind::Firefox)),
            ("firefox-bin", Some(Kind::Firefox)),
            ("zen", Some(Kind::Zen)),
            ("zen-bin", Some(Kind::Zen)),
            ("firefox-esr", None),
            ("firefoxy", None),
            ("librewolf", None),
            ("chromium", None),
            ("Zen", None),
            ("", None),
        ] {
            assert_eq!(Kind::of(file), kind, "{file}");
        }
    }

    /// A private window's title in each way the browsers' languages have of
    /// wording it, the brand first, last and in the middle, and none taken
    /// for an ordinary one.
    #[test]
    fn a_window_is_ordinary_by_the_end_of_its_title() {
        for title in ["Sign in — Mozilla Firefox", "Mozilla Firefox", "a — b — Mozilla Firefox"]
        {
            assert!(Kind::Firefox.has_ordinary(title), "{title}");
            assert!(!Kind::Zen.has_ordinary(title), "{title}");
        }
        for title in ["Sign in — Zen Browser", "Zen Browser", "Sign in — Little Zen", "Little Zen"]
        {
            assert!(Kind::Zen.has_ordinary(title), "{title}");
            assert!(!Kind::Firefox.has_ordinary(title), "{title}");
        }
        for (kind, brand) in [(Kind::Firefox, "Mozilla Firefox"), (Kind::Zen, "Zen Browser")] {
            for private in [
                "{} Private Browsing",
                "{} Privater Modus",
                "Navigation privée de {}",
                "{}-privénavigatie",
                "{} (Navegació privada)",
                "{} — tryb prywatny",
                "{} - приватно прегледање",
                "Приватный просмотр {}",
                "{}: Zasebno brskanje",
                "Тамошобинии хусусии «{}»",
                "{} 隐私浏览",
            ] {
                let end = private.replace("{}", brand);
                for title in [format!("Sign in — {end}"), end.clone()] {
                    assert!(!kind.has_ordinary(&title), "{title}");
                    // With the page's own title made to look like the end of
                    // an ordinary window's.
                    assert!(!kind.has_ordinary(&format!("— {brand} — {title}")), "{title}");
                }
            }
            // A page can put what it likes before the end, and never at it.
            assert!(!kind.has_ordinary(&format!("{brand} — Sign in")));
            assert!(!kind.has_ordinary(&format!("Sign in - {brand}")));
            assert!(!kind.has_ordinary(""));
        }
        for title in [
            "Sign in — Zen Browser Private Browsing — Little Zen",
            "Navigation privée de Zen Browser — Little Zen",
            "Little Zen — Zen Browser Private Browsing",
            "Sign in — Mini Zen",
        ] {
            assert!(!Kind::Zen.has_ordinary(title), "{title}");
        }
        // Another build of either has a brand of its own, and is left alone.
        for title in ["Sign in — Firefox Nightly", "Sign in — Firefox Developer Edition"] {
            assert!(!Kind::Firefox.has_ordinary(title), "{title}");
        }
    }
}
