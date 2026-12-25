//! What the cases in this crate are made of: a `/proc` with one process in it,
//! a Firefox's profile, and a bus that answers out of a table.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::symlink;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::dbus::{Reading, Value, pad, put_text};
use crate::history::checksum;
use crate::record::MAGIC;

static EACH: AtomicU32 = AtomicU32::new(0);

/// A directory of a case's own, gone after it, with a `/proc` in it.
pub struct Made {
    dir: PathBuf,
}

impl Made {
    pub const PID: u32 = 42;

    pub fn new() -> Self {
        let name =
            format!("suggest-{}-{}", std::process::id(), EACH.fetch_add(1, Ordering::Relaxed));
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(dir.join("proc/42/fd")).expect("made");
        fs::create_dir_all(dir.join("proc/42/root")).expect("made");
        Self { dir }
    }

    pub fn proc(&self) -> PathBuf {
        self.dir.join("proc")
    }

    pub fn runs(&self, path: &str) {
        let link = self.dir.join("proc/42/exe");
        let _ = fs::remove_file(&link);
        symlink(path, link).expect("linked");
    }

    /// The process a Flatpak's, by the file at its root.
    pub fn flatpak(&self, text: &str) {
        fs::write(self.dir.join("proc/42/root/.flatpak-info"), text).expect("written");
    }

    pub fn holds(&self, path: &str) {
        let dir = self.dir.join("proc/42/fd");
        let next = fs::read_dir(&dir).expect("read").count();
        symlink(path, dir.join(next.to_string())).expect("linked");
    }

    /// Where the process's Firefox keeps its profile, from here.
    pub fn profile(&self) -> PathBuf {
        self.dir.join("proc/42/root/home/a/profile")
    }

    /// The process a Firefox, out of a Flatpak, with its profile as told.
    pub fn firefox(&self, told: &Firefox) {
        self.flatpak("[Application]\nname=org.mozilla.firefox\n");
        self.holds("/home/a/profile/.parentlock");
        let dir = self.profile().join("sessionstore-backups");
        fs::create_dir_all(&dir).expect("made");
        let file = dir.join("recovery.jsonlz4");
        fs::write(&file, pack(&record(told))).expect("written");
        let file = fs::File::options().write(true).open(file).expect("there");
        file.set_modified(SystemTime::now() - Duration::from_secs(Firefox::RECORD)).expect("set");
        places(&self.profile(), told);
    }

    /// A bus that answers from `table`, and its address.
    pub fn bus(&self, table: Vec<Told>) -> String {
        let path = self.dir.join(format!("bus-{}", EACH.fetch_add(1, Ordering::Relaxed)));
        let listener = UnixListener::bind(&path).expect("bound");
        let address = format!("unix:path={}", path.display());
        let own = address.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                serve(stream, &table, &own);
            }
        });
        address
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// A page: its address and its title.
pub type At = (&'static str, &'static str);

/// What a Firefox's own files say of it.
#[derive(Debug)]
pub struct Firefox {
    /// Each tab as the pages it has been to, at its last.
    pub tabs: Vec<Vec<At>>,
    /// The pages gone to, each with how many seconds ago and which kind of
    /// visit it was.
    pub visits: Vec<(u64, At, i64)>,
    /// How many seconds ago a visit was that has nothing to do with the case.
    pub last_visit: u64,
}

impl Default for Firefox {
    fn default() -> Self {
        Self { tabs: Vec::new(), visits: Vec::new(), last_visit: 600 }
    }
}

impl Firefox {
    /// How many seconds ago the record was written, and the session began.
    const RECORD: u64 = 40;
    const BEGAN: u64 = 7_200;

    /// One at `at` in the tab in front, and another tab elsewhere.
    pub fn on(url: &'static str, title: &'static str) -> Self {
        Self {
            tabs: vec![vec![(url, title)], vec![("https://elsewhere.example/", "Another")]],
            ..Self::default()
        }
    }
}

fn ago(seconds: u64) -> Duration {
    let then = SystemTime::now() - Duration::from_secs(seconds);
    then.duration_since(UNIX_EPOCH).expect("since 1970")
}

