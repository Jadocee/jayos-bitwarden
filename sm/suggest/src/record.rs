//! The tabs a Firefox has open, from its record of them:
//! `sessionstore-backups/recovery.jsonlz4` in the profile, which it writes to
//! bring a session back after a crash, an LZ4 block of JSON behind Mozilla's
//! own first bytes.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::uri::Page;

/// What the file begins with, before the size of what it holds.
pub(crate) const MAGIC: &[u8; 8] = b"mozLz40\0";
/// The most that is read, and the most it may hold: a session of thousands of
/// tabs is a tenth of either.
const MOST_READ: u64 = 24 * 1024 * 1024;
const MOST_HELD: usize = 128 * 1024 * 1024;

/// A record, as much of it as is read.
pub struct Record {
    /// When it was written, and when the session it is of began.
    pub written: SystemTime,
    pub began: SystemTime,
    windows: Vec<Window>,
}

#[derive(Deserialize)]
struct Told {
    #[serde(default)]
    windows: Vec<Window>,
    session: Session,
}

#[derive(Deserialize)]
struct Session {
    /// In milliseconds since 1970.
    #[serde(rename = "startTime")]
    began: u64,
}

#[derive(Deserialize)]
struct Window {
    #[serde(default)]
    tabs: Vec<Tab>,
    #[serde(default, rename = "isPrivate")]
    private: bool,
}

/// A tab is every page it is at, has come from and can go on to.
#[derive(Deserialize)]
struct Tab {
    #[serde(default)]
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    url: String,
    #[serde(default)]
    title: Option<String>,
}

/// The record of `profile`.
pub fn read(profile: &Path) -> Option<Record> {
    let file = fs::File::open(profile.join("sessionstore-backups/recovery.jsonlz4")).ok()?;
    let about = file.metadata().ok()?;
    if !about.is_file() || about.len() > MOST_READ {
        return None;
    }
    let mut packed = Vec::with_capacity(about.len() as usize);
    file.take(MOST_READ).read_to_end(&mut packed).ok()?;
    let rest = packed.strip_prefix(MAGIC)?;
    let size = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    let told: Told = serde_json::from_slice(&unpack(rest.get(4..)?, size)?).ok()?;
    Some(Record {
        written: about.modified().ok()?,
        began: UNIX_EPOCH.checked_add(Duration::from_millis(told.session.began))?,
        windows: told.windows,
    })
}

impl Record {
    /// Every page of a window that is not private whose title is `title`, None
    /// for one that is on no site: a file, or a page of the browser's own.
    pub fn titled(&self, title: &str) -> Vec<Option<Page>> {
        self.windows
            .iter()
            .filter(|window| !window.private)
            .flat_map(|window| &window.tabs)
            .flat_map(|tab| &tab.entries)
            .filter(|entry| entry.title.as_deref().map(str::trim) == Some(title))
            .map(|entry| Page::at(&entry.url))
            .collect()
    }
}

