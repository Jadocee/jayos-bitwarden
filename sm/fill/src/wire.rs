//! D-Bus as it is spoken over a socket with a browser at one end and this at
//! the other: signing it in, one message read, and one made.
//!
//! WITH NO BUS BETWEEN, a message carries no sender and needs no
//! destination: the socket has two ends, and the kernel says whose the other
//! is (door.rs). The reading of a value out of a message's bytes is the one
//! suggest's helper reads the accessibility bus with, whose lengths and
//! depths are held to.

use std::io::{Read, Write};

use jayos_bitwarden_suggest::dbus::{Reading, Value, pad, put_text};

use crate::secret::Secret;

pub const CALL: u8 = 1;
pub const ANSWER: u8 = 2;
pub const ERROR: u8 = 3;
pub const SIGNAL: u8 = 4;

/// The flag on a call that wants no answer.
const NO_ANSWER: u8 = 1;
/// The most of one message that is kept. The longest asked for is the fields of
/// a page.
const MOST: usize = 1024 * 1024;
/// The most a message may be at all, by D-Bus.
const LONGEST: usize = 128 * 1024 * 1024;
/// The longest line of the signing in, and the most of them.
const LINE: usize = 512;
const LINES: usize = 32;

/// Why nothing came, or nothing that could be read. Nothing here says more:
/// whichever it is, the connection is let go.
#[derive(Debug, PartialEq, Eq)]
pub struct Gone;

impl From<std::io::Error> for Gone {
    fn from(_: std::io::Error) -> Self {
        Self
    }
}

/// The values of a message, put in one after another.
#[derive(Default, Debug)]
pub struct Values {
    signature: String,
    body: Vec<u8>,
}

impl Values {
    pub fn text(mut self, text: &str) -> Self {
        self.signature.push('s');
        put_text(&mut self.body, text);
        self
    }

    pub fn number(mut self, number: u32) -> Self {
        self.signature.push('u');
        self.whole(number)
    }

    /// A number that may be below nothing.
    pub fn int(mut self, number: i32) -> Self {
        self.signature.push('i');
        self.signed(number)
    }

    pub fn yes(mut self, yes: bool) -> Self {
        self.signature.push('b');
        self.whole(u32::from(yes))
    }

    /// An object: whose it is, and its path.
    pub fn object(mut self, of: &str, path: &str) -> Self {
        self.signature.push_str("(so)");
        self.put_object(of, path);
        self
    }

    pub fn texts(mut self, texts: &[&str]) -> Self {
        self.signature.push_str("as");
        self.list(4, |body| texts.iter().for_each(|text| put_text(body, text)))
    }

    /// A list with nothing in it, of `each`, which begins on an eighth byte.
    pub fn none_of(mut self, each: &str) -> Self {
        self.signature.push('a');
        self.signature.push_str(each);
        self.list(8, |_| ())
    }

    /// The accessibility interfaces' question for every object of some roles
    /// in some states, in the order they stand in, `count` of them or, for 0,
    /// all: a rule, and how its answers are wanted.
    pub fn matching(mut self, states: [u32; 2], roles: [u32; 4], count: i32) -> Self {
        const ALL: i32 = 1;
        const ANY: i32 = 2;
        self.signature.push_str("(aiia{ss}iaiiasib)uib");
        pad(&mut self.body, 8);
        self = self.list(4, |body| states.iter().for_each(|n| body.extend(n.to_le_bytes())));
        self = self.signed(ALL);
        // No attributes: a list of pairs, each beginning on an eighth byte.
        self = self.list(8, |_| ()).signed(ALL);
        self = self.list(4, |body| roles.iter().for_each(|n| body.extend(n.to_le_bytes())));
        self = self.signed(ANY);
        // No interfaces, not the ones that do not match, in the page's order.
        self = self.list(4, |_| ()).signed(ALL).whole(0);
        self.whole(1).signed(count).whole(1)
    }

    fn put_object(&mut self, of: &str, path: &str) {
        pad(&mut self.body, 8);
        put_text(&mut self.body, of);
        put_text(&mut self.body, path);
    }

    fn whole(mut self, number: u32) -> Self {
        pad(&mut self.body, 4);
        self.body.extend_from_slice(&number.to_le_bytes());
        self
    }

    fn signed(self, number: i32) -> Self {
        self.whole(number as u32)
    }

