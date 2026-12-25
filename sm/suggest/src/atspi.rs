//! The address of the document in a window, as its browser says it over the
//! accessibility bus: AT-SPI, which a screen reader asks the same of.
//!
//! ASKED WHERE ACCESSIBILITY IS ON, AND NEVER TURNED ON FOR THIS. A browser
//! with it on works out its whole page a second time for whoever may ask, and
//! every program on that bus can read it, so this only listens where
//! something else has it on already: no call here starts a service, and none
//! writes the switch.
//!
//! WHOSE WINDOWS THEY ARE is sure: the bus names, for each program on it, the
//! process at the other end of its connection, which the kernel told it, and a
//! program's windows are taken only where that is the process of the window in
//! front.
//!
//! WHICH OF THEM IS IN FRONT IS NOT. Nothing on the bus is the compositor's
//! name for a window, and none of a browser's has the focus once a list is up
//! over it. So the answer is sure where every window the browser has is on one
//! site, and otherwise they are told apart by their titles, which pages write
//! and can change between the compositor's word and this one's. Chromium calls
//! a window something longer here than its title, with `(Incognito)` or
//! `Audio playing` in it, so the one in front can be missing among those of
//! its very title: every window whose name begins as the title does could be
//! it, and they have to be on one site between them.

use std::path::PathBuf;
use std::time::Instant;

use crate::dbus::{Bus, Value};
use crate::title;
use crate::uri::{Page, Where};

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const DOCUMENT: &str = "org.a11y.atspi.Document";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// AT-SPI's number for the relation of a window to the document it shows.
const EMBEDS: u64 = 13;
/// The most programs, windows and documents that are looked at.
const MOST: usize = 64;

/// A bus name and an object on it.
type Object = (String, String);

/// Where this session's bus is.
pub fn session_bus() -> Option<String> {
    if let Ok(address) = std::env::var("DBUS_SESSION_BUS_ADDRESS")
        && !address.is_empty()
    {
        return Some(address);
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_absolute())?;
    Some(format!("unix:path={}", dir.join("bus").to_str()?))
}

/// What a browser says of the window in front.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub at: Where,
    /// Whether it is told without a title: every window it has is on the site.
    pub sure: bool,
    /// Whether it calls the window what the compositor does. Chromium calls a
    /// private one that and more.
    pub plain: bool,
}

/// A window's name, and the page of each document in it, None for one that is
/// on no site.
struct Shown {
    name: String,
    pages: Vec<Option<Page>>,
}

/// Where the window titled `title` of process `pid` is, by `by`, or None where
/// that process says nothing there, or nothing of a window it could be.
pub fn heard(session: &str, pid: u32, title: &str, by: Instant) -> Option<Heard> {
    let address = Bus::open(session, by)
        .ok()?
        .call("org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress", &[])
        .ok()?
        .first()?
        .text()?
        .to_string();
    let mut bus = Bus::open(&address, by).ok()?;

    let root =
        ("org.a11y.atspi.Registry".to_string(), "/org/a11y/atspi/accessible/root".to_string());
    let mut windows: Vec<Shown> = Vec::new();
    for program in children(&mut bus, &root)? {
        if process(&mut bus, &program.0) != Some(pid) {
            continue;
        }
        for window in children(&mut bus, &program)? {
            let name = name(&mut bus, &window)?;
            let mut pages = Vec::new();
            for document in embedded(&mut bus, &window)? {
                // A document another program holds is not this window's word.
                if document.0 != program.0 {
                    return None;
                }
                pages.push(address_of(&mut bus, &document)?);
            }
            windows.push(Shown { name, pages });
        }
    }
    among(&windows, title)
}

/// Where the window titled `title` is, of all that the browser has.
fn among(windows: &[Shown], title: &str) -> Option<Heard> {
    // One with no document yet, or none ever, is on no known site.
    let whole = |windows: &[&Shown]| windows.iter().all(|w| !w.pages.is_empty());
    let pages = |windows: &[&Shown]| {
        Where::among(windows.iter().flat_map(|w| w.pages.iter().cloned()).collect())
    };
    let all: Vec<&Shown> = windows.iter().collect();
    let sure = whole(&all) && matches!(pages(&all), Where::On(_));

    let own = title::of_page(title).unwrap_or(title);
    let like: Vec<&Shown> = windows.iter().filter(|w| w.name.starts_with(own)).collect();
    let plain = !like.is_empty() && like.iter().all(|w| w.name == title);
    // Its title can have changed since: no matter, where all are on one site.
    let could_be = if like.is_empty() && sure { all } else { like };
    if could_be.is_empty() || !whole(&could_be) {
        return None;
    }
    Some(Heard { at: pages(&could_be), sure, plain })
}

