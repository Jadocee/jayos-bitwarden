//! The pages a Firefox went to a moment ago, from its history:
//! `places.sqlite` in the profile, which each page is written to as it opens,
//! where the record of its tabs (record.rs) can be a minute behind.
//!
//! READ OUT OF ITS FILES AND NOT THROUGH SQLITE. Firefox holds the database
//! for itself alone, so SQLite will not open it beside a Firefox that runs,
//! and a copy of it would be a copy of everything a person has read, made at
//! each open of a list. So the pages of the file that are wanted are read as
//! they stand, a few of them: the end of the table of visits, and the row of
//! each page visited since the record. SQLite's file format is written down
//! (sqlite.org/fileformat2.html) and promised to stay, and the columns are
//! found by their names in the tables' own definitions.
//!
//! WHAT IS NOT UNDERSTOOD IS NOT GUESSED AT. Firefox writes to the file while
//! it is read. Anything that does not hold together, a page half written, a
//! row that is not there, is None, and then nothing is said of the tab.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::uri::Page;

/// The most of the log beside the database that is read: Firefox keeps it to
/// a couple of megabytes.
const MOST_LOG: u64 = 32 * 1024 * 1024;
/// What a database begins with.
const MAGIC: &[u8; 16] = b"SQLite format 3\0";
/// How many of the last visits are looked at, and how many pages of theirs.
/// Somebody who opened more than that in the time asked about is not told
/// which one is in front.
const LAST: usize = 2048;
const MOST_PLACES: usize = 512;
/// How deep a table may be: four levels of these pages hold more than a disk.
const DEEPEST: usize = 8;

/// The kinds of visit that are no page of a tab's own: one embedded in
/// another, a download, and a link followed inside a frame.
const NOT_A_TABS: [i64; 3] = [4, 7, 8];

/// What the history says of the time since `since`.
pub struct Lately {
    /// The pages titled as asked, each once, None for one that is on no site.
    pub pages: Vec<Option<Page>>,
    /// When the last visit of all was.
    pub last: SystemTime,
}

/// The pages whose title is `title` that were gone to since `since`, or None
/// where that cannot be read, or is more than is looked at.
pub fn since(profile: &Path, title: &str, since: SystemTime) -> Option<Lately> {
    let mut book = Book::open(profile)?;
    let tables = book.tables()?;
    let visits = tables.get("moz_historyvisits")?;
    let places = tables.get("moz_places")?;
    let (place_id, date, kind) =
        (visits.column("place_id")?, visits.column("visit_date")?, visits.column("visit_type")?);
    let (url, called) = (places.column("url")?, places.column("title")?);

    let rows = book.last_rows(visits.root, LAST)?;
    let when = |row: &[Field]| row.get(date)?.number().and_then(|n| u64::try_from(n).ok());
    let last = rows.iter().filter_map(|row| when(row)).max()?;
    let from = u64::try_from(since.duration_since(UNIX_EPOCH).ok()?.as_micros()).ok()?;
    let mut wanted = HashSet::new();
    let mut earlier = false;
    for row in &rows {
        if when(row)? < from {
            earlier = true;
            continue;
        }
        if !NOT_A_TABS.contains(&row.get(kind)?.number()?) {
            wanted.insert(row.get(place_id)?.number()?);
        }
    }
    // Every row that was read is later than asked about, and there are more.
    if wanted.len() > MOST_PLACES || !earlier && rows.len() == LAST {
        return None;
    }

    let mut pages = Vec::new();
    for id in wanted {
        let row = book.row(places.root, id)?;
        if row.get(called)?.text().map(str::trim) != Some(title) {
            continue;
        }
        let page = Page::at(row.get(url)?.text()?);
        if !pages.contains(&page) {
            pages.push(page);
        }
    }
    Some(Lately { pages, last: UNIX_EPOCH + Duration::from_micros(last) })
}

/// A table: the page its tree begins at, and its columns' names in order.
struct Table {
    root: u32,
    columns: Vec<String>,
}

impl Table {
    fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c == name)
    }
}