    fn list(mut self, on: usize, fill: impl FnOnce(&mut Vec<u8>)) -> Self {
        list(&mut self.body, on, fill);
        self
    }
}

/// What a browser says of its objects, which the one the tests have in a
/// browser's place says through these.
impl Values {
    /// Objects, one after another.
    pub fn objects(mut self, of: &str, paths: &[&str]) -> Self {
        self.signature.push_str("a(so)");
        self.list(8, |body| {
            for path in paths {
                pad(body, 8);
                put_text(body, of);
                put_text(body, path);
            }
        })
    }

    /// What an object is related to and how, one each, as it says it.
    pub fn related(mut self, to: &[(u32, &str, &str)]) -> Self {
        self.signature.push_str("a(ua(so))");
        self.list(8, |body| {
            for (how, of, path) in to {
                pad(body, 8);
                body.extend_from_slice(&how.to_le_bytes());
                list(body, 8, |body| {
                    put_text(body, of);
                    put_text(body, path);
                });
            }
        })
    }

    /// Whole numbers in a list, as a state is said in.
    pub fn numbers(mut self, numbers: &[u32]) -> Self {
        self.signature.push_str("au");
        self.list(4, |body| {
            numbers.iter().for_each(|n| body.extend_from_slice(&n.to_le_bytes()));
        })
    }

    /// Four whole numbers that may be below nothing, as a place is said in.
    pub fn place(mut self, place: [i32; 4]) -> Self {
        self.signature.push_str("(iiii)");
        pad(&mut self.body, 8);
        place.iter().for_each(|n| self.body.extend_from_slice(&n.to_le_bytes()));
        self
    }

    /// One value in a box that says what it holds, as a property comes. It is
    /// put in by `inside`, in its place, since where it begins says how it is
    /// padded.
    pub fn boxed(mut self, inside: impl Fn(Self) -> Self) -> Self {
        let holds = inside(Self::default()).signature;
        self.body.push(holds.len() as u8);
        self.body.extend_from_slice(holds.as_bytes());
        self.body.push(0);
        let before = std::mem::take(&mut self.signature) + "v";
        Self { signature: before, ..inside(self) }
    }
}

/// A list whose elements `fill` puts in, each beginning on an `on`th byte. The
/// bytes before the first are there though there be no first, and are not
/// counted in its length.
fn list(body: &mut Vec<u8>, on: usize, fill: impl FnOnce(&mut Vec<u8>)) {
    pad(body, 4);
    let at = body.len();
    body.extend_from_slice(&[0; 4]);
    pad(body, on);
    let start = body.len();
    fill(body);
    let long = (body.len() - start) as u32;
    body[at..at + 4].copy_from_slice(&long.to_le_bytes());
}

/// Everything of a message but its values: what it is, its number, and a
/// field for each of the rest.
fn head(kind: u8, serial: u32, fields: &[(u8, u8, &str)], to: Option<u32>, long: u32) -> Vec<u8> {
    let mut list = Vec::new();
    for (code, as_a, text) in fields.iter().filter(|(_, _, text)| !text.is_empty()) {
        pad(&mut list, 8);
        list.extend_from_slice(&[*code, 1, *as_a, 0]);
        if *as_a == b'g' {
            list.push(text.len() as u8);
            list.extend_from_slice(text.as_bytes());
            list.push(0);
        } else {
            put_text(&mut list, text);
        }
    }
    if let Some(to) = to {
        pad(&mut list, 8);
        list.extend_from_slice(&[5, 1, b'u', 0]);
        list.extend_from_slice(&to.to_le_bytes());
    }
    let mut out = vec![b'l', kind, 0, 1];
    out.extend_from_slice(&long.to_le_bytes());
    out.extend_from_slice(&serial.to_le_bytes());
    out.extend_from_slice(&(list.len() as u32).to_le_bytes());
    out.extend_from_slice(&list);
    pad(&mut out, 8);
    out
}

/// A call of `interface.member` at `path`.
pub fn call(serial: u32, path: &str, interface: &str, member: &str, values: &Values) -> Vec<u8> {
    let fields = [
        (1, b'o', path),
        (2, b's', interface),
        (3, b's', member),
        (8, b'g', values.signature.as_str()),
    ];
    let mut out = head(CALL, serial, &fields, None, values.body.len() as u32);
    out.extend_from_slice(&values.body);
    out
}