fn record(told: &Firefox) -> Vec<u8> {
    let page = |(url, title): &At| serde_json::json!({"url": url, "title": title});
    let tabs: Vec<serde_json::Value> = told
        .tabs
        .iter()
        .map(|t| serde_json::json!({"index": t.len(), "entries": t.iter().map(page).collect::<Vec<_>>()}))
        .collect();
    serde_json::json!({
        "session": {"startTime": ago(Firefox::BEGAN).as_millis() as u64},
        "windows": [{"tabs": tabs}]
    })
    .to_string()
    .into_bytes()
}

/// The history as told: half of its writing folded in and half in its log.
fn places(profile: &Path, told: &Firefox) {
    let mut book = Sheets::new(4096);
    let mut visits = vec![(told.last_visit, ("https://long.example/", "Long ago"), 1)];
    visits.extend(told.visits.iter().copied());
    visits.sort_by_key(|(ago, ..)| std::cmp::Reverse(*ago));
    let pages: Vec<(i64, Vec<Cell>)> = visits
        .iter()
        .enumerate()
        .map(|(n, (_, (url, title), _))| {
            (n as i64 + 1, vec![Cell::Nothing, Cell::text(url), Cell::text(title)])
        })
        .collect();
    let visits: Vec<(i64, Vec<Cell>)> = visits
        .iter()
        .enumerate()
        .map(|(n, (seconds, _, kind))| {
            let date = ago(*seconds).as_micros() as i64;
            (
                n as i64 + 1,
                vec![
                    Cell::Nothing,
                    Cell::Number(n as i64 + 1),
                    Cell::Number(date),
                    Cell::Number(*kind),
                ],
            )
        })
        .collect();
    let places = book.table(&pages, 3);
    let dates = book.table(&visits, 3);
    book.tables(&[
        ("moz_places", places, "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR)"),
        (
            "moz_historyvisits",
            dates,
            "CREATE TABLE moz_historyvisits (id INTEGER PRIMARY KEY, place_id INTEGER, visit_date INTEGER, visit_type INTEGER)",
        ),
    ]);
    fs::write(profile.join("places.sqlite"), book.file()).expect("written");
}

/// A value of a row.
#[derive(Clone)]
pub enum Cell {
    Nothing,
    Number(i64),
    Text(String),
}

impl Cell {
    pub fn text(text: &str) -> Self {
        Self::Text(text.to_string())
    }
}

fn put_varint(out: &mut Vec<u8>, n: u64) {
    if n > u64::MAX >> 8 {
        // Nine bytes, the last of them whole.
        out.extend((1..=8).rev().map(|i| 0x80 | (n >> (7 * i + 1)) as u8));
        out.push(n as u8);
        return;
    }
    let long = (1..=8).find(|i| n >> (7 * i) == 0).unwrap_or(8);
    out.extend((0..long).rev().map(|i| (n >> (7 * i)) as u8 & 0x7f | if i > 0 { 0x80 } else { 0 }));
}

/// A database as SQLite lays one out, a page after another.
pub struct Sheets {
    pub size: usize,
    pub pages: Vec<Vec<u8>>,
}

impl Sheets {
    pub fn new(size: usize) -> Self {
        Self { size, pages: vec![Vec::new()] }
    }

