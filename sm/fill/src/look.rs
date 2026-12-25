//! What is asked about a sign-in, and what has to be true of it.
//!
//! TWO QUESTIONS, and they are kept apart. `find` goes through the tab in
//! front for a sign-in, and names the objects it is made of. `breath` asks
//! those very objects for everything that matters about them, all in one
//! message, and `Seen::wrong` judges what they say. An offer is made after
//! both, and a secret is written after a `breath` of its own, by the same
//! `wrong`: there is one list of what has to be true, and nothing on it is
//! taken from before.
//!
//! NOTHING HERE BELIEVES THE PAGE. The address of a document, whose child an
//! object is, what kind of field it is and whether it is on show are the
//! browser's own process's to say. What the page calls itself is used for one
//! thing, to tell which of a browser's windows is the one in front, where the
//! browser's words and the compositor's have to be the same.

use std::time::Instant;

use jayos_bitwarden_suggest::dbus::Value;

use crate::browser::{Browser, Question, Said, question};
use crate::desktop::Front;
use crate::wire::Values;

const OBJECT: &str = "org.a11y.atspi.Accessible";
const DOCUMENT: &str = "org.a11y.atspi.Document";
const PLACE: &str = "org.a11y.atspi.Component";
const MATCHES: &str = "org.a11y.atspi.Collection";
const TEXT: &str = "org.a11y.atspi.Text";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// What kind an object is, by the accessibility interfaces' own numbers.
const WINDOW: u64 = 23;
const PASSWORD: u64 = 40;
const ENTRY: u64 = 79;
/// Every kind of document there is: a page is the fourth of them.
const DOCUMENTS: [u64; 6] = [82, 92, 93, 94, 95, 96];
/// How a window is related to the document of the tab that it shows.
const SHOWS: u64 = 13;

/// What state an object is in, a bit each.
const EDITABLE: u64 = 1 << 7;
const ENABLED: u64 = 1 << 8;
const FOCUSED: u64 = 1 << 12;
const SHOWING: u64 = 1 << 25;
const VISIBLE: u64 = 1 << 30;
const READ_ONLY: u64 = 1 << 43;

/// How many objects may be around a field, one within another.
const DEEPEST: usize = 256;
/// The least a field may measure, in either direction.
const LEAST: [i32; 2] = [40, 12];
/// The most there may be between a sign-in's two fields.
const NEAR: i32 = 200;
/// The most of a text field's text that is read, to see whose name it holds.
const LONGEST_NAME: i32 = 1024;

/// The objects a sign-in is made of, by the names the browser gave them. An
/// object belongs to one document for as long as it lives, and its name is not
/// given to another: one of a page that has gone answers to nobody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignIn {
    pub password: String,
    /// The text field just before it in the same document, or none.
    pub name: Option<String>,
    /// Everything the password field is in, from the nearest out to the
    /// window, which is the last.
    pub within: Vec<String>,
    /// Those of them that are documents, the field's own first and the tab's
    /// last.
    pub documents: Vec<String>,
}

impl SignIn {
    fn window(&self) -> &str {
        self.within.last().map_or("", String::as_str)
    }

    fn tab(&self) -> &str {
        self.documents.last().map_or("", String::as_str)
    }
}

/// One field, as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Field {
    pub kind: u64,
    pub states: u64,
    /// Where it is in its window as that is drawn, and how large.
    pub place: [i32; 4],
    /// How many characters it holds.
    pub long: i32,
}

impl Field {
    fn is(&self, state: u64) -> bool {
        self.states & state == state
    }

    /// Whether a person could type into it.
    fn takes_text(&self) -> bool {
        self.is(SHOWING | VISIBLE | EDITABLE | ENABLED) && !self.is(READ_ONLY)
    }
}

/// A sign-in as it is at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    pub password: Field,
    pub name: Option<Field>,
    /// What the text field holds.
    pub named: String,
    /// The addresses of its documents, in their order.
    pub pages: Vec<String>,
    /// What its window calls itself.
    pub title: String,
    /// What each object it is in says that it is in, in their order, the field
    /// itself first.
    pub within: Vec<String>,
    /// The password fields on show in the tab.
    pub others: Vec<String>,
}

