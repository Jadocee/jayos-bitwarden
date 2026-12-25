//! As much of D-Bus as asking a question takes: a connection, a call whose
//! arguments are words, and its answer.
//!
//! EVERYTHING HAS AN END. A browser that has hung does not answer, and a list
//! waits for this: so every read and write is held to one deadline for the
//! whole program, and what comes back is held to a size and a depth. What a
//! program on the bus sends is anybody's bytes, so nothing here trusts a
//! length or an offset in it.

use std::io::{Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::time::{Duration, Instant};

/// The most an answer may be: the longest asked for is a page's address.
const MOST: usize = 1024 * 1024;
/// How deep an answer's values may be one within another.
const DEEPEST: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Number(u64),
    Bool(bool),
    List(Vec<Value>),
    /// A struct's fields, and a dictionary's entry, its key first.
    Parts(Vec<Value>),
}

impl Value {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s),
            _ => None,
        }
    }

    pub fn number(&self) -> Option<u64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn items(&self) -> &[Value] {
        match self {
            Self::List(items) | Self::Parts(items) => items,
            _ => &[],
        }
    }
}

#[derive(Debug)]
pub enum Failure {
    /// No bus there, or it went, or it took too long.
    Gone,
    /// It answered that it would not.
    Refused,
    /// What came is not D-Bus.
    Odd,
}

impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Self {
        Self::Gone
    }
}

pub struct Bus {
    stream: UnixStream,
    serial: u32,
    by: Instant,
}

/// The sockets an address of a bus names, those this can open: `path` and
/// `abstract`, among others separated by `;`, with `%`-escapes.
fn sockets(address: &str) -> Vec<SocketAddr> {
    let mut found = Vec::new();
    for one in address.split(';') {
        let Some(keys) = one.strip_prefix("unix:") else { continue };
        for pair in keys.split(',') {
            let Some((key, value)) = pair.split_once('=') else { continue };
            let Some(value) = unescape(value) else { continue };
            let socket = match key {
                "path" => SocketAddr::from_pathname(value),
                "abstract" => SocketAddr::from_abstract_name(value.as_bytes()),
                _ => continue,
            };
            found.extend(socket);
        }
    }
    found
}

fn unescape(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let hex = [bytes.next()?, bytes.next()?];
        out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
    }
    String::from_utf8(out).ok()
}