/// The objects a list names, or None for more than are looked at: the one
/// asked about could be among the rest.
fn objects(list: &Value) -> Option<Vec<Object>> {
    if list.items().len() > MOST {
        return None;
    }
    list.items()
        .iter()
        .map(|o| match o.items() {
            [Value::Text(name), Value::Text(path)] => Some((name.clone(), path.clone())),
            _ => None,
        })
        .collect()
}

fn children(bus: &mut Bus, of: &Object) -> Option<Vec<Object>> {
    let answer = bus.call(&of.0, &of.1, ACCESSIBLE, "GetChildren", &[]).ok()?;
    objects(answer.first()?)
}

/// The process at the other end of a name's connection, as the bus has it.
fn process(bus: &mut Bus, name: &str) -> Option<u32> {
    let answer = bus
        .call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetConnectionUnixProcessID",
            &[name],
        )
        .ok()?;
    u32::try_from(answer.first()?.number()?).ok()
}

fn name(bus: &mut Bus, of: &Object) -> Option<String> {
    let answer = bus.call(&of.0, &of.1, PROPERTIES, "Get", &[ACCESSIBLE, "Name"]).ok()?;
    Some(answer.first()?.text()?.to_string())
}

fn embedded(bus: &mut Bus, window: &Object) -> Option<Vec<Object>> {
    let answer = bus.call(&window.0, &window.1, ACCESSIBLE, "GetRelationSet", &[]).ok()?;
    let mut documents = Vec::new();
    for relation in answer.first()?.items() {
        if let [Value::Number(EMBEDS), list] = relation.items() {
            documents.extend(objects(list)?);
        }
    }
    (documents.len() <= MOST).then_some(documents)
}