    fn leaf(&self, rows: &[(i64, Vec<Cell>)], head: usize) -> Vec<u8> {
        let mut page = vec![0; self.size];
        page[head] = 0x0d;
        page[head + 3..head + 5].copy_from_slice(&(rows.len() as u16).to_be_bytes());
        let mut end = self.size;
        for (n, (key, cells)) in rows.iter().enumerate() {
            let (mut kinds, mut values) = (Vec::new(), Vec::new());
            for cell in cells {
                match cell {
                    Cell::Nothing => put_varint(&mut kinds, 0),
                    Cell::Number(0) => put_varint(&mut kinds, 8),
                    Cell::Number(1) => put_varint(&mut kinds, 9),
                    Cell::Number(n) => {
                        // In the fewest bytes of those there are.
                        let (kind, long) = [(1, 1), (2, 2), (3, 3), (4, 4), (5, 6), (6, 8)]
                            .into_iter()
                            .find(|(_, long)| {
                                *long == 8
                                    || (-1 << (8 * long - 1)..1i64 << (8 * long - 1)).contains(n)
                            })
                            .expect("one");
                        put_varint(&mut kinds, kind);
                        values.extend_from_slice(&n.to_be_bytes()[8 - long..]);
                    }
                    Cell::Text(text) => {
                        put_varint(&mut kinds, text.len() as u64 * 2 + 13);
                        values.extend_from_slice(text.as_bytes());
                    }
                }
            }
            // The head of a row counts its own first byte.
            assert!(kinds.len() < 127, "a row this writes");
            let mut row = Vec::new();
            put_varint(&mut row, (1 + kinds.len() + values.len()) as u64);
            put_varint(&mut row, *key as u64);
            row.push(1 + kinds.len() as u8);
            row.extend(kinds);
            row.extend(values);
            end -= row.len();
            assert!(end > head + 8 + 2 * rows.len(), "a page has room");
            page[end..end + row.len()].copy_from_slice(&row);
            page[head + 8 + 2 * n..head + 10 + 2 * n].copy_from_slice(&(end as u16).to_be_bytes());
        }
        page
    }

    fn push(&mut self, page: Vec<u8>) -> u32 {
        self.pages.push(page);
        self.pages.len() as u32
    }

    /// A table with so many rows to a page, and the page its tree begins at.
    pub fn table(&mut self, rows: &[(i64, Vec<Cell>)], to_a_page: usize) -> u32 {
        let mut level: Vec<(i64, u32)> = rows
            .chunks(to_a_page)
            .map(|some| (some[some.len() - 1].0, self.push(self.leaf(some, 0))))
            .collect();
        while level.len() > 1 {
            level = level
                .chunks(to_a_page)
                .map(|some| {
                    let mut page = vec![0; self.size];
                    let last = some[some.len() - 1];
                    page[0] = 0x05;
                    page[3..5].copy_from_slice(&(some.len() as u16 - 1).to_be_bytes());
                    page[8..12].copy_from_slice(&last.1.to_be_bytes());
                    let mut end = self.size;
                    for (n, (key, child)) in some[..some.len() - 1].iter().enumerate() {
                        let mut cell = child.to_be_bytes().to_vec();
                        put_varint(&mut cell, *key as u64);
                        end -= cell.len();
                        page[end..end + cell.len()].copy_from_slice(&cell);
                        page[12 + 2 * n..14 + 2 * n].copy_from_slice(&(end as u16).to_be_bytes());
                    }
                    (last.0, self.push(page))
                })
                .collect();
        }
        level[0].1
    }

    /// The first page, which lists the tables: each one's name, the page its
    /// tree begins at, and its definition.
    pub fn tables(&mut self, tables: &[(&str, u32, &str)]) {
        let rows: Vec<(i64, Vec<Cell>)> = tables
            .iter()
            .enumerate()
            .map(|(n, (name, root, sql))| {
                let cells = [
                    Cell::text("table"),
                    Cell::text(name),
                    Cell::text(name),
                    Cell::Number(i64::from(*root)),
                    Cell::text(sql),
                ];
                (n as i64 + 1, cells.to_vec())
            })
            .collect();
        let mut page = self.leaf(&rows, 100);
        page[..16].copy_from_slice(b"SQLite format 3\0");
        page[16..18].copy_from_slice(&(self.size as u16).to_be_bytes());
        page[18..20].copy_from_slice(&[2, 2]);
        page[56..60].copy_from_slice(&[0, 0, 0, 1]);
        self.pages[0] = page;
    }

    pub fn file(&self) -> Vec<u8> {
        self.pages.concat()
    }
}