impl Bus {
    /// The bus at `address`, signed in to as this person and greeted, every
    /// answer to come by `by`.
    pub fn open(address: &str, by: Instant) -> Result<Self, Failure> {
        let stream = sockets(address)
            .iter()
            .find_map(|socket| UnixStream::connect_addr(socket).ok())
            .ok_or(Failure::Gone)?;
        let mut bus = Self { stream, serial: 0, by };
        // SAFETY: getuid takes nothing and cannot fail.
        let uid = unsafe { libc::getuid() }.to_string();
        let hex: String = uid.bytes().map(|b| format!("{b:02x}")).collect();
        bus.write(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes())?;
        if !bus.line()?.starts_with("OK ") {
            return Err(Failure::Refused);
        }
        bus.write(b"BEGIN\r\n")?;
        bus.call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
            &[],
        )?;
        Ok(bus)
    }

    fn left(&self) -> Result<Duration, Failure> {
        let left = self.by.saturating_duration_since(Instant::now());
        if left < Duration::from_millis(1) { Err(Failure::Gone) } else { Ok(left) }
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        self.stream.set_write_timeout(Some(self.left()?))?;
        self.stream.write_all(bytes)?;
        Ok(())
    }

    fn read(&mut self, bytes: &mut [u8]) -> Result<(), Failure> {
        // A timeout is for one read, and a program that sends a byte at a
        // time would have it begin again at each, so each is given what is
        // left of the whole.
        let mut at = 0;
        while at < bytes.len() {
            self.stream.set_read_timeout(Some(self.left()?))?;
            match self.stream.read(&mut bytes[at..])? {
                0 => return Err(Failure::Gone),
                n => at += n,
            }
        }
        Ok(())
    }

    /// A line of the sign-in, which is text until BEGIN.
    fn line(&mut self) -> Result<String, Failure> {
        let mut line = Vec::new();
        let mut byte = [0];
        while !line.ends_with(b"\r\n") {
            if line.len() > 512 {
                return Err(Failure::Odd);
            }
            self.read(&mut byte)?;
            line.push(byte[0]);
        }
        String::from_utf8(line).map_err(|_| Failure::Odd)
    }

    /// `interface.member` called at `path` of `to`, with `words` for its
    /// arguments, and the values it answered with. Nothing is ever started
    /// for being asked.
    pub fn call(
        &mut self,
        to: &str,
        path: &str,
        interface: &str,
        member: &str,
        words: &[&str],
    ) -> Result<Vec<Value>, Failure> {
        self.serial += 1;
        let message = call_message(self.serial, to, path, interface, member, words);
        self.write(&message)?;
        loop {
            // Anything else may come on the way, the bus's greeting among it.
            let came = self.message()?;
            if !came.answers(self.serial, to) {
                continue;
            }
            if came.kind == ERROR {
                return Err(Failure::Refused);
            }
            let mut from = Reading { bytes: &came.body, at: 0, big: came.big };
            return from.all(&came.signature).ok_or(Failure::Odd);
        }
    }

    fn message(&mut self) -> Result<Message, Failure> {
        let mut start = [0; 16];
        self.read(&mut start)?;
        let big = match start[0] {
            b'l' => false,
            b'B' => true,
            _ => return Err(Failure::Odd),
        };
        let number = |at: usize| {
            let four = [start[at], start[at + 1], start[at + 2], start[at + 3]];
            (if big { u32::from_be_bytes(four) } else { u32::from_le_bytes(four) }) as usize
        };
        let (body, fields) = (number(4), number(12));
        if body > MOST || fields > MOST {
            return Err(Failure::Odd);
        }
        let mut rest = vec![0; fields.next_multiple_of(8) + body];
        self.read(&mut rest)?;
        let body = rest.split_off(fields.next_multiple_of(8));
        // The fields are read with the sixteen bytes before them, where their
        // alignment is counted from: `(yv)` each, from the array's length on.
        let mut head = start.to_vec();
        head.extend_from_slice(&rest);
        let mut from = Reading { bytes: &head, at: 12, big };
        let list = from.value("a(yv)", 0).ok_or(Failure::Odd)?.0;
        let mut came = Message {
            kind: start[1],
            to: None,
            sender: String::new(),
            signature: String::new(),
            body,
            big,
        };
        for field in list.items() {
            match field.items() {
                [Value::Number(5), Value::Number(n)] => came.to = u32::try_from(*n).ok(),
                [Value::Number(7), Value::Text(s)] => came.sender = s.clone(),
                [Value::Number(8), Value::Text(s)] => came.signature = s.clone(),
                _ => {}
            }
        }
        Ok(came)
    }
}

const ANSWER: u8 = 2;
const ERROR: u8 = 3;
const THE_BUS: &str = "org.freedesktop.DBus";

struct Message {
    kind: u8,
    /// The number of the call it answers.
    to: Option<u32>,
    /// Who sent it, which the bus writes in and no sender can.
    sender: String,
    signature: String,
    body: Vec<u8>,
    /// Whether its numbers are the other way round.
    big: bool,
}

impl Message {
    /// Whether it answers call `serial`, made to `asked`, and is the one's who
    /// was asked: any program on a bus may send another an answer it was never
    /// asked for, and the calls here are numbered from one. The bus itself
    /// answers for a program that has gone. A name that is not the bus's own
    /// for a connection is owned by one it does not say, so an answer to one
    /// is anybody's, and nothing is taken from one but where to ask next.
    fn answers(&self, serial: u32, asked: &str) -> bool {
        let known = asked.starts_with(':') || asked == THE_BUS;
        self.to == Some(serial)
            && matches!(self.kind, ANSWER | ERROR)
            && (!known || self.sender == asked || self.kind == ERROR && self.sender == THE_BUS)
    }
}

/// Room left so that what comes next begins on a `to`th byte.
pub fn pad(out: &mut Vec<u8>, to: usize) {
    out.resize(out.len().next_multiple_of(to), 0);
}

/// A text as D-Bus has one: its length, itself and a nought.
pub fn put_text(out: &mut Vec<u8>, text: &str) {
    pad(out, 4);
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
    out.push(0);
}

