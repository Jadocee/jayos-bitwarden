//! What goes between this and the shell: a line of JSON at a time, each way.
//!
//! NO LINE STARTS A FILL but one, `press`, and it starts one only for an offer
//! this made and still stands by (mind.rs). It comes down the pipe the shell
//! opened as it started this, which no other program has the end of.
//!
//! WHAT A PERSON TYPED COMES DOWN IT TOO, a PIN or a master password, on a
//! line of its own after the press that says so. So every byte of the pipe is
//! read into locked memory, wiped before the next is waited for, and that one
//! line is put nowhere else.

use std::io::{self, Read, Write};
use std::sync::mpsc::Receiver;

use jayos_bitwarden_suggest::rule::Address;
use serde::{Deserialize, Serialize};

use crate::browser::Kind;
use crate::secret::Secret;

/// The longest line: ten thousand logins' addresses are a tenth of it.
const LONGEST: usize = 32 * 1024 * 1024;
/// The longest thing that is typed. Bitwarden's own limit is far below it.
const LONGEST_TYPED: usize = 16 * 1024;
/// How much of the pipe is read at a time.
const PART: usize = 16 * 1024;

/// What the shell says, any of it on one line.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Line {
    /// Which browsers the person chose.
    pub browsers: Option<Vec<Kind>>,
    /// Whether there is an offer while the vault is locked.
    pub offer_unlock: Option<bool>,
    /// Whether a fill waits for a PIN, a face or the master password.
    pub ask_first: Option<bool>,
    /// That there is nothing to offer now: the screen is shared, recorded,
    /// dimmed or locked.
    pub quiet: Option<bool>,
    pub locked: bool,
    /// The logins of a vault that is open, by id and addresses alone.
    pub logins: Option<Vec<Login>>,
    /// That the vault was opened from the pill, so that it is worth saying
    /// that no login is for the page it was on.
    pub tell: bool,
    pub press: Option<Press>,
    pub ping: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct Login {
    pub id: String,
    #[serde(default)]
    pub uris: Vec<Address>,
}

/// Where a person pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum From {
    Pill,
    /// The vault's popup, which has the keyboard until it has gone.
    Popup,
}

/// What a person showed that it is them with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum With {
    Master,
    Pin,
    Face,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Press {
    /// The offer's number, and the login's id.
    pub offer: u64,
    pub id: String,
    pub from: From,
    pub with: Option<With>,
    /// Whether the next line is what was typed.
    #[serde(default)]
    pub typed: bool,
}

/// The shell's pipe, read by the line.
pub struct Lines<R> {
    from: R,
    part: Secret,
    at: usize,
}

impl<R: Read> Lines<R> {
    pub fn of(from: R) -> io::Result<Self> {
        Ok(Self { from, part: Secret::with_room(PART)?, at: 0 })
    }

    /// Hands the next line to `keep`, a piece at a time and without its end.
    /// False where there is no more, and where `keep` would not have it.
    fn line(&mut self, mut keep: impl FnMut(&[u8]) -> bool) -> io::Result<bool> {
        loop {
            if self.at == self.part.bytes().len() {
                self.part.wipe();
                self.at = 0;
                if self.part.read_some(&mut self.from)? == 0 {
                    return Ok(false);
                }
            }
            let left = &self.part.bytes()[self.at..];
            let end = left.iter().position(|byte| *byte == b'\n');
            if !keep(&left[..end.unwrap_or(left.len())]) {
                return Ok(false);
            }
            self.at += end.map_or(left.len(), |end| end + 1);
            if end.is_some() {
                return Ok(true);
            }
        }
    }

    /// What the shell says next, and what was typed where it says that
    /// something was. None at the end, and at the first line that is none of
    /// the shell's: whatever wrote it, there is nothing to go on with.
    pub fn hear(&mut self) -> Option<(Line, Option<Secret>)> {
        let mut text = Vec::new();
        let whole = self.line(|piece| {
            text.extend_from_slice(piece);
            text.len() <= LONGEST
        });
        if !whole.ok()? {
            return None;
        }
        // A list of the values alone would be read as well.
        let line: Line = text.starts_with(b"{").then(|| serde_json::from_slice(&text).ok())??;
        if !line.press.as_ref().is_some_and(|press| press.typed) {
            return Some((line, None));
        }
        let mut typed = Secret::with_room(LONGEST_TYPED).ok()?;
        let whole = self.line(|piece| typed.put(piece));
        whole.ok()?.then_some((line, Some(typed)))
    }
}