/// An LZ4 block of `size` bytes unpacked, or None for one that is not.
pub fn unpack(packed: &[u8], size: usize) -> Option<Vec<u8>> {
    if size > MOST_HELD {
        return None;
    }
    // A length that filled its four bits goes on, a byte at a time, for as
    // long as each byte is full.
    fn length(packed: &[u8], at: &mut usize, start: usize) -> Option<usize> {
        let mut long = start;
        if start == 15 {
            loop {
                let more = *packed.get(*at)?;
                *at += 1;
                long = long.checked_add(usize::from(more))?;
                if more != 255 {
                    break;
                }
            }
        }
        Some(long)
    }

    let mut out: Vec<u8> = Vec::with_capacity(size);
    let mut at = 0;
    loop {
        let token = *packed.get(at)?;
        at += 1;
        let literals = length(packed, &mut at, usize::from(token >> 4))?;
        let end = at.checked_add(literals)?;
        if out.len() + literals > size {
            return None;
        }
        out.extend_from_slice(packed.get(at..end)?);
        at = end;
        // The last run is of literals alone.
        if at == packed.len() {
            return (out.len() == size).then_some(out);
        }
        let back = usize::from(u16::from_le_bytes(packed.get(at..at + 2)?.try_into().ok()?));
        at += 2;
        let copied = length(packed, &mut at, usize::from(token & 15))? + 4;
        let from = out.len().checked_sub(back).filter(|_| back > 0)?;
        if out.len() + copied > size {
            return None;
        }
        // It may run over what it is writing, a byte at a time then.
        if back >= copied {
            out.extend_from_within(from..from + copied);
        } else {
            for n in from..from + copied {
                out.push(out[n]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::pack;

    #[test]
    fn a_block_unpacked() {
        // "abcabcabcabcX": three literals, a run that goes over itself, one more.
        let packed = [0x35, b'a', b'b', b'c', 3, 0, 0x10, b'X'];
        assert_eq!(unpack(&packed, 13).as_deref(), Some(&b"abcabcabcabcX"[..]));
        // A long run of each: 20 literals, then 300 copied from 20 back.
        let mut long = vec![0xff, 5];
        long.extend_from_slice(b"abcdefghijklmnopqrst");
        long.extend_from_slice(&[20, 0, 255, 26, 0x00]);
        let out = unpack(&long, 320).expect("unpacked");
        assert_eq!(out.len(), 320);
        assert!(out.chunks(20).all(|c| c == b"abcdefghijklmnopqrst"));
    }

    #[test]
    fn what_is_no_block_is_refused() {
        for (packed, size) in [
            (&[][..], 0),
            (&[0x35, b'a'][..], 13),
            (&[0x35, b'a', b'b', b'c', 9, 0, 0x10, b'X'][..], 13), // from before the start
            (&[0x35, b'a', b'b', b'c', 0, 0, 0x10, b'X'][..], 13), // from nowhere
            (&[0x35, b'a', b'b', b'c', 3, 0, 0x10, b'X'][..], 12), // longer than it said
            (&[0x35, b'a', b'b', b'c', 3, 0, 0x10, b'X'][..], 14), // shorter
            (&[0xff, 255, 255, 255][..], 100),
            (&[0x35, b'a', b'b', b'c', 3][..], 13),
        ] {
            assert_eq!(unpack(packed, size), None, "{packed:?} {size}");
        }
        assert_eq!(unpack(&[0], usize::MAX), None);
    }

    /// A profile whose record is this text.
    fn told(text: &[u8]) -> Option<Record> {
        let made = crate::made::Made::new();
        fs::create_dir_all(made.profile().join("sessionstore-backups")).expect("made");
        fs::write(made.profile().join("sessionstore-backups/recovery.jsonlz4"), pack(text))
            .expect("written");
        read(&made.profile())
    }

    /// The site of each page with the title, `?` for one on none.
    fn sites(text: &str, title: &str) -> Option<Vec<String>> {
        let named = |page: &Option<Page>| page.as_ref().map_or("?".to_string(), Page::site);
        Some(told(text.as_bytes())?.titled(title).iter().map(named).collect())
    }

    #[test]
    fn every_page_with_the_title() {
        let text = r#"{"version":["sessionrestore",1],"session":{"startTime":1000,"lastUpdate":2},"selectedWindow":1,
            "cookies":[{"value":"x"}],"windows":[
            {"selected":1,"tabs":[
                {"entries":[{"url":"https://a.example/","title":"T"},{"url":"https://b.example/","title":" T "},
                            {"url":"https://c.example/","title":"C","children":[{"url":"https://frame.example/","title":"T"}]}],"index":3,"image":null},
                {"entries":[{"url":"https://d.example/","title":"T"}],"index":1},
                {"entries":[]}, {}]},
            {"isPrivate":true,"tabs":[{"entries":[{"url":"https://private.example/","title":"T"}]}]}]}"#;
        assert_eq!(
            sites(text, "T"),
            Some(vec!["a.example".into(), "b.example".into(), "d.example".into()])
        );
        assert_eq!(sites(text, "C"), Some(vec!["c.example".into()]));
        assert_eq!(sites(text, "t"), Some(vec![]));
        let record = told(text.as_bytes()).expect("read");
        assert_eq!(record.began, UNIX_EPOCH + Duration::from_secs(1));
    }

    #[test]
    fn a_page_on_no_site_is_one_of_them() {
        for url in ["about:blank", "file:///home/a/x.html", "moz-extension://x/y.html", ""] {
            let text = format!(
                r#"{{"session":{{"startTime":1}},"windows":[{{"tabs":[{{"entries":[{{"url":"https://a.example/","title":"T"}},{{"url":"{url}","title":"T"}}]}}]}}]}}"#
            );
            assert_eq!(sites(&text, "T"), Some(vec!["a.example".into(), "?".into()]), "{url}");
        }
    }

    #[test]
    fn what_is_no_record_is_none() {
        for text in
            ["", "{", "7", "{}", r#"{"session":{}}"#, r#"{"session":{"startTime":1},"windows":7}"#]
        {
            assert!(told(text.as_bytes()).is_none(), "{text}");
        }
        assert!(told(b"\xff").is_none());
        let made = crate::made::Made::new();
        assert!(read(&made.profile()).is_none());
        // One whole but for Mozilla's first bytes.
        let dir = made.profile().join("sessionstore-backups");
        fs::create_dir_all(&dir).expect("made");
        let mut packed = pack(br#"{"session":{"startTime":1}}"#);
        fs::write(dir.join("recovery.jsonlz4"), &packed).expect("written");
        assert!(read(&made.profile()).is_some());
        packed[6] = b'1';
        fs::write(dir.join("recovery.jsonlz4"), &packed).expect("written");
        assert!(read(&made.profile()).is_none());
    }
}