fn call_message(
    serial: u32,
    to: &str,
    path: &str,
    interface: &str,
    member: &str,
    words: &[&str],
) -> Vec<u8> {
    let mut body = Vec::new();
    for word in words {
        put_text(&mut body, word);
    }
    let mut fields = Vec::new();
    for (code, kind, text) in
        [(1, b'o', path), (2, b's', interface), (3, b's', member), (6, b's', to)]
    {
        pad(&mut fields, 8);
        fields.extend_from_slice(&[code, 1, kind, 0]);
        put_text(&mut fields, text);
    }
    if !words.is_empty() {
        pad(&mut fields, 8);
        fields.extend_from_slice(&[8, 1, b'g', 0, words.len() as u8]);
        fields.extend(std::iter::repeat_n(b's', words.len()));
        fields.push(0);
    }
    // Little-endian, a call, NO_AUTO_START, version 1.
    let mut out = vec![b'l', 1, 2, 1];
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&serial.to_le_bytes());
    out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
    out.extend_from_slice(&fields);
    pad(&mut out, 8);
    out.extend_from_slice(&body);
    out
}

/// Values read out of a message's bytes, by a signature.
pub struct Reading<'a> {
    pub bytes: &'a [u8],
    pub at: usize,
    pub big: bool,
}

impl Reading<'_> {
    /// Every value of `signature`, and nothing of what is after them.
    pub fn all(&mut self, signature: &str) -> Option<Vec<Value>> {
        let mut found = Vec::new();
        let mut rest = signature;
        while !rest.is_empty() {
            let (value, after) = self.value(rest, 0)?;
            found.push(value);
            rest = after;
        }
        Some(found)
    }

    fn align(&mut self, to: usize) -> Option<()> {
        self.at = self.at.next_multiple_of(to);
        (self.at <= self.bytes.len()).then_some(())
    }

    fn take(&mut self, long: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(long)?;
        let taken = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(taken)
    }

    fn number(&mut self, long: usize) -> Option<u64> {
        self.align(long)?;
        let big = self.big;
        let bytes = self.take(long)?;
        let mut n = 0;
        for i in 0..long {
            let b = if big { bytes[i] } else { bytes[long - 1 - i] };
            n = n << 8 | u64::from(b);
        }
        Some(n)
    }

    fn text(&mut self, long: usize) -> Option<String> {
        let text = std::str::from_utf8(self.take(long)?).ok()?.to_string();
        (self.take(1)? == [0]).then_some(text)
    }

    /// One value of the type `signature` begins with, and the rest of it.
    pub fn value<'s>(&mut self, signature: &'s str, deep: usize) -> Option<(Value, &'s str)> {
        if deep > DEEPEST {
            return None;
        }
        let kind = *signature.as_bytes().first()?;
        let rest = signature.get(1..)?;
        let value = match kind {
            b'y' => Value::Number(self.number(1)?),
            b'n' | b'q' => Value::Number(self.number(2)?),
            b'i' | b'u' | b'h' => Value::Number(self.number(4)?),
            b'x' | b't' | b'd' => Value::Number(self.number(8)?),
            b'b' => Value::Bool(self.number(4)? != 0),
            b's' | b'o' => {
                let long = self.number(4)? as usize;
                Value::Text(self.text(long)?)
            }
            b'g' => {
                let long = self.number(1)? as usize;
                Value::Text(self.text(long)?)
            }
            b'v' => {
                let long = self.number(1)? as usize;
                let inside = self.text(long)?;
                let (value, left) = self.value(&inside, deep + 1)?;
                if !left.is_empty() {
                    return None;
                }
                value
            }
            b'(' | b'{' => {
                self.align(8)?;
                let end = if kind == b'(' { ')' } else { '}' };
                let mut parts = Vec::new();
                let mut inside = rest;
                while !inside.starts_with(end) {
                    let (value, after) = self.value(inside, deep + 1)?;
                    parts.push(value);
                    inside = after;
                }
                return Some((Value::Parts(parts), &inside[1..]));
            }
            b'a' => return self.list(rest, deep),
            _ => return None,
        };
        Some((value, rest))
    }

    fn list<'s>(&mut self, of: &'s str, deep: usize) -> Option<(Value, &'s str)> {
        let long = self.number(4)? as usize;
        self.align(match *of.as_bytes().first()? {
            b'(' | b'{' | b'x' | b't' | b'd' => 8,
            b'n' | b'q' => 2,
            b'y' | b'g' | b'v' => 1,
            _ => 4,
        })?;
        let end = self.at.checked_add(long).filter(|end| *end <= self.bytes.len())?;
        let mut items = Vec::new();
        while self.at < end {
            let before = self.at;
            items.push(self.value(of, deep + 1)?.0);
            // Every value takes a byte at least, or this never ends.
            if self.at == before || self.at > end {
                return None;
            }
        }
        Some((Value::List(items), after_one(of, deep)?))
    }
}