/// What an offer was made for, which has to be so still.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub signin: SignIn,
    pub pages: Vec<String>,
    /// The window in front, by Hyprland's name for it.
    pub window: String,
}

/// What a judgement may leave out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Leave {
    /// The popup has the keyboard, so that no field has it.
    pub focus: bool,
    /// The two that ask the browser to go through the page: what each object
    /// is in, and the tab's other password fields. An offer that stands is
    /// looked at without them four times a second.
    pub page: bool,
}

pub const NOTHING: Leave = Leave { focus: false, page: false };

/// What is not so, in the order it is judged. Each is a check of its own, and
/// one that is not made is a way in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    /// There is no window in front, or the session is locked.
    Front,
    /// Another window is in front, or this one is another process's.
    Window,
    /// The field is not in the window in front.
    Elsewhere,
    /// The window is a private one, or may be.
    Private,
    /// One of the pages around it is at another address.
    Page,
    /// It is in something else than it was.
    Moved,
    /// It is not the only password field on show.
    Others,
    /// The field is no password field, or its text field no text field.
    Kind,
    /// It is not on show, or nobody could type into it.
    Shut,
    /// It is smaller than a field a person would see.
    Small,
    /// There is something in it.
    Full,
    /// The focus is in neither field.
    Focus,
}

impl Wrong {
    /// Whether the sign-in is the same one all the same, and may only have to
    /// be waited for.
    pub fn is_for_now(self) -> bool {
        matches!(self, Self::Small | Self::Full | Self::Focus)
    }
}

impl Seen {
    /// The first thing that is not as it has to be for `made`, with `front`
    /// in front, or None where all of it is.
    pub fn wrong(
        &self,
        made: &Made,
        browser: &Browser,
        front: Option<&Front>,
        leave: Leave,
    ) -> Option<Wrong> {
        let Some(front) = front else { return Some(Wrong::Front) };
        if front.address != made.window || front.pid != browser.pid {
            return Some(Wrong::Window);
        }
        if self.title != front.title {
            return Some(Wrong::Elsewhere);
        }
        if !browser.kind.has_ordinary(&front.title) {
            return Some(Wrong::Private);
        }
        self.wrong_page(made, leave).or_else(|| self.wrong_fields(leave))
    }

    fn wrong_fields(&self, leave: Leave) -> Option<Wrong> {
        let name = self.name.as_ref();
        if self.password.kind != PASSWORD || name.is_some_and(|f| f.kind != ENTRY) {
            return Some(Wrong::Kind);
        }
        if !self.password.takes_text() || name.is_some_and(|f| !f.takes_text()) {
            return Some(Wrong::Shut);
        }
        let [_, _, wide, high] = self.password.place;
        if wide < LEAST[0] || high < LEAST[1] {
            return Some(Wrong::Small);
        }
        if self.password.long != 0 {
            return Some(Wrong::Full);
        }
        let focused = self.password.is(FOCUSED) || name.is_some_and(|f| f.is(FOCUSED));
        if !focused && !leave.focus {
            return Some(Wrong::Focus);
        }
        None
    }

    fn wrong_page(&self, made: &Made, leave: Leave) -> Option<Wrong> {
        if self.pages != made.pages {
            return Some(Wrong::Page);
        }
        if leave.page {
            return None;
        }
        if self.within != made.signin.within {
            return Some(Wrong::Moved);
        }
        (self.others != [made.signin.password.as_str()]).then_some(Wrong::Others)
    }