/// The names of a table's columns out of its definition, which is the text it
/// was made with: each part between commas begins with one.
fn columns(definition: &str) -> Vec<String> {
    let Some((_, inside)) = definition.split_once('(') else { return Vec::new() };
    let mut deep = 0;
    let mut names = Vec::new();
    for part in inside.split(|c: char| {
        match c {
            '(' => deep += 1,
            ')' => deep -= 1,
            _ => {}
        }
        c == ',' && deep == 0
    }) {
        let name = part.split_whitespace().next().unwrap_or_default();
        names.push(name.trim_matches(['"', '`', '[', ']']).to_string());
    }
    names
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Field {
    Nothing,
    Number(i64),
    Text(String),
    /// A real or bytes, which none of the columns read here is.
    Other,
}

impl Field {
    fn number(&self) -> Option<i64> {
        if let Self::Number(n) = self { Some(*n) } else { None }
    }

    fn text(&self) -> Option<&str> {
        if let Self::Text(t) = self { Some(t) } else { None }
    }
}

/// The database as its two files have it: a page is in the log beside it where
/// it was written since the log was last folded in.
struct Book {
    file: File,
    log: Vec<u8>,
    /// Where in the log each page it has stands, its latest.
    logged: HashMap<u32, usize>,
    size: usize,
    /// What a page has room for: some keep a few bytes at its end for others.
    usable: usize,
    read: HashMap<u32, Rc<Vec<u8>>>,
}

impl Book {
    fn open(profile: &Path) -> Option<Self> {
        // The log first: a page folded in after it was read is the same page.
        let mut log = Vec::new();
        if let Ok(file) = File::open(profile.join("places.sqlite-wal")) {
            if file.metadata().ok()?.len() > MOST_LOG {
                return None;
            }
            file.take(MOST_LOG).read_to_end(&mut log).ok()?;
        }
        let file = File::open(profile.join("places.sqlite")).ok()?;
        let mut head = [0; 18];
        file.read_exact_at(&mut head, 0).ok()?;
        if !head.starts_with(MAGIC) {
            return None;
        }
        let size = match u16::from_be_bytes([head[16], head[17]]) {
            1 => 65536,
            n if n >= 512 && n.is_power_of_two() => usize::from(n),
            _ => return None,
        };
        let logged = logged(&log, size);
        let mut book = Self { file, log, logged, size, usable: size, read: HashMap::new() };
        // The first page as it stands, which may be in the log: its text has
        // to be UTF-8, and each page may keep a few bytes at its end.
        let first = book.page(1)?;
        if first[56..60] != [0, 0, 0, 1] {
            return None;
        }
        book.usable = size - usize::from(first[20]);
        Some(book)
    }

    fn page(&mut self, number: u32) -> Option<Rc<Vec<u8>>> {
        if let Some(page) = self.read.get(&number) {
            return Some(Rc::clone(page));
        }
        let page = if let Some(at) = self.logged.get(&number) {
            self.log.get(*at..at + self.size)?.to_vec()
        } else {
            let mut page = vec![0; self.size];
            let at = u64::from(number.checked_sub(1)?) * self.size as u64;
            self.file.read_exact_at(&mut page, at).ok()?;
            page
        };
        let page = Rc::new(page);
        self.read.insert(number, Rc::clone(&page));
        Some(page)
    }

    /// The tables, which the first page's own tree lists.
    fn tables(&mut self) -> Option<HashMap<String, Table>> {
        let mut found = HashMap::new();
        // type, name, tbl_name, rootpage, sql.
        for row in self.last_rows(1, LAST)? {
            if let [Field::Text(kind), Field::Text(name), _, Field::Number(root), Field::Text(sql)] =
                &row[..]
                && kind == "table"
            {
                let root = u32::try_from(*root).ok()?;
                found.insert(name.clone(), Table { root, columns: columns(sql) });
            }
        }
        Some(found)
    }

    /// The last rows of the table at `root`, up to `most` of them.
    fn last_rows(&mut self, root: u32, most: usize) -> Option<Vec<Vec<Field>>> {
        let mut rows = Vec::new();
        // The pages still to look at, the one with the last rows on top.
        let mut stack = vec![(root, 0)];
        while let Some((number, deep)) = stack.pop() {
            if deep > DEEPEST {
                return None;
            }
            let page = self.page(number)?;
            match Node::of(&page, number)? {
                Node::Leaf(cells) => {
                    for at in cells.into_iter().rev() {
                        if rows.len() == most {
                            return Some(rows);
                        }
                        rows.push(record(&page, at, self.usable)?.1);
                    }
                }
                Node::Branch(children) => {
                    stack.extend(children.into_iter().map(|(_, child)| (child, deep + 1)));
                }
            }
        }
        Some(rows)
    }

    /// The row `id` of the table at `root`.
    fn row(&mut self, root: u32, id: i64) -> Option<Vec<Field>> {
        let mut number = root;
        for _ in 0..=DEEPEST {
            let page = self.page(number)?;
            match Node::of(&page, number)? {
                Node::Leaf(cells) => {
                    for at in cells {
                        let (_, mut from) = varint(&page, at)?;
                        if varint(&page, from).map(|(key, next)| {
                            from = next;
                            key
                        })? == id
                        {
                            return Some(record(&page, at, self.usable)?.1);
                        }
                    }
                    return None;
                }
                // Each child holds the rows up to its key, and the last the rest.
                Node::Branch(children) => {
                    number = children.iter().find(|(key, _)| key.is_none_or(|key| id <= key))?.1;
                }
            }
        }
        None
    }
}

/// Where the log has each page, by its latest frame of the last writing that
/// was finished. What is after that, or is left from before the log was last
/// folded in, has another salt or a sum that does not follow.
fn logged(log: &[u8], size: usize) -> HashMap<u32, usize> {
    let four =
        |at: usize| log.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let mut found = HashMap::new();
    let (Some(magic), Some(page_size)) = (four(0), four(8)) else { return found };
    if magic & !1 != 0x377f_0682 || page_size as usize != size || log.len() < 32 {
        return found;
    }
    let big = magic & 1 == 1;
    let mut sum = checksum((0, 0), &log[..24], big);
    if Some(sum.0) != four(24) || Some(sum.1) != four(28) {
        return found;
    }
    // The frames of a writing that is not finished yet are held until it is.
    let mut writing = Vec::new();
    let mut at = 32;
    while at + 24 + size <= log.len() {
        if log[at + 8..at + 16] != log[16..24] {
            break;
        }
        sum = checksum(sum, &log[at..at + 8], big);
        sum = checksum(sum, &log[at + 24..at + 24 + size], big);
        if Some(sum.0) != four(at + 16) || Some(sum.1) != four(at + 20) {
            break;
        }
        writing.push((four(at).unwrap_or(0), at + 24));
        if four(at + 4) != Some(0) {
            found.extend(writing.drain(..));
        }
        at += 24 + size;
    }
    found
}

pub(crate) fn checksum(sum: (u32, u32), bytes: &[u8], big: bool) -> (u32, u32) {
    let word =
        |four: [u8; 4]| if big { u32::from_be_bytes(four) } else { u32::from_le_bytes(four) };
    bytes.as_chunks::<8>().0.iter().fold(sum, |(a, b), &[p, q, r, s, t, u, v, w]| {
        let a = a.wrapping_add(word([p, q, r, s])).wrapping_add(b);
        (a, b.wrapping_add(word([t, u, v, w])).wrapping_add(a))
    })
}

/// A page of a table's tree.
enum Node {
    /// Where each row is, in order.
    Leaf(Vec<usize>),
    /// Each child with the last key in it, the last child with none.
    Branch(Vec<(Option<i64>, u32)>),
}

impl Node {
    fn of(page: &[u8], number: u32) -> Option<Self> {
        // The first page has the file's own head before it.
        let head = if number == 1 { 100 } else { 0 };
        let two =
            |at: usize| page.get(at..at + 2).map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])));
        let four =
            |at: usize| page.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
        let count = two(head + 3)?;
        match *page.get(head)? {
            0x0d => {
                (0..count).map(|n| two(head + 8 + 2 * n)).collect::<Option<_>>().map(Self::Leaf)
            }
            0x05 => {
                let mut children = Vec::with_capacity(count + 1);
                for n in 0..count {
                    let at = two(head + 12 + 2 * n)?;
                    children.push((Some(varint(page, at + 4)?.0), four(at)?));
                }
                children.push((None, four(head + 8)?));
                Some(Self::Branch(children))
            }
            _ => None,
        }
    }
}