/// A database's log with these pages in it, each with its number and whether
/// a writing ends with it.
pub fn log(size: usize, frames: &[(u32, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    for word in [0x377f_0682, 3_007_000, size as u32, 7, 0x5a17, 0x5a18] {
        out.extend_from_slice(&u32::to_be_bytes(word));
    }
    let mut sum = checksum((0, 0), &out, false);
    out.extend_from_slice(&sum.0.to_be_bytes());
    out.extend_from_slice(&sum.1.to_be_bytes());
    for (number, page, ends) in frames {
        let mut head = number.to_be_bytes().to_vec();
        head.extend_from_slice(&u32::from(*ends).to_be_bytes());
        sum = checksum(checksum(sum, &head, false), page, false);
        head.extend_from_slice(&out[16..24]);
        head.extend_from_slice(&sum.0.to_be_bytes());
        head.extend_from_slice(&sum.1.to_be_bytes());
        out.extend(head);
        out.extend_from_slice(page);
    }
    out
}

/// A file as Firefox packs one, in a block of literals alone, which is LZ4 as
/// much as any.
pub fn pack(text: &[u8]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    if text.len() < 15 {
        out.push((text.len() as u8) << 4);
    } else {
        out.push(0xf0);
        let mut left = text.len() - 15;
        while left >= 255 {
            out.push(255);
            left -= 255;
        }
        out.push(left as u8);
    }
    out.extend_from_slice(text);
    out
}

/// What a bus says to one call: the name and object it is made to, the
/// member, its first word that matters, and the answer.
pub struct Told(pub &'static str, pub &'static str, pub &'static str, pub &'static str, pub Say);

#[derive(Clone)]
pub enum Say {
    Text(&'static str),
    Number(u32),
    /// A property's value, which comes in a variant.
    Property(&'static str),
    Objects(Vec<(&'static str, &'static str)>),
    Relations(Vec<(u32, Vec<(&'static str, &'static str)>)>),
    Pairs(Vec<(&'static str, &'static str)>),
    /// This bus's own address.
    Here,
    /// Another program's answer first, under the number of this call.
    After(Box<Say>, Box<Say>),
    /// Nothing, for longer than anybody waits.
    Silence,
}

fn put_number(out: &mut Vec<u8>, n: u32) {
    pad(out, 4);
    out.extend_from_slice(&n.to_le_bytes());
}

/// An array put after what is there, each member aligned to eight.
fn put_list<T>(out: &mut Vec<u8>, items: &[T], mut each: impl FnMut(&mut Vec<u8>, &T)) {
    put_number(out, 0);
    let size_at = out.len() - 4;
    pad(out, 8);
    let start = out.len();
    for item in items {
        pad(out, 8);
        each(out, item);
    }
    let size = (out.len() - start) as u32;
    out[size_at..size_at + 4].copy_from_slice(&size.to_le_bytes());
}

fn put_objects(out: &mut Vec<u8>, objects: &[(&str, &str)]) {
    put_list(out, objects, |out, (name, path)| {
        put_text(out, name);
        put_text(out, path);
    });
}

impl Say {
    fn written(&self, own: &str) -> (&'static str, Vec<u8>) {
        let mut out = Vec::new();
        let signature = match self {
            Self::Text(text) => {
                put_text(&mut out, text);
                "s"
            }
            Self::Here => {
                put_text(&mut out, own);
                "s"
            }
            Self::Number(n) => {
                put_number(&mut out, *n);
                "u"
            }
            Self::Property(text) => {
                out.extend_from_slice(&[1, b's', 0]);
                put_text(&mut out, text);
                "v"
            }
            Self::Objects(objects) => {
                put_objects(&mut out, objects);
                "a(so)"
            }
            Self::Relations(relations) => {
                put_list(&mut out, relations, |out, (kind, objects)| {
                    put_number(out, *kind);
                    put_objects(out, objects);
                });
                "a(ua(so))"
            }
            Self::Pairs(pairs) => {
                put_objects(&mut out, pairs);
                "a{ss}"
            }
            Self::After(_, own_answer) => return own_answer.written(own),
            Self::Silence => {
                std::thread::sleep(Duration::from_secs(5));
                ""
            }
        };
        (signature, out)
    }
}

/// One connection, to its end: the sign-in, then each call answered.
fn serve(mut stream: UnixStream, table: &[Told], own: &str) -> Option<()> {
    let mut signing = Vec::new();
    let mut byte = [0];
    while !signing.ends_with(b"BEGIN\r\n") {
        stream.read_exact(&mut byte).ok()?;
        signing.push(byte[0]);
        if signing.ends_with(b"\r\n") && !signing.ends_with(b"BEGIN\r\n") {
            stream.write_all(b"OK 0123456789abcdef0123456789abcdef\r\n").ok()?;
        }
    }
    loop {
        let mut head = [0; 16];
        stream.read_exact(&mut head).ok()?;
        let number =
            |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let (body, serial, fields) = (number(4) as usize, number(8), number(12) as usize);
        let mut rest = vec![0; fields.next_multiple_of(8) + body];
        stream.read_exact(&mut rest).ok()?;
        let body = rest.split_off(fields.next_multiple_of(8));
        let all: Vec<u8> = head.iter().copied().chain(rest).collect();
        let list = Reading { bytes: &all, at: 12, big: false }.value("a(yv)", 0)?.0;
        let field = |code: u64| {
            list.items()
                .iter()
                .find(|f| f.items()[0] == Value::Number(code))
                .and_then(|f| f.items()[1].text())
                .unwrap_or("")
        };
        let words = Reading { bytes: &body, at: 0, big: false }.all(field(8))?;
        let last = words.last().and_then(Value::text).unwrap_or("");
        // A call that would start a program is one this crate never makes.
        assert_eq!(head[2], 2, "a call that may start a service");

        let said = if field(3) == "Hello" {
            Some(Say::Text(":1.1"))
        } else {
            table
                .iter()
                .find(|t| {
                    (t.0, t.1, t.2) == (field(6), field(1), field(3))
                        && (t.3.is_empty() || t.3 == last)
                })
                .map(|t| t.4.clone())
        };
        // The bus writes in who sent each: the name asked, where that is a
        // connection's or its own, and otherwise its owner's.
        let bus = "org.freedesktop.DBus";
        let asked = if field(6).starts_with(':') || field(6) == bus { field(6) } else { ":1.0" };
        // Something nobody asked for on the way, as a bus sends.
        reply(&mut stream, 4, 0, bus, "", &[]).ok()?;
        match said {
            Some(say) => {
                if let Say::After(first, _) = &say {
                    let (signature, body) = first.written(own);
                    reply(&mut stream, 2, serial, ":1.66", signature, &body).ok()?;
                }
                let (signature, body) = say.written(own);
                reply(&mut stream, 2, serial, asked, signature, &body).ok()?;
            }
            // Refused in words, as a bus does.
            None => {
                let (signature, body) = Say::Text("No such method.").written(own);
                reply(&mut stream, 3, serial, bus, signature, &body).ok()?;
            }
        }
    }
}

fn reply(
    stream: &mut UnixStream,
    kind: u8,
    to: u32,
    sender: &str,
    signature: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let mut fields = Vec::new();
    fields.extend_from_slice(&[5, 1, b'u', 0]);
    put_number(&mut fields, to);
    pad(&mut fields, 8);
    fields.extend_from_slice(&[7, 1, b's', 0]);
    put_text(&mut fields, sender);
    if !signature.is_empty() {
        pad(&mut fields, 8);
        fields.extend_from_slice(&[8, 1, b'g', 0, signature.len() as u8]);
        fields.extend_from_slice(signature.as_bytes());
        fields.push(0);
    }
    let mut out = vec![b'l', kind, 1, 1];
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
    out.extend_from_slice(&fields);
    pad(&mut out, 8);
    out.extend_from_slice(body);
    stream.write_all(&out)
}

/// Whether nothing is left of a path, for a case that a directory goes.
#[test]
fn what_is_made_goes() {
    let dir = {
        let made = Made::new();
        assert!(Path::new(&made.dir).is_dir());
        made.dir.clone()
    };
    assert!(!dir.exists());
}