    /// Whether the text field is close enough to the password's to be the name
    /// for it, on one line with it or over it: the search box of a page's head
    /// comes before its password field too. One with no place yet is.
    pub fn has_its_name(&self) -> bool {
        let Some(name) = &self.name else { return true };
        let ([x, y, wide, high], [nx, ny, nwide, nhigh]) = (self.password.place, name.place);
        if nwide < 1 || nhigh < 1 || wide < LEAST[0] || high < LEAST[1] {
            return true;
        }
        let apart = |a: i32, long: i32, b: i32, longs: i32| (b - (a + long)).max(a - (b + longs));
        let across = apart(nx, nwide, x, wide);
        let down = apart(ny, nhigh, y, high);
        across.max(down) <= NEAR && across.min(down) < 0
    }

    /// The field the focus is in, and where it is: the pill's place.
    pub fn focused(&self) -> Option<[i32; 4]> {
        [Some(&self.password), self.name.as_ref()]
            .into_iter()
            .flatten()
            .find(|field| field.is(FOCUSED))
            .map(|field| field.place)
    }
}

fn whole(value: &Value) -> Option<i32> {
    // D-Bus's signed numbers come as their four bytes.
    value.number().map(|n| n as u32 as i32)
}

fn first(said: &Said) -> Option<&Value> {
    said.as_ref()?.first()
}

fn property(path: &str, interface: &str, name: &str) -> Question {
    question(path, PROPERTIES, "Get", Values::default().text(interface).text(name))
}

fn matching(path: &str, kinds: &[u64]) -> Question {
    let mut roles = [0; 4];
    kinds.iter().for_each(|kind| roles[(kind / 32) as usize] |= 1 << (kind % 32));
    let showing = [SHOWING as u32, 0];
    question(path, MATCHES, "GetMatches", Values::default().matching(showing, roles, 0))
}

fn address(path: &str) -> Question {
    question(path, DOCUMENT, "GetAttributeValue", Values::default().text("DocURL"))
}

/// Objects of the browser's own in a list, or None where one is not.
fn objects(browser: &Browser, said: &Said) -> Option<Vec<String>> {
    first(said)?.items().iter().map(|one| browser.own(one)).collect()
}

/// What a window shows: the document of its tab, and that one's address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    window: String,
    pub document: String,
    pub address: String,
}

/// What is on show in the browser's windows of this title: one, or as many as
/// have it. This is a question to a few objects, whatever the page is.
pub fn tabs(browser: &Browser, title: &str, by: Instant) -> Option<Vec<Tab>> {
    let none = Values::default;
    let root = browser.root()?;
    let windows = browser.ask(&[question(&root, OBJECT, "GetChildren", none())], by)?;
    let windows = objects(browser, &windows[0])?;
    let names: Vec<Question> = windows.iter().map(|w| property(w, OBJECT, "Name")).collect();
    let names = browser.ask(&names, by)?;
    let mut shown = Vec::new();
    for (window, name) in windows.into_iter().zip(&names) {
        if first(name).and_then(Value::text) != Some(title) {
            continue;
        }
        let related = browser.ask(&[question(&window, OBJECT, "GetRelationSet", none())], by)?;
        let document = first(&related[0]).into_iter().flat_map(Value::items).find_map(|one| {
            let [Value::Number(SHOWS), to] = one.items() else { return None };
            browser.own(to.items().first()?)
        });
        let Some(document) = document else { continue };
        let at = browser.ask(&[address(&document)], by)?;
        if let Some(address) = first(&at[0]).and_then(Value::text) {
            shown.push(Tab { window, document, address: address.to_string() });
        }
    }
    Some(shown)
}

/// The one sign-in in a tab, and the addresses of the documents it is in, or
/// None where there is not one, or not one alone. This goes through the page.
pub fn find(browser: &Browser, tab: &Tab, by: Instant) -> Option<(SignIn, Vec<String>)> {
    let there = browser.ask(&[matching(&tab.document, &[PASSWORD])], by)?;
    let [password] = <[String; 1]>::try_from(objects(browser, &there[0])?).ok()?;
    let (within, documents) = around(browser, &password, &tab.window, by)?;
    if documents.last() != Some(&tab.document) {
        return None;
    }
    let both = browser.ask(&[matching(documents.first()?, &[PASSWORD, ENTRY])], by)?;
    let both = objects(browser, &both[0])?;
    let at = both.iter().position(|field| *field == password)?;
    let name = at.checked_sub(1).map(|before| both[before].clone());

    let pages: Vec<Question> = documents.iter().map(|d| address(d)).collect();
    let pages = browser.ask(&pages, by)?;
    let pages: Option<Vec<String>> =
        pages.iter().map(|at| first(at)?.text().map(str::to_string)).collect();
    Some((SignIn { password, name, within, documents }, pages?))
}