/// A signature with its first whole type taken off, for an array with nothing
/// in it to read one by.
fn after_one(signature: &str, deep: usize) -> Option<&str> {
    if deep > DEEPEST {
        return None;
    }
    let rest = signature.get(1..)?;
    match *signature.as_bytes().first()? {
        b'a' => after_one(rest, deep + 1),
        open @ (b'(' | b'{') => {
            let end = if open == b'(' { ')' } else { '}' };
            let mut inside = rest;
            while !inside.starts_with(end) {
                inside = after_one(inside, deep + 1)?;
            }
            Some(&inside[1..])
        }
        _ => Some(rest),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(signature: &str, bytes: &[u8]) -> Option<Vec<Value>> {
        Reading { bytes, at: 0, big: false }.all(signature)
    }

    #[test]
    fn the_address_of_a_bus() {
        let names = |a: &str| {
            sockets(a)
                .iter()
                .map(|s| match (s.as_pathname(), s.as_abstract_name()) {
                    (Some(p), _) => p.display().to_string(),
                    (_, Some(n)) => format!("@{}", String::from_utf8_lossy(n)),
                    _ => String::new(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(names("unix:path=/run/user/1000/bus"), ["/run/user/1000/bus"]);
        assert_eq!(
            names("unix:path=/run/a%20b,guid=0f;unix:abstract=/tmp/x"),
            ["/run/a b", "@/tmp/x"]
        );
        assert_eq!(names("tcp:host=localhost,port=1;autolaunch:"), Vec::<String>::new());
        assert_eq!(names("unix:path=%z"), Vec::<String>::new());
    }

    #[test]
    fn a_call_is_written_as_the_bus_reads_it() {
        let m = call_message(7, "org.a", "/b", "i.f", "M", &["x", "yz"]);
        // The body's length, the serial, and the whole aligned to eight
        // before the body.
        assert_eq!(&m[..4], [b'l', 1, 2, 1]);
        assert_eq!(&m[8..12], [7, 0, 0, 0]);
        let fields = u32::from_le_bytes([m[12], m[13], m[14], m[15]]) as usize;
        let body = u32::from_le_bytes([m[4], m[5], m[6], m[7]]) as usize;
        assert_eq!(m.len(), (16 + fields).next_multiple_of(8) + body);
        let mut from = Reading { bytes: &m, at: 12, big: false };
        let list = from.value("a(yv)", 0).expect("fields").0;
        let said: Vec<(u64, &str)> = list
            .items()
            .iter()
            .map(|f| (f.items()[0].number().unwrap_or(0), f.items()[1].text().unwrap_or("")))
            .collect();
        assert_eq!(said, [(1, "/b"), (2, "i.f"), (3, "M"), (6, "org.a"), (8, "ss")]);
        assert_eq!(
            read("ss", &m[m.len() - body..]),
            Some(vec![Value::Text("x".into()), Value::Text("yz".into())])
        );
    }

    #[test]
    fn values_of_each_kind() {
        assert_eq!(read("u", &[5, 0, 0, 0]), Some(vec![Value::Number(5)]));
        assert_eq!(read("b", &[1, 0, 0, 0]), Some(vec![Value::Bool(true)]));
        assert_eq!(read("s", &[2, 0, 0, 0, b'h', b'i', 0]), Some(vec![Value::Text("hi".into())]));
        assert_eq!(
            read("a{ss}", &[13, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, b'k', 0, 0, 0, 0, 0, 0, 0, 0]),
            Some(vec![Value::List(vec![Value::Parts(vec![
                Value::Text("k".into()),
                Value::Text(String::new())
            ])])])
        );
        assert_eq!(
            read("a(so)u", &[0, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0]),
            Some(vec![Value::List(vec![]), Value::Number(9)])
        );
        assert_eq!(
            read("v", &[1, b's', 0, 0, 1, 0, 0, 0, b'q', 0]),
            Some(vec![Value::Text("q".into())])
        );
        let mut big = Reading { bytes: &[0, 0, 0, 5], at: 0, big: true };
        assert_eq!(big.all("u"), Some(vec![Value::Number(5)]));
    }

    #[test]
    fn what_is_no_message_is_refused() {
        for (signature, bytes) in [
            ("s", &[9, 0, 0, 0, b'h', b'i', 0][..]), // longer than there is
            ("s", &[2, 0, 0, 0, b'h', b'i', 7][..]), // no end
            ("s", &[1, 0, 0, 0, 0xff, 0][..]),       // no text
            ("s", &[0xff, 0xff, 0xff, 0xff, 0][..]),
            ("as", &[0xff, 0xff, 0xff, 0x7f, 0][..]),
            ("as", &[3, 0, 0, 0, 0, 0, 0, 0, 0][..]), // ends inside a value
            ("a()", &[8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0][..]), // never ends
            ("(", &[0; 16][..]),
            ("a", &[0; 16][..]),
            ("Z", &[0; 16][..]),
            ("v", &[2, b'u', b'u', 0, 0, 0, 0, 0, 0, 0, 0, 0][..]),
        ] {
            assert_eq!(read(signature, bytes), None, "{signature} {bytes:?}");
        }
        // One within another without end.
        assert_eq!(read(&"a".repeat(64), &[0; 512]), None);
        assert_eq!(read(&format!("{}u{}", "(".repeat(64), ")".repeat(64)), &[0; 512]), None);
        let mut nested = vec![0u8; 0];
        for _ in 0..64 {
            nested.extend_from_slice(&[1, b'v', 0]);
        }
        assert_eq!(read("v", &nested), None);
    }

    #[test]
    fn whose_answer_an_answer_is() {
        let came = |kind: u8, to: u32, sender: &str| Message {
            kind,
            to: Some(to),
            sender: sender.into(),
            signature: String::new(),
            body: Vec::new(),
            big: false,
        };
        for (asked, sender) in
            [(":1.8", ":1.8"), (THE_BUS, THE_BUS), ("org.a11y.atspi.Registry", ":1.2")]
        {
            assert!(came(ANSWER, 7, sender).answers(7, asked), "{asked}");
            assert!(came(ERROR, 7, sender).answers(7, asked), "{asked}");
            assert!(!came(ANSWER, 6, sender).answers(7, asked), "{asked}");
            // A call and a signal, under the number of the one made.
            assert!(!came(1, 7, sender).answers(7, asked) && !came(4, 7, sender).answers(7, asked));
        }
        for (asked, sender) in [(":1.8", ":1.7"), (":1.8", ""), (THE_BUS, ":1.7")] {
            assert!(!came(ANSWER, 7, sender).answers(7, asked), "{asked} {sender}");
            assert!(!came(ERROR, 7, sender).answers(7, asked), "{asked} {sender}");
        }
        // The bus, for one that is gone: that it is, and nothing else.
        assert!(came(ERROR, 7, THE_BUS).answers(7, ":1.8"));
        assert!(!came(ANSWER, 7, THE_BUS).answers(7, ":1.8"));
    }

    #[test]
    fn a_refusal_is_no_answer() {
        let made = crate::made::Made::new();
        let bus = made.bus(vec![crate::made::Told(
            "org.a",
            "/a",
            "M",
            "",
            crate::made::Say::Text("said"),
        )]);
        let mut bus = Bus::open(&bus, Instant::now() + Duration::from_secs(5)).expect("open");
        assert_eq!(bus.call("org.a", "/a", "i.f", "M", &[]).expect("said")[0].text(), Some("said"));
        assert!(matches!(bus.call("org.a", "/a", "i.f", "N", &[]), Err(Failure::Refused)));
        assert!(bus.call("org.a", "/a", "i.f", "M", &[]).is_ok());
    }
}