/// SQLite's number of one to nine bytes at `at`, and where it ends.
fn varint(page: &[u8], at: usize) -> Option<(i64, usize)> {
    let mut n: u64 = 0;
    for i in 0..8 {
        let byte = *page.get(at + i)?;
        n = n << 7 | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Some((n as i64, at + i + 1));
        }
    }
    Some(((n << 8 | u64::from(*page.get(at + 8)?)) as i64, at + 9))
}

/// The row at `at` of a leaf: its key and its fields. One too long for the
/// page goes on in others, and is not read.
fn record(page: &[u8], at: usize, usable: usize) -> Option<(i64, Vec<Field>)> {
    let (long, at) = varint(page, at)?;
    let (key, at) = varint(page, at)?;
    let long = usize::try_from(long).ok().filter(|long| *long <= usable - 35)?;
    let row = page.get(at..at + long)?;

    let (head, mut kind_at) = varint(row, 0)?;
    let head = usize::try_from(head).ok()?;
    let mut value_at = head;
    let mut fields = Vec::new();
    while kind_at < head {
        let (kind, next) = varint(row, kind_at)?;
        kind_at = next;
        let long = match kind {
            0 | 8 | 9 => 0,
            1..=4 => kind as usize,
            5 => 6,
            6 | 7 => 8,
            n if n >= 12 => usize::try_from((n - 12) / 2).ok()?,
            _ => return None,
        };
        let value = row.get(value_at..value_at.checked_add(long)?)?;
        value_at += long;
        fields.push(match kind {
            0 => Field::Nothing,
            8 => Field::Number(0),
            9 => Field::Number(1),
            1..=6 => {
                let first = if value[0] & 0x80 == 0 { 0 } else { -1 };
                Field::Number(value.iter().fold(first, |n: i64, b| n << 8 | i64::from(*b)))
            }
            n if n >= 13 && n % 2 == 1 => Field::Text(std::str::from_utf8(value).ok()?.to_string()),
            _ => Field::Other,
        });
    }
    Some((key, fields))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Cell, Firefox, Made, Sheets, log};

    fn profile(told: &Firefox) -> Made {
        let made = Made::new();
        made.firefox(told);
        made
    }

    fn lately(made: &Made, title: &str, seconds: u64) -> Option<Vec<String>> {
        let from = SystemTime::now() - Duration::from_secs(seconds);
        let named = |page: &Option<Page>| page.as_ref().map_or("?".to_string(), Page::site);
        let mut sites: Vec<String> =
            since(&made.profile(), title, from)?.pages.iter().map(named).collect();
        sites.sort();
        Some(sites)
    }

    #[test]
    fn the_pages_with_the_title_since() {
        let made = profile(&Firefox {
            visits: vec![
                (5, ("https://a.example/1", "T"), 1),
                (9, ("https://b.example/", " T "), 6),
                (20, ("https://c.example/", "Other"), 1),
                (30, ("https://a.example/1", "T"), 2),
                (90, ("https://old.example/", "T"), 1),
                (3, ("https://frame.example/", "T"), 8),
            ],
            ..Firefox::default()
        });
        assert_eq!(lately(&made, "T", 60), Some(vec!["a.example".into(), "b.example".into()]));
        assert_eq!(
            lately(&made, "T", 300),
            Some(vec!["a.example".into(), "b.example".into(), "old.example".into()])
        );
        assert_eq!(lately(&made, "Other", 60), Some(vec!["c.example".into()]));
        assert_eq!(lately(&made, "Nothing", 60), Some(vec![]));
        let last = since(&made.profile(), "T", SystemTime::now()).expect("read").last;
        let ago = last.elapsed().expect("past").as_secs();
        assert!((3..60).contains(&ago), "{ago}");
    }

    #[test]
    fn a_page_on_no_site_is_one_of_them() {
        let made = profile(&Firefox {
            visits: vec![
                (5, ("https://a.example/", "T"), 1),
                (6, ("file:///home/a/x.html", "T"), 1),
            ],
            ..Firefox::default()
        });
        assert_eq!(lately(&made, "T", 60), Some(vec!["?".into(), "a.example".into()]));
        assert_eq!(lately(&made, "Other", 60), Some(vec![]));
    }

    /// A tree three pages deep, its rows found from its end and by their keys.
    #[test]
    fn a_table_over_many_pages() {
        let made = Made::new();
        let rows: Vec<(i64, Vec<Cell>)> = (1..=700)
            .map(|n| {
                (
                    n * 3,
                    vec![
                        Cell::Nothing,
                        Cell::Number(n * 1_000_000_007 - 40),
                        Cell::Text(format!("row {n}")),
                    ],
                )
            })
            .collect();
        let mut sheets = Sheets::new(1024);
        let root = sheets.table(&rows, 9);
        sheets.tables(&[("t", root, "CREATE TABLE t (id INTEGER PRIMARY KEY, \"n\" INTEGER DEFAULT (1, 2), [s] TEXT, UNIQUE (n, s))")]);
        std::fs::create_dir_all(made.profile()).expect("made");
        std::fs::write(made.profile().join("places.sqlite"), sheets.file()).expect("written");

        let mut book = Book::open(&made.profile()).expect("open");
        let tables = book.tables().expect("listed");
        let table = &tables["t"];
        assert_eq!(
            (table.column("id"), table.column("n"), table.column("s"), table.column("m")),
            (Some(0), Some(1), Some(2), None)
        );
        for n in [1, 9, 10, 350, 351, 699, 700] {
            let row = book.row(table.root, n * 3).expect("found");
            assert_eq!(
                row[1..],
                [Field::Number(n * 1_000_000_007 - 40), Field::Text(format!("row {n}"))]
            );
        }
        for id in [0, 1, 2, 4, 2101, 2102, -3, i64::MAX] {
            assert_eq!(book.row(table.root, id), None, "{id}");
        }
        let last = book.last_rows(table.root, 20).expect("read");
        let names: Vec<&str> = last.iter().filter_map(|r| r[2].text()).collect();
        assert_eq!((names.len(), names[0], names[19]), (20, "row 700", "row 681"));
        assert_eq!(book.last_rows(table.root, 5000).expect("read").len(), 700);
    }

    #[test]
    fn a_page_in_the_log_is_the_one_that_counts() {
        let made = Made::new();
        std::fs::create_dir_all(made.profile()).expect("made");
        let sheet = |text: &str| {
            let mut sheets = Sheets::new(1024);
            let root = sheets.table(&[(1, vec![Cell::Nothing, Cell::text(text)])], 4);
            sheets.tables(&[("t", root, "CREATE TABLE t (id INTEGER PRIMARY KEY, s TEXT)")]);
            sheets
        };
        std::fs::write(made.profile().join("places.sqlite"), sheet("before").file())
            .expect("written");
        let first = sheet("first").pages[1].clone();
        let second = sheet("second").pages[1].clone();
        let read = |log: Option<Vec<u8>>| {
            let path = made.profile().join("places.sqlite-wal");
            let _ = std::fs::remove_file(&path);
            if let Some(log) = log {
                std::fs::write(path, log).expect("written");
            }
            Book::open(&made.profile())?.row(2, 1)?[1].text().map(str::to_string)
        };
        assert_eq!(read(None).as_deref(), Some("before"));
        assert_eq!(read(Some(Vec::new())).as_deref(), Some("before"));
        assert_eq!(read(Some(log(1024, &[(2, &first, true)]))).as_deref(), Some("first"));
        assert_eq!(
            read(Some(log(1024, &[(2, &first, true), (2, &second, true)]))).as_deref(),
            Some("second")
        );
        // A writing that is not finished, one half on the disk, one whose sum
        // is not its own, and one left from before the log was folded in.
        assert_eq!(
            read(Some(log(1024, &[(2, &first, true), (2, &second, false)]))).as_deref(),
            Some("first")
        );
        let whole = log(1024, &[(2, &first, true), (2, &second, true)]);
        assert_eq!(read(Some(whole[..whole.len() - 9].to_vec())).as_deref(), Some("first"));
        for (at, want) in [
            (32 + 1048 + 30, "first"),
            (40, "before"),
            (32 + 1048 + 8, "first"),
            (17, "before"),
            (2, "before"),
            (9, "before"),
        ] {
            let mut odd = whole.clone();
            odd[at] ^= 1;
            assert_eq!(read(Some(odd)).as_deref(), Some(want), "{at}");
        }
    }

    /// Too many visits to know which is in front, and too many pages of them.
    #[test]
    fn more_than_is_looked_at_is_none() {
        const PAGES: [&str; 3] =
            ["https://a.example/1", "https://a.example/2", "https://a.example/3"];
        let visits = |n: u64, seconds: u64| Firefox {
            visits: (0..n).map(|i| (seconds, (PAGES[i as usize % 3], "T"), 1)).collect(),
            ..Firefox::default()
        };
        // Every row of the database this makes is a page of its own.
        assert!(lately(&profile(&visits(MOST_PLACES as u64, 5)), "T", 60).is_some());
        assert_eq!(lately(&profile(&visits(MOST_PLACES as u64 + 1, 5)), "T", 60), None);
        // Frames alone, which are no pages, and still more than are read.
        let mut frames = visits(LAST as u64, 5);
        frames.visits.iter_mut().for_each(|v| v.2 = 4);
        assert_eq!(lately(&profile(&frames), "T", 60), None);
        frames.visits.pop();
        assert!(lately(&profile(&frames), "T", 60).is_some());
    }

    #[test]
    fn a_database_that_is_not_utf_8s_is_none() {
        let made = profile(&Firefox {
            visits: vec![(5, ("https://a.example/", "T"), 1)],
            ..Firefox::default()
        });
        let file = made.profile().join("places.sqlite");
        let mut odd = std::fs::read(&file).expect("read");
        odd[59] = 2;
        std::fs::write(&file, odd).expect("written");
        assert_eq!(lately(&made, "T", 60), None);
    }

    /// The most a row of a leaf may be before it goes on in another page, 35
    /// bytes less than a page has room for: one more is not all here.
    #[test]
    fn a_row_that_goes_on_elsewhere_is_not_read() {
        let row = |long: usize| {
            let mut page = Vec::new();
            // Its length and its key, then its head: its own length, and one
            // text of the rest.
            let text = long - 3;
            page.extend_from_slice(&[0x80 | (long >> 7) as u8, (long & 0x7f) as u8, 1]);
            let kind = text * 2 + 13;
            page.extend_from_slice(&[3, 0x80 | (kind >> 7) as u8, (kind & 0x7f) as u8]);
            page.resize(512, b'x');
            record(&page, 0, 512).map(|(_, fields)| fields[0].text().map(str::len))
        };
        assert_eq!(row(477), Some(Some(474)));
        assert_eq!(row(478), None);
    }

    #[test]
    fn what_is_no_database_is_none() {
        let made = profile(&Firefox {
            visits: vec![(5, ("https://a.example/", "T"), 1)],
            ..Firefox::default()
        });
        let file = made.profile().join("places.sqlite");
        let whole = std::fs::read(&file).expect("read");
        assert!(lately(&made, "T", 60).is_some());
        // Each byte of the pages' heads and of the rows' own turned over, one
        // at a time: whatever comes of it, it comes back.
        for at in (0..whole.len()).filter(|at| whole[*at] != 0) {
            let mut odd = whole.clone();
            odd[at] ^= 0xff;
            std::fs::write(&file, odd).expect("written");
            let _ = lately(&made, "T", 60);
        }
        for odd in [&b""[..], b"SQLite format 3\0", &whole[..4096], &whole[..whole.len() - 4096]] {
            std::fs::write(&file, odd).expect("written");
            assert_eq!(lately(&made, "T", 60), None, "{}", odd.len());
        }
        std::fs::remove_file(&file).expect("gone");
        assert_eq!(lately(&made, "T", 60), None);
    }

    /// A table whose pages lead back to themselves ends.
    #[test]
    fn a_tree_that_goes_round_ends() {
        let made = Made::new();
        std::fs::create_dir_all(made.profile()).expect("made");
        let mut sheets = Sheets::new(1024);
        let rows: Vec<(i64, Vec<Cell>)> = (1..=8).map(|n| (n, vec![Cell::Nothing])).collect();
        let root = sheets.table(&rows, 4);
        sheets.tables(&[("t", root, "CREATE TABLE t (id INTEGER PRIMARY KEY)")]);
        sheets.pages[root as usize - 1][8..12].copy_from_slice(&root.to_be_bytes());
        std::fs::write(made.profile().join("places.sqlite"), sheets.file()).expect("written");
        let mut book = Book::open(&made.profile()).expect("open");
        assert!(book.last_rows(root, 2000).is_none());
        assert_eq!(book.row(root, 9), None);
    }

    #[test]
    fn the_names_of_a_tables_columns() {
        assert_eq!(
            columns(
                "CREATE TABLE t (  id INTEGER PRIMARY KEY, url LONGVARCHAR, o INTEGER REFERENCES x(a, b), n INT DEFAULT 0 NOT NULL)"
            ),
            ["id", "url", "o", "n"]
        );
        assert_eq!(columns("CREATE TABLE t"), Vec::<String>::new());
    }

    #[test]
    fn numbers_of_every_length() {
        for (bytes, want) in [
            (&[0x00][..], Some((0, 1))),
            (&[0x7f][..], Some((127, 1))),
            (&[0x81, 0x00][..], Some((128, 2))),
            (&[0x81, 0x80, 0x01][..], Some((16385, 3))),
            (&[0xff; 9][..], Some((-1, 9))),
            (&[0x80; 8][..], None),
            (&[0x81][..], None),
            (&[][..], None),
        ] {
            assert_eq!(varint(bytes, 0), want, "{bytes:?}");
        }
    }
}