/// The one call that carries a secret: `interface.member` at `path`, the
/// secret its only value. It is made in place of its own and goes to the
/// socket from there. None where it is not text that D-Bus carries, or does
/// not fit.
pub fn call_with(
    serial: u32,
    path: &str,
    interface: &str,
    member: &str,
    secret: &[u8],
) -> Option<Secret> {
    let text = std::str::from_utf8(secret).ok()?;
    if text.contains('\0') || secret.len() > MOST {
        return None;
    }
    let fields = [(1, b'o', path), (2, b's', interface), (3, b's', member), (8, b'g', "s")];
    let long = secret.len() as u32;
    let start = head(CALL, serial, &fields, None, long + 5);
    let mut out = Secret::with_room(start.len() + secret.len() + 5).ok()?;
    let whole = out.put(&start) && out.put(&long.to_le_bytes()) && out.put(secret) && out.put(&[0]);
    whole.then_some(out)
}

/// The answer to call `to`.
pub fn answer(serial: u32, to: u32, values: &Values) -> Vec<u8> {
    let fields = [(8, b'g', values.signature.as_str())];
    let mut out = head(ANSWER, serial, &fields, Some(to), values.body.len() as u32);
    out.extend_from_slice(&values.body);
    out
}

/// That call `to` was for nothing there is here.
pub fn refusal(serial: u32, to: u32) -> Vec<u8> {
    let fields = [(4, b's', "org.freedesktop.DBus.Error.UnknownMethod")];
    head(ERROR, serial, &fields, Some(to), 0)
}

/// One message, as it came.
#[derive(Debug, Default)]
pub struct Message {
    pub kind: u8,
    pub serial: u32,
    /// The number of the call it answers.
    pub to: Option<u32>,
    pub path: String,
    pub interface: String,
    pub member: String,
    /// Whether whoever sent it waits for an answer.
    pub waits: bool,
    signature: String,
    body: Vec<u8>,
    big: bool,
}

impl Message {
    /// Its values, or None where they are not what it says they are, as those
    /// of a body that was too long to keep are not.
    pub fn values(&self) -> Option<Vec<Value>> {
        Reading { bytes: &self.body, at: 0, big: self.big }.all(&self.signature)
    }
}

/// The next message of `from`.
///
/// ONE THAT IS TOO LONG IS STILL ONE, and the next begins after it. How long
/// an answer is can be a page's to say, whose title is its window's name, and
/// a connection given up for that would be the last this browser makes until it
/// is started again: any page in any window could end filling in all of them.
/// So its body is passed over, and whoever asked is told that there was no
/// answer.
pub fn read(from: &mut impl Read) -> Result<Message, Gone> {
    let mut start = [0; 16];
    from.read_exact(&mut start)?;
    let big = match start[0] {
        b'l' => false,
        b'B' => true,
        _ => return Err(Gone),
    };
    let number = |at: usize| {
        let four = [start[at], start[at + 1], start[at + 2], start[at + 3]];
        if big { u32::from_be_bytes(four) } else { u32::from_le_bytes(four) }
    };
    let (body, fields) = (number(4) as usize, number(12) as usize);
    // What is in the fields is the browser's own, and never long.
    if fields > MOST || start.len() + fields.next_multiple_of(8) + body > LONGEST {
        return Err(Gone);
    }
    let mut rest = vec![0; fields.next_multiple_of(8)];
    from.read_exact(&mut rest)?;
    let mut kept = Vec::new();
    if body > MOST {
        pass_over(from, body as u64)?;
    } else {
        kept.resize(body, 0);
        from.read_exact(&mut kept)?;
    }
    // The fields are read with the sixteen bytes before them, from which
    // their alignment is counted: `(yv)` each, from the list's length on.
    let mut head = start.to_vec();
    head.extend_from_slice(&rest);
    let (list, _) = Reading { bytes: &head, at: 12, big }.value("a(yv)", 0).ok_or(Gone)?;
    let mut came = Message {
        kind: start[1],
        serial: number(8),
        waits: start[1] == CALL && start[2] & NO_ANSWER == 0,
        body: kept,
        big,
        ..Message::default()
    };
    for field in list.items() {
        match field.items() {
            [Value::Number(1), Value::Text(s)] => came.path = s.clone(),
            [Value::Number(2), Value::Text(s)] => came.interface = s.clone(),
            [Value::Number(3), Value::Text(s)] => came.member = s.clone(),
            [Value::Number(5), Value::Number(n)] => came.to = u32::try_from(*n).ok(),
            [Value::Number(8), Value::Text(s)] => came.signature = s.clone(),
            _ => {}
        }
    }
    Ok(came)
}