/// Everything `field` is in, out to `window`, and those that are documents.
fn around(
    browser: &Browser,
    field: &str,
    window: &str,
    by: Instant,
) -> Option<(Vec<String>, Vec<String>)> {
    let (mut within, mut documents) = (Vec::new(), Vec::new());
    let mut at = field.to_string();
    while at != window {
        if within.len() == DEEPEST {
            return None;
        }
        let said = browser.ask(&[property(&at, OBJECT, "Parent")], by)?;
        at = browser.own(first(&said[0])?)?;
        let kind = browser.ask(&[question(&at, OBJECT, "GetRole", Values::default())], by)?;
        let kind = first(&kind[0])?.number()?;
        if DOCUMENTS.contains(&kind) {
            documents.push(at.clone());
        }
        // A window is where it ends, and there is one of them.
        if (kind == WINDOW) != (at == window) {
            return None;
        }
        within.push(at.clone());
    }
    Some((within, documents))
}

/// Everything that is judged about a sign-in, asked in one message. What takes
/// the browser longest comes first in it, so that what matters most is said
/// last: the pages' addresses, and then the fields themselves.
pub fn breath(browser: &Browser, signin: &SignIn, leave: Leave, by: Instant) -> Option<Seen> {
    let mut ask = Vec::new();
    if !leave.page {
        ask.push(matching(signin.tab(), &[PASSWORD]));
        ask.push(property(&signin.password, OBJECT, "Parent"));
        let (_, inside) = signin.within.split_last()?;
        ask.extend(inside.iter().map(|at| property(at, OBJECT, "Parent")));
    }
    let page = ask.len();
    ask.push(property(signin.window(), OBJECT, "Name"));
    ask.push(extents(signin.window()));
    ask.extend(signin.documents.iter().map(|at| address(at)));
    let fields = ask.len();
    if let Some(name) = &signin.name {
        about(&mut ask, name);
        let most = Values::default().int(0).int(LONGEST_NAME);
        ask.push(question(name, TEXT, "GetText", most));
    }
    about(&mut ask, &signin.password);

    let said = browser.ask(&ask, by)?;
    let text = |said: &Said| first(said)?.text().map(str::to_string);
    let mut seen = Seen { title: text(&said[page])?, ..Seen::default() };
    if let Some((others, within)) = said[..page].split_first() {
        seen.others = objects(browser, others)?;
        seen.within = within.iter().map(|at| browser.own(first(at)?)).collect::<Option<_>>()?;
    }
    let window = four(&said[page + 1])?;
    seen.pages = said[page + 2..fields].iter().map(text).collect::<Option<_>>()?;
    let mut fields = &said[fields..];
    if signin.name.is_some() {
        seen.name = Some(field(&fields[..ABOUT], window)?);
        seen.named = text(&fields[ABOUT])?;
        fields = &fields[ABOUT + 1..];
    }
    seen.password = field(fields, window)?;
    Some(seen)
}

/// How many questions there are about a field.
const ABOUT: usize = 4;

fn extents(path: &str) -> Question {
    let of_the_window = Values::default().number(1);
    question(path, PLACE, "GetExtents", of_the_window)
}

fn about(ask: &mut Vec<Question>, path: &str) {
    ask.push(property(path, TEXT, "CharacterCount"));
    ask.push(extents(path));
    ask.push(question(path, OBJECT, "GetState", Values::default()));
    ask.push(question(path, OBJECT, "GetRole", Values::default()));
}

fn four(place: &Said) -> Option<[i32; 4]> {
    let four: Vec<i32> = first(place)?.items().iter().map(whole).collect::<Option<_>>()?;
    four.try_into().ok()
}