/// An offer, as it is told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub number: u64,
    pub browser: Kind,
    /// The host of the page, and its port where that is an odd one.
    pub site: String,
    pub logins: Vec<Offered>,
    /// That the vault is locked, so that whose the page is cannot be told.
    pub locked: bool,
    /// Whether the focus is in the sign-in. It is not while the popup has the
    /// keyboard, and then there is no pill.
    pub focus: bool,
    /// Where the field is on the desktop, and its window: x, y, wide, high.
    pub field: [i32; 4],
    pub window: [i32; 4],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offered {
    pub id: String,
    /// Whether the page's very host is one the login has saved.
    pub own: bool,
}

/// How a press ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    Filled,
    /// Filled, but for a name that was in the text field already.
    Named,
    /// The page kept fewer characters than it was given.
    Short,
    /// The page, or the field, is not as it was.
    Changed,
    /// Another window is in front, the session is locked, or the screen is
    /// being shared.
    Left,
    /// A PIN, a face or the master password is wanted first.
    Asks,
    /// What was typed, or shown, is not it.
    Wrong,
    /// The vault's own addresses for the login are not this page's.
    Other,
    /// The vault would not give it.
    Failed,
    /// The browser took nothing.
    Unwritten,
    /// Pressed too soon after it came up, or moved.
    Soon,
    /// There is no such offer, now.
    Stale,
    /// Another is being filled.
    Busy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ended {
    pub offer: u64,
    pub why: Why,
    /// The package's own sentence, where it has one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub says: String,
}

/// What this says to the shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Say {
    Listening(bool),
    Pong(u64),
    /// The chosen browsers that are connected.
    Browsers(Vec<Kind>),
    Offer(Option<Offer>),
    Fill(Ended),
}