/// Reads as many bytes as this and keeps none of them.
fn pass_over(from: &mut impl Read, long: u64) -> Result<(), Gone> {
    let passed = std::io::copy(&mut from.take(long), &mut std::io::sink())?;
    if passed == long { Ok(()) } else { Err(Gone) }
}

/// Signs in whoever is at the other end, whom the kernel has named already,
/// so that nothing they say of themselves is asked for or believed. It ends
/// with the first message still to come.
pub fn sign_in(stream: &mut (impl Read + Write)) -> Result<(), Gone> {
    let mut nought = [1];
    stream.read_exact(&mut nought)?;
    if nought != [0] {
        return Err(Gone);
    }
    for _ in 0..LINES {
        let line = line(stream)?;
        let mut words = line.split(' ');
        let reply = match (words.next(), words.next(), words.next()) {
            (Some("AUTH"), Some("EXTERNAL"), Some(_)) | (Some("DATA"), _, _) => {
                "OK 6a61796f7366696c6c00000000000000"
            }
            (Some("AUTH"), Some("EXTERNAL"), None) => "DATA",
            (Some("AUTH" | "CANCEL" | "ERROR"), _, _) => "REJECTED EXTERNAL",
            (Some("BEGIN"), _, _) => return Ok(()),
            // Handing over open files among them, which nothing here does.
            _ => "ERROR",
        };
        stream.write_all(format!("{reply}\r\n").as_bytes())?;
    }
    Err(Gone)
}