/// Where something is in `window` as the window is drawn, and how large.
///
/// A browser counts from the corner of what it draws on, and that begins
/// before its window does: a tiled one keeps 20 to each side for the pointer
/// to resize it by, and a floating one has its shadow there. The window says
/// where it begins itself, by the same count. Where it does not yet, nothing
/// in it has a place.
fn drawn([x, y, wide, high]: [i32; 4], window: [i32; 4]) -> [i32; 4] {
    if window[2] < 1 || window[3] < 1 {
        return [0; 4];
    }
    [x - window[0], y - window[1], wide, high]
}

fn field(said: &[Said], window: [i32; 4]) -> Option<Field> {
    let [long, place, states, kind] = said else { return None };
    let [low, high] = first(states)?.items() else { return None };
    Some(Field {
        kind: first(kind)?.number()?,
        states: low.number()? | high.number()? << 32,
        place: drawn(four(place)?, window),
        long: whole(first(long)?)?,
    })
}

/// How many characters a field holds.
pub fn long(browser: &Browser, path: &str, by: Instant) -> Option<i32> {
    whole(first(&browser.ask(&[property(path, TEXT, "CharacterCount")], by)?[0])?)
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;

    use super::*;
    use crate::browser::Kind;

    const TITLE: &str = "Sign in — Mozilla Firefox";
    const PRIVATE: &str = "Sign in — Mozilla Firefox Private Browsing";

    fn field(kind: u64, place: [i32; 4]) -> Field {
        Field { kind, states: EDITABLE | ENABLED | SHOWING | VISIBLE, place, long: 0 }
    }

    /// A sign-in with everything as it has to be: what was seen, what it was
    /// made for, and the window in front.
    fn as_it_should_be() -> (Seen, Made, Front) {
        let names = |all: &[&str]| all.iter().map(|one| (*one).to_string()).collect::<Vec<_>>();
        let within = names(&["/form", "/document", "/frame", "/window"]);
        let pages = names(&["https://bank.test/login"]);
        let mut password = field(PASSWORD, [100, 260, 300, 30]);
        password.states |= FOCUSED;
        let seen = Seen {
            password,
            name: Some(field(ENTRY, [100, 200, 300, 30])),
            named: String::new(),
            pages: pages.clone(),
            title: TITLE.into(),
            within: within.clone(),
            others: names(&["/password"]),
        };
        let signin = SignIn {
            password: "/password".into(),
            name: Some("/name".into()),
            within,
            documents: names(&["/document"]),
        };
        let mut front = Front::default();
        front.address = "0x55d0c0ffee00".into();
        front.pid = 4242;
        front.title = TITLE.into();
        (seen, Made { signin, pages, window: front.address.clone() }, front)
    }

    fn browser() -> Browser {
        let (stream, _) = UnixStream::pair().unwrap();
        let life = std::fs::File::open("/dev/null").unwrap().into();
        Browser::new(1, Kind::Firefox, 4242, life, stream).unwrap()
    }

    /// One thing at a time that is not as it has to be, and what is said of
    /// it: with nothing left out, with the page not gone through, and with
    /// the focus not asked for. Whatever else guards the same thing, this one
    /// check is there.
    #[test]
    fn each_thing_that_has_to_be_so_is_judged_on_its_own() {
        type How = fn(&mut Seen, &mut Front);
        let all = |wrong| [Some(wrong); 3];
        let cases: [(&str, How, [Option<Wrong>; 3]); 34] = [
            ("nothing", |_, _| (), [None; 3]),
            ("another window", |_, f| f.address = "0x1".into(), all(Wrong::Window)),
            ("another process", |_, f| f.pid = 4243, all(Wrong::Window)),
            ("another title in front", |_, f| f.title.insert(0, 'a'), all(Wrong::Elsewhere)),
            ("another of the field's", |s, _| s.title.insert(0, 'a'), all(Wrong::Elsewhere)),
            (
                "a private window",
                |s, f| (s.title, f.title) = (PRIVATE.into(), PRIVATE.into()),
                all(Wrong::Private),
            ),
            ("another address", |s, _| s.pages[0].push('/'), all(Wrong::Page)),
            ("a page more", |s, _| s.pages.push("https://bank.test/".into()), all(Wrong::Page)),
            ("a page fewer", |s, _| s.pages.clear(), all(Wrong::Page)),
            (
                "in something else",
                |s, _| s.within[0] = "/other".into(),
                [Some(Wrong::Moved), None, Some(Wrong::Moved)],
            ),
            (
                "one more around it",
                |s, _| s.within.insert(0, "/other".into()),
                [Some(Wrong::Moved), None, Some(Wrong::Moved)],
            ),
            (
                "two password fields",
                |s, _| s.others.push("/second".into()),
                [Some(Wrong::Others), None, Some(Wrong::Others)],
            ),
            (
                "another password field",
                |s, _| s.others = vec!["/second".into()],
                [Some(Wrong::Others), None, Some(Wrong::Others)],
            ),
            (
                "no password field on show",
                |s, _| s.others.clear(),
                [Some(Wrong::Others), None, Some(Wrong::Others)],
            ),
            ("no password field", |s, _| s.password.kind = ENTRY, all(Wrong::Kind)),
            ("a name of a kind", |s, _| name(s).kind = PASSWORD, all(Wrong::Kind)),
            ("not showing", |s, _| s.password.states &= !SHOWING, all(Wrong::Shut)),
            ("not on show", |s, _| s.password.states &= !VISIBLE, all(Wrong::Shut)),
            ("not to be changed", |s, _| s.password.states &= !EDITABLE, all(Wrong::Shut)),
            ("out of use", |s, _| s.password.states &= !ENABLED, all(Wrong::Shut)),
            ("read only", |s, _| s.password.states |= READ_ONLY, all(Wrong::Shut)),
            ("a name not showing", |s, _| name(s).states &= !SHOWING, all(Wrong::Shut)),
            ("a name not on show", |s, _| name(s).states &= !VISIBLE, all(Wrong::Shut)),
            ("a name not to be changed", |s, _| name(s).states &= !EDITABLE, all(Wrong::Shut)),
            ("a name out of use", |s, _| name(s).states &= !ENABLED, all(Wrong::Shut)),
            ("a name read only", |s, _| name(s).states |= READ_ONLY, all(Wrong::Shut)),
            ("too narrow", |s, _| s.password.place[2] = 39, all(Wrong::Small)),
            ("too low", |s, _| s.password.place[3] = 11, all(Wrong::Small)),
            ("just wide enough", |s, _| s.password.place = [0, 0, 40, 12], [None; 3]),
            ("something in it", |s, _| s.password.long = 1, all(Wrong::Full)),
            ("a name there already", |s, _| name(s).long = 9, [None; 3]),
            (
                "the focus elsewhere",
                |s, _| s.password.states &= !FOCUSED,
                [Some(Wrong::Focus), Some(Wrong::Focus), None],
            ),
            (
                "the focus in the name",
                |s, _| (s.password.states, name(s).states) = (name(s).states, s.password.states),
                [None; 3],
            ),
            ("no field for a name", |s, _| s.name = None, [None; 3]),
        ];
        let leaves =
            [NOTHING, Leave { focus: false, page: true }, Leave { focus: true, page: false }];
        let browser = browser();
        for (what, how, wants) in cases {
            for (leave, want) in leaves.into_iter().zip(wants) {
                let (mut seen, made, mut front) = as_it_should_be();
                how(&mut seen, &mut front);
                assert_eq!(
                    seen.wrong(&made, &browser, Some(&front), leave),
                    want,
                    "{what} {leave:?}"
                );
                assert_eq!(seen.wrong(&made, &browser, None, leave), Some(Wrong::Front), "{what}");
            }
        }
    }

    fn name(seen: &mut Seen) -> &mut Field {
        seen.name.as_mut().unwrap()
    }
}