/// The page a document is at, inside: None for one on no site. Firefox calls
/// its address `DocURL`, Chromium `URI`.
fn address_of(bus: &mut Bus, document: &Object) -> Option<Option<Page>> {
    let answer = bus.call(&document.0, &document.1, DOCUMENT, "GetAttributes", &[]).ok()?;
    let said = answer.first()?.items().iter().find_map(|pair| match pair.items() {
        [Value::Text(key), Value::Text(value)] if key == "DocURL" || key == "URI" => {
            Some(value.clone())
        }
        _ => None,
    })?;
    Some(Page::at(&said))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Made, Say, Told};
    use std::time::Duration;

    const BUS: &str = "org.freedesktop.DBus";
    const DBUS: &str = "/org/freedesktop/DBus";
    const REGISTRY: &str = "org.a11y.atspi.Registry";
    const ROOT: &str = "/org/a11y/atspi/accessible/root";
    const TITLE: &str = "Sign in \u{2014} Mozilla Firefox";

    /// Two programs on the bus, the second the window's, with a window for
    /// each of `windows`: its title, and the address of its document.
    fn table(windows: &[(&'static str, &'static str)]) -> Vec<Told> {
        const PATHS: [(&str, &str); 3] = [("/w/0", "/d/0"), ("/w/1", "/d/1"), ("/w/2", "/d/2")];
        let mut table = vec![
            Told("org.a11y.Bus", "/org/a11y/bus", "GetAddress", "", Say::Here),
            Told(
                REGISTRY,
                ROOT,
                "GetChildren",
                "",
                Say::Objects(vec![(":1.7", ROOT), (":1.8", ROOT)]),
            ),
            Told(BUS, DBUS, "GetConnectionUnixProcessID", ":1.7", Say::Number(7)),
            Told(BUS, DBUS, "GetConnectionUnixProcessID", ":1.8", Say::Number(42)),
            // The other program has a window of the same title on another
            // site, and it is not looked at.
            Told(":1.7", ROOT, "GetChildren", "", Say::Objects(vec![(":1.7", "/w/0")])),
            Told(":1.7", "/w/0", "Get", "", Say::Property(TITLE)),
            Told(
                ":1.7",
                "/w/0",
                "GetRelationSet",
                "",
                Say::Relations(vec![(13, vec![(":1.7", "/d/0")])]),
            ),
            Told(
                ":1.7",
                "/d/0",
                "GetAttributes",
                "",
                Say::Pairs(vec![("DocURL", "https://other.example/")]),
            ),
        ];
        let paths = &PATHS[..windows.len()];
        table.push(Told(
            ":1.8",
            ROOT,
            "GetChildren",
            "",
            Say::Objects(paths.iter().map(|p| (":1.8", p.0)).collect()),
        ));
        for ((window, document), (title, address)) in paths.iter().zip(windows) {
            table.push(Told(":1.8", window, "Get", "", Say::Property(title)));
            table.push(Told(
                ":1.8",
                window,
                "GetRelationSet",
                "",
                Say::Relations(vec![(2, vec![(":1.8", "/label")]), (13, vec![(":1.8", document)])]),
            ));
            table.push(Told(
                ":1.8",
                document,
                "GetAttributes",
                "",
                Say::Pairs(vec![("DocType", "html"), ("DocURL", address)]),
            ));
        }
        table
    }

    fn said(table: Vec<Told>, title: &str) -> Option<Heard> {
        let made = Made::new();
        let bus = made.bus(table);
        heard(&bus, 42, title, Instant::now() + Duration::from_secs(5))
    }

    /// The one site it is on, where there is one.
    fn site(table: Vec<Told>) -> Option<String> {
        match said(table, TITLE)?.at {
            Where::On(pages) => Some(pages[0].site()),
            Where::NoOneSite => None,
        }
    }

    /// Where the window titled `title` is, by windows of these names, each on
    /// `https://<site>/`, or on none, or without a document: the site or `?`,
    /// and whether that is sure and the name plain.
    fn by(title: &str, windows: &[(&str, &[&str])]) -> Option<(String, bool, bool)> {
        let shown: Vec<Shown> = windows
            .iter()
            .map(|(name, sites)| Shown {
                name: (*name).to_string(),
                pages: sites.iter().map(|s| Page::at(&format!("https://{s}/"))).collect(),
            })
            .collect();
        among(&shown, title).map(|heard| {
            let site = match &heard.at {
                Where::On(pages) => pages[0].site(),
                Where::NoOneSite => "?".to_string(),
            };
            (site, heard.sure, heard.plain)
        })
    }

    #[test]
    fn the_document_of_the_window_with_the_title() {
        let one = table(&[
            ("Other \u{2014} Mozilla Firefox", "https://b.example/"),
            (TITLE, "https://site.example/a?b"),
        ]);
        let heard = said(one, TITLE).expect("heard");
        assert_eq!((heard.sure, heard.plain), (false, true));
        assert_eq!(heard.at, Where::among(vec![Page::at("https://site.example/a?b")]));
        assert_eq!(site(table(&[])), None);
    }

    #[test]
    fn sure_where_no_title_is_needed() {
        const BANK: &str = "Bank \u{2014} Mozilla Firefox";
        let bank = "bank.example";
        // Its one window, whatever that is called by now, and two on one site.
        assert_eq!(by(BANK, &[(BANK, &[bank])]), Some((bank.into(), true, true)));
        assert_eq!(by(BANK, &[("Another", &[bank])]), Some((bank.into(), true, false)));
        assert_eq!(by(BANK, &[(BANK, &[bank]), ("B", &[bank])]), Some((bank.into(), true, true)));
        // One on another site, on none, or with no document, could be the one
        // in front under another title a moment ago.
        for other in [&["evil.example"][..], &[""], &[], &[bank, "evil.example"]] {
            assert_eq!(
                by(BANK, &[(BANK, &[bank]), ("Another", other)]),
                Some((bank.into(), false, true)),
                "{other:?}"
            );
            assert_eq!(by(BANK, &[("B", &[bank]), ("Another", other)]), None, "{other:?}");
        }
        assert_eq!(by(BANK, &[]), None);
    }

    #[test]
    fn a_window_called_more_than_its_title() {
        const BANK: &str = "Bank - Chromium";
        let (bank, evil) = ("bank.example", "evil.example");
        // Chromium's private window, alone and beside one of its title: the
        // person is in one of the two, and nothing says which.
        for named in ["Bank - Chromium (Incognito)", "Bank - Audio playing - Chromium"] {
            assert_eq!(by(BANK, &[(named, &[bank])]), Some((bank.into(), true, false)));
            assert_eq!(
                by(BANK, &[(named, &[bank]), (BANK, &[bank]), ("B", &[evil])]),
                Some((bank.into(), false, false))
            );
            let both = [(BANK, &[bank][..]), (named, &[evil])];
            assert_eq!(by(BANK, &both), Some(("?".into(), false, false)), "{named}");
        }
    }

    #[test]
    fn a_page_on_no_site_is_said_to_be_on_none() {
        assert_eq!(by(TITLE, &[(TITLE, &[""])]), Some(("?".into(), false, true)));
        assert_eq!(by(TITLE, &[(TITLE, &["a.example", "b.example"])]).expect("said").0, "?");
        // One with no document says nothing of where it is.
        assert_eq!(by(TITLE, &[(TITLE, &[])]), None);
        assert_eq!(by(TITLE, &[(TITLE, &["a.example"]), (TITLE, &[])]), None);
        let blank = said(table(&[(TITLE, "about:blank")]), TITLE).expect("heard");
        assert_eq!(blank, Heard { at: Where::NoOneSite, sure: false, plain: true });
    }

    #[test]
    fn more_than_are_looked_at_is_nothing_said() {
        let many = |n: usize| {
            let mut said = table(&[(TITLE, "https://site.example/")]);
            said.retain(|t| (t.0, t.2) != (REGISTRY, "GetChildren"));
            // The one that is the window's is among them all the same.
            let mut programs = vec![(":1.7", ROOT); n - 1];
            programs.push((":1.8", ROOT));
            said.push(Told(REGISTRY, ROOT, "GetChildren", "", Say::Objects(programs)));
            site(said)
        };
        assert_eq!(many(MOST).as_deref(), Some("site.example"));
        assert_eq!(many(MOST + 1), None);
    }

    #[test]
    fn two_windows_of_one_title() {
        let same = [(TITLE, "https://site.example/a"), (TITLE, "https://site.example/b")];
        assert_eq!(site(table(&same)).as_deref(), Some("site.example"));
        for other in ["https://evil.example/a", "http://site.example/a", "about:blank"] {
            assert_eq!(
                site(table(&[(TITLE, "https://site.example/a"), (TITLE, other)])),
                None,
                "{other}"
            );
            assert_eq!(
                site(table(&[(TITLE, other), (TITLE, "https://site.example/a")])),
                None,
                "{other}"
            );
        }
    }

    #[test]
    fn chromiums_word_for_the_address() {
        let mut said = table(&[(TITLE, "")]);
        said.retain(|t| (t.0, t.2) != (":1.8", "GetAttributes"));
        said.push(Told(
            ":1.8",
            "/d/0",
            "GetAttributes",
            "",
            Say::Pairs(vec![("URI", "https://site.example/")]),
        ));
        assert_eq!(site(said).as_deref(), Some("site.example"));
    }

    #[test]
    fn a_document_another_program_holds_is_no_word_of_this_ones() {
        let mut said = table(&[(TITLE, "https://site.example/")]);
        said.retain(|t| (t.0, t.2) != (":1.8", "GetRelationSet"));
        said.push(Told(
            ":1.8",
            "/w/0",
            "GetRelationSet",
            "",
            Say::Relations(vec![(13, vec![(":1.7", "/d/0")])]),
        ));
        assert_eq!(site(said), None);
    }

    #[test]
    fn an_answer_another_program_sends_is_passed_over() {
        // The other program sends its own first: that this window's process is
        // at its connection, and that its document is at another address.
        let mut said = table(&[(TITLE, "https://site.example/")]);
        for told in &mut said {
            let theirs = match (told.0, told.2, told.3) {
                (BUS, _, ":1.7") => Say::Number(42),
                (":1.8", "GetAttributes", _) => {
                    Say::Pairs(vec![("DocURL", "https://evil.example/")])
                }
                _ => continue,
            };
            told.4 = Say::After(Box::new(theirs), Box::new(told.4.clone()));
        }
        assert_eq!(site(said).as_deref(), Some("site.example"));
    }

    #[test]
    fn a_name_whose_process_the_bus_does_not_say_is_nobodys() {
        let mut said = table(&[(TITLE, "https://site.example/")]);
        said.retain(|t| t.3 != ":1.8");
        assert_eq!(site(said), None);
    }

    #[test]
    fn accessibility_off_or_no_bus_at_all_says_nothing() {
        // The bus is there and nothing keeps a list on it, as it stands with
        // accessibility off: the call is refused rather than starting one.
        assert_eq!(
            site(vec![Told("org.a11y.Bus", "/org/a11y/bus", "GetAddress", "", Say::Here)]),
            None
        );
        assert_eq!(site(vec![]), None);
        let by = Instant::now() + Duration::from_secs(5);
        for address in ["", "unix:path=/no/such/socket", "tcp:host=localhost,port=1"] {
            assert_eq!(heard(address, 42, TITLE, by), None, "{address}");
        }
    }

    #[test]
    fn a_program_that_does_not_answer_is_not_waited_for() {
        let mut said = table(&[(TITLE, "https://site.example/")]);
        said.retain(|t| (t.0, t.2) != (":1.8", "Get"));
        said.push(Told(":1.8", "/w/0", "Get", "", Say::Silence));
        let made = Made::new();
        let bus = made.bus(said);
        let began = Instant::now();
        assert_eq!(heard(&bus, 42, TITLE, began + Duration::from_millis(300)), None);
        assert!(began.elapsed() < Duration::from_secs(2), "{:?}", began.elapsed());
    }
}