/// A line of the signing in, which is text until BEGIN, read a byte at a time
/// since what comes after BEGIN is a message's.
pub fn line(from: &mut impl Read) -> Result<String, Gone> {
    let mut line = Vec::new();
    let mut byte = [0];
    while !line.ends_with(b"\r\n") {
        if line.len() > LINE {
            return Err(Gone);
        }
        from.read_exact(&mut byte)?;
        line.push(byte[0]);
    }
    line.truncate(line.len() - 2);
    String::from_utf8(line).map_err(|_| Gone)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What GLib writes for the same messages, so that this is not held to its
    /// own reading alone.
    const MATCHES: &str = "6c0100014c000000070000008300000001016f001c0000002f6f72672f613131792f61747370692f61636365737369626c652f370000000002017300190000006f72672e613131792e61747370692e436f6c6c656374696f6e00000000000000080167001528616969617b73737d696169696173696229756962000000000000030173000a0000004765744d61746368657300000000000008000000000000020000000001000000000000000000000001000000100000000000000000010000008000000000000002000000000000000100000000000000010000000000000001000000";
    const WRITE: &str = "6c0100010f000000090000007000000001016f001c0000002f6f72672f613131792f61747370692f61636365737369626c652f3700000000020173001b0000006f72672e613131792e61747370692e4564697461626c655465787400000000000801670001730000030173000f00000053657454657874436f6e74656e7473000a0000006d6164652d757020c3a900";
    const RELATIONS: &str = "6c0201015e000000030000001800000008016700096128756128736f29290000050175000201000056000000000000000700000013000000040000003a312e3200000000020000002f720000000000000d0000002e000000040000003a312e32000000001d0000002f6f72672f613131792f61747370692f61636365737369626c652f313200";
    const NAMED: &str = "6c0201011000000004000000100000000801670001760000050175000201000001730000070000005369676e20696e00";
    const PARENT: &str = "6c0201011b0000000500000010000000080167000176000005017500020100000428736f29000000040000003a312e3200000000020000002f7800";
    const STATES: &str =
        "6c0201010c000000060000001000000008016700026175000501750002010000080000000300000004000000";
    const NOBODY: &str = "6c02010108000000070000002800000008016700146128736f757561286969736929752862626229290000000000000005017500020100000000000000000000";
    const EMBEDDED: &str = "6c020101300000000800000018000000080167000428736f29000000000000000501750002010000040000003a312e31000000001f0000002f6f72672f613131792f61747370692f61636365737369626c652f726f6f7400";
    const PATH: &str = "/org/a11y/atspi/accessible/7";
    const ME: &str = ":1.2";

    fn bytes(hex: &str) -> Vec<u8> {
        let digit = |byte: u8| char::from(byte).to_digit(16).unwrap() as u8;
        hex.as_bytes().chunks(2).map(|two| digit(two[0]) << 4 | digit(two[1])).collect()
    }

    fn read_all(hex: &str) -> Message {
        let bytes = bytes(hex);
        let mut from = bytes.as_slice();
        let message = read(&mut from).unwrap();
        assert!(from.is_empty(), "{} bytes are left", from.len());
        message
    }

    #[test]
    fn an_answer_is_what_glib_writes() {
        let new = Values::default;
        for (serial, values, hex) in [
            (
                3,
                new().related(&[(7, ME, "/r"), (13, ME, "/org/a11y/atspi/accessible/12")]),
                RELATIONS,
            ),
            (4, new().boxed(|v| v.text("Sign in")), NAMED),
            (5, new().boxed(|v| v.object(ME, "/x")), PARENT),
            (6, new().numbers(&[3, 4]), STATES),
            (7, new().none_of("(souua(iisi)u(bbb))"), NOBODY),
            (8, new().object(":1.1", "/org/a11y/atspi/accessible/root"), EMBEDDED),
        ] {
            let ours = answer(serial, 258, &values);
            // GLib says of an answer that it wants none, which goes without
            // saying.
            let mut glibs = bytes(hex);
            assert_eq!(std::mem::take(&mut glibs[2]), 1);
            assert_eq!(ours, glibs, "{serial}");
            let read = read_all(hex);
            assert_eq!((read.kind, read.serial, read.to), (ANSWER, serial, Some(258)));
        }
    }

    #[test]
    fn a_call_says_what_glibs_says() {
        let find = Values::default().matching([1 << 25, 0], [0, 1 << 8, 1 << 15, 0], 0);
        let ours = call(7, PATH, "org.a11y.atspi.Collection", "GetMatches", &find);
        let mut ours = ours.as_slice();
        let (ours, glibs) = (read(&mut ours).unwrap(), read_all(MATCHES));
        assert_eq!(
            (&ours.path, &ours.interface, &ours.member, &ours.signature, ours.serial, ours.kind),
            (&glibs.path, &glibs.interface, &glibs.member, &glibs.signature, glibs.serial, CALL)
        );
        assert!(ours.waits && glibs.waits);
        assert_eq!(ours.body, glibs.body);
        assert!(ours.values().is_some());
    }

    #[test]
    fn the_message_that_carries_a_secret_carries_it_whole() {
        let write = "org.a11y.atspi.EditableText";
        let glibs = read_all(WRITE);
        let secret = "made-up \u{e9}".as_bytes();
        let ours = call_with(9, PATH, write, "SetTextContents", secret).unwrap();
        let mut from = ours.bytes();
        let read = read(&mut from).unwrap();
        assert!(from.is_empty());
        assert_eq!((&read.path, &read.member), (&glibs.path, &glibs.member));
        assert_eq!((read.signature.as_str(), &read.body), ("s", &glibs.body));
        assert_eq!(read.values().unwrap(), [Value::Text("made-up \u{e9}".into())]);
        // None is made of what D-Bus has no text for.
        assert!(call_with(9, PATH, write, "SetTextContents", b"a\0b").is_none());
        assert!(call_with(9, PATH, write, "SetTextContents", b"\xff\xfe").is_none());
    }

    /// Cut short anywhere, with a length that is not its own, or of no kind
    /// there is, a message is none; and nothing here ends the program.
    #[test]
    fn what_is_no_message_is_refused() {
        for hex in [MATCHES, WRITE, RELATIONS, PARENT, EMBEDDED] {
            let whole = bytes(hex);
            for end in 0..whole.len() {
                assert_eq!(read(&mut &whole[..end]).err(), Some(Gone));
            }
            for at in 0..whole.len() {
                for to in [0, 1, 0x7f, 0xff] {
                    let mut other = whole.clone();
                    other[at] = to;
                    // Whatever it is read as, it is read or refused.
                    if let Ok(message) = read(&mut other.as_slice()) {
                        let _ = message.values();
                    }
                }
            }
        }
        // Fields that are long, however well they are written.
        let long = call(7, &"/a".repeat(MOST), "a.b", "C", &Values::default());
        assert_eq!(read(&mut long.as_slice()).err(), Some(Gone));
        // And a body that is longer than D-Bus has any message be, all of it
        // there.
        let named = bytes(NAMED);
        let fields = u32::from_le_bytes(named[12..16].try_into().unwrap()) as usize;
        let room = LONGEST - 16 - fields.next_multiple_of(8);
        for (body, passed) in [(room, true), (room + 1, false), (u32::MAX as usize, false)] {
            let mut other = named.clone();
            other[4..8].copy_from_slice(&(body as u32).to_le_bytes());
            let came = read(&mut other.chain(std::io::repeat(0)));
            assert_eq!(came.is_ok_and(|came| came.values().is_none()), passed, "{body}");
        }
    }

    /// What there is to read, and the most of it that was asked for at once.
    struct Pieces<'a>(&'a [u8], usize);

    impl Read for Pieces<'_> {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            self.1 = self.1.max(into.len());
            self.0.read(into)
        }
    }

    /// The whole of it is read, so that the next is read where it begins, and
    /// none of it is kept.
    #[test]
    fn a_message_too_long_to_keep_is_passed_over() {
        let named = |long: usize| {
            let text = Values::default().boxed(|inside| inside.text(&"a".repeat(long)));
            answer(5, 258, &text)
        };
        // The text's four bytes of length and its nought, and the three before
        // it that say what is in the box.
        let around = Values::default().boxed(|inside| inside.text("")).body.len();
        for (long, kept) in [(MOST - around, true), (MOST - around + 1, false), (3 * MOST, false)] {
            let mut two = named(long);
            two.extend(bytes(NAMED));
            let mut from = Pieces(&two, 0);
            let first = read(&mut from).unwrap();
            assert_eq!((first.kind, first.serial, first.to), (ANSWER, 5, Some(258)), "{long}");
            assert_eq!(first.values().is_some(), kept, "{long}");
            assert_eq!(first.body.is_empty(), !kept, "{long}");
            assert!(from.1 <= MOST, "{long}: {} at once", from.1);
            let next = read(&mut from).unwrap();
            assert_eq!(next.values().unwrap(), [Value::Text("Sign in".into())], "{long}");
            assert!(from.0.is_empty(), "{long}");
        }
        // Cut short, it is none, however much of it there was.
        let whole = named(MOST);
        for end in [whole.len() - 1, whole.len() / 2, 200] {
            assert_eq!(read(&mut &whole[..end]).err(), Some(Gone), "{end}");
        }
    }

    /// The other end, as it signs in: read whole, and what was said to it.
    struct End<'a>(&'a [u8], Vec<u8>);

    impl Read for End<'_> {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(into)
        }
    }

    impl Write for End<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.1.write(bytes)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn whoever_signs_in_is_signed_in_and_nobody_waits_for_who_does_not() {
        let signs = |says: &str| {
            let mut end = End(says.as_bytes(), Vec::new());
            let done = sign_in(&mut end).is_ok();
            let left = end.0.len();
            (done, String::from_utf8(end.1).unwrap(), left)
        };
        const OK: &str = "OK 6a61796f7366696c6c00000000000000\r\n";
        // GLib's way, with the open files it asks to hand over, and libdbus's,
        // which leaves the first word empty and is asked for it.
        let (done, said, left) =
            signs("\0AUTH\r\nAUTH EXTERNAL 30\r\nNEGOTIATE_UNIX_FD\r\nBEGIN\r\nl...");
        assert!(done);
        assert_eq!(said, format!("REJECTED EXTERNAL\r\n{OK}ERROR\r\n"));
        assert_eq!(left, 4, "the first message was read into");
        let (done, said, _) = signs("\0AUTH EXTERNAL\r\nDATA\r\nBEGIN\r\n");
        assert!(done);
        assert_eq!(said, format!("DATA\r\n{OK}"));
        for says in ["", "AUTH EXTERNAL 30\r\nBEGIN\r\n", "\0", "\0AUTH EXTERNAL 30\r\n"] {
            assert!(!signs(says).0, "{says:?}");
        }
        assert!(!signs(&format!("\0{}", "AUTH\r\n".repeat(LINES + 1))).0);
        assert!(!signs(&format!("\0{}\r\nBEGIN\r\n", "a".repeat(LINE + 1))).0);
    }
}