/// Writes each thing there is to say, until the shell is gone.
pub fn say(what: &Receiver<Say>, mut to: impl Write) {
    for one in what {
        let Ok(mut line) = serde_json::to_vec(&one) else { return };
        line.push(b'\n');
        if to.write_all(&line).and_then(|()| to.flush()).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<(Line, Option<Vec<u8>>)> {
        // A byte at a time and all at once come to the same.
        let mut lines = Lines::of(text.as_bytes()).unwrap();
        let mut got = Vec::new();
        while let Some((line, typed)) = lines.hear() {
            got.push((line, typed.map(|t| t.bytes().to_vec())));
        }
        got
    }

    #[test]
    fn a_line_says_any_of_it() {
        let got = all(concat!(
            r#"{"browsers":["zen","firefox"],"offerUnlock":true,"askFirst":false,"quiet":true}"#,
            "\n",
            r#"{"locked":true}"#,
            "\n",
            r#"{"logins":[{"id":"a","uris":[{"uri":"https://bank.test","match":null}]},{"id":"b"}],"tell":true}"#,
            "\n",
            r#"{"ping":7}"#,
            "\n",
        ));
        assert_eq!(got.len(), 4);
        let first = &got[0].0;
        assert_eq!(first.browsers, Some(vec![Kind::Zen, Kind::Firefox]));
        assert_eq!((first.offer_unlock, first.ask_first), (Some(true), Some(false)));
        assert_eq!((first.quiet, first.locked), (Some(true), false));
        assert!(got[1].0.locked && got[1].0.logins.is_none());
        let logins = got[2].0.logins.as_ref().unwrap();
        assert_eq!((logins.len(), got[2].0.tell), (2, true));
        assert_eq!(logins[0].uris[0].uri.as_deref(), Some("https://bank.test"));
        assert_eq!(got[3].0.ping, Some(7));
    }

    #[test]
    fn what_was_typed_is_the_line_after_and_no_other() {
        let press = r#"{"press":{"offer":3,"id":"a","from":"popup","with":"master","typed":true}}"#;
        let got = all(&format!("{press}\ncorrect {{\"horse\":1}} \n{{\"ping\":1}}\n"));
        assert_eq!(got.len(), 2);
        let it = got[0].0.press.as_ref().unwrap();
        assert_eq!((it.offer, it.from, it.with), (3, From::Popup, Some(With::Master)));
        assert_eq!(got[0].1.as_deref(), Some(b"correct {\"horse\":1} ".as_slice()));
        assert_eq!(got[1].0.ping, Some(1));
        // Typed as nothing, and typed over the end of one piece read.
        assert_eq!(all(&format!("{press}\n\n"))[0].1.as_deref(), Some(b"".as_slice()));
        let ping = format!("{{\"ping\":1{}}}\n", " ".repeat(PART - 12));
        let got = all(&format!("{ping}{press}\nsplit in two\n"));
        assert_eq!(got[1].1.as_deref(), Some(b"split in two".as_slice()));
        // Too long to have been typed.
        assert!(all(&format!("{press}\n{}\n", "a".repeat(LONGEST_TYPED + 1))).is_empty());
        // And cut off before its end: no press at all.
        assert!(all(&format!("{press}\nhalf")).is_empty());
    }

    /// A pipe that gives one piece at each read, and looks at where it is to
    /// be put before it puts it there.
    struct Pieces(Vec<Vec<u8>>);

    impl Read for Pieces {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            assert_eq!(into.len(), PART);
            assert!(into.iter().all(|byte| *byte == 0), "a piece is there still");
            if self.0.is_empty() {
                return Ok(0);
            }
            let piece = self.0.remove(0);
            into[..piece.len()].copy_from_slice(&piece);
            Ok(piece.len())
        }
    }

    /// While the next line is waited for, which may be for hours, nothing of
    /// what was typed is where it was read into.
    #[test]
    fn what_was_read_is_gone_before_the_next_is_waited_for() {
        let press = r#"{"press":{"offer":3,"id":"a","from":"pill","with":"pin","typed":true}}"#;
        for pieces in [
            vec![format!("{press}\n2468\n"), "{\"ping\":1}\n".into()],
            vec![press.into(), "\n24".into(), "68\n{\"pi".into(), "ng\":1}\n".into()],
        ] {
            let mut lines =
                Lines::of(Pieces(pieces.into_iter().map(String::into_bytes).collect())).unwrap();
            let (_, typed) = lines.hear().unwrap();
            assert_eq!(typed.unwrap().bytes(), b"2468");
            assert_eq!(lines.hear().unwrap().0.ping, Some(1));
            assert!(lines.hear().is_none());
        }
    }

    #[test]
    fn a_line_that_is_not_the_shells_is_the_last() {
        for odd in [
            "",
            "[]",
            "fill",
            r#"{"fill":1}"#,
            r#"{"browsers":["chromium"]}"#,
            r#"{"press":{"offer":1,"id":"a","from":"shortcut"}}"#,
            r#"{"press":{"offer":1,"id":"a"}}"#,
            r#"{"press":{"offer":1,"id":"a","from":"pill","with":"nothing"}}"#,
        ] {
            assert!(all(&format!("{odd}\n{{\"ping\":1}}\n")).is_empty(), "{odd}");
        }
    }

    #[test]
    fn what_is_said_is_a_line_each() {
        let (tell, told) = std::sync::mpsc::channel();
        let offer = Offer {
            number: 4,
            browser: Kind::Zen,
            site: "bank.test".into(),
            logins: vec![Offered { id: "a".into(), own: true }],
            locked: false,
            focus: true,
            field: [1, 2, 3, 4],
            window: [0, 0, 9, 9],
        };
        let ended = |why, says: &str| Say::Fill(Ended { offer: 4, why, says: says.into() });
        for one in [
            Say::Listening(true),
            Say::Pong(9),
            Say::Browsers(vec![Kind::Firefox]),
            Say::Offer(Some(offer)),
            Say::Offer(None),
            ended(Why::Filled, ""),
            ended(Why::Failed, "No."),
        ] {
            tell.send(one).unwrap();
        }
        drop(tell);
        let mut out = Vec::new();
        say(&told, &mut out);
        let want = [
            r#"{"listening":true}"#,
            r#"{"pong":9}"#,
            r#"{"browsers":["firefox"]}"#,
            r#"{"offer":{"number":4,"browser":"zen","site":"bank.test","logins":[{"id":"a","own":true}],"locked":false,"focus":true,"field":[1,2,3,4],"window":[0,0,9,9]}}"#,
            r#"{"offer":null}"#,
            r#"{"fill":{"offer":4,"why":"filled"}}"#,
            r#"{"fill":{"offer":4,"why":"failed","says":"No."}}"#,
        ];
        assert_eq!(String::from_utf8(out).unwrap(), want.join("\n") + "\n");
    }
}
