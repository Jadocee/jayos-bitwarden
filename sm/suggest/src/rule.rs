//! What is asked, what is answered, and the order of the sources
//! (lib.rs says why it is this one).

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::program::{self, Program};
use crate::suffix::Suffixes;
use crate::uri::{How, Matcher, Near, Page, Where};
use crate::{atspi, firefox, title};

/// The most items that are suggested: a site with more has every other one
/// below, in the list they are in anyway.
const MOST: usize = 20;
/// The shortest name of a site that is looked for in a title as a word: `x`
/// and `hey` are words of any title.
const SHORTEST_NAME: usize = 4;

#[derive(Debug, Deserialize)]
pub struct Ask {
    pub window: Window,
    #[serde(default)]
    pub items: Vec<Item>,
    /// The item last copied for each key a former answer's `learn` gave.
    #[serde(default)]
    pub learned: HashMap<String, String>,
}

/// The window in front, as the compositor has it.
#[derive(Debug, Default, Deserialize)]
pub struct Window {
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub title: String,
}

#[derive(Debug, Deserialize)]
pub struct Item {
    pub id: String,
    #[serde(default)]
    pub uris: Vec<Address>,
}

#[derive(Debug, Deserialize)]
pub struct Address {
    #[serde(default)]
    pub uri: Option<String>,
    /// Bitwarden's number for the way it is matched, or none for the default.
    #[serde(default, rename = "match")]
    pub how: Option<i64>,
}

/// What the window is of.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub enum For {
    #[default]
    #[serde(rename = "")]
    Nothing,
    #[serde(rename = "site")]
    Site,
    #[serde(rename = "app")]
    App,
}

/// Where that is known from, the best first.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Source {
    #[default]
    #[serde(rename = "")]
    None,
    #[serde(rename = "accessibility")]
    Accessibility,
    #[serde(rename = "browser")]
    Browser,
    #[serde(rename = "title")]
    Title,
    #[serde(rename = "program")]
    Program,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Why {
    /// An address of the item's is this site's.
    #[serde(rename = "address")]
    Address,
    /// Copied here the last time, and nothing in the item says it is not for
    /// this.
    #[serde(rename = "copied")]
    Copied,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Suggested {
    pub id: String,
    pub why: Why,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Answer {
    #[serde(rename = "for")]
    pub of: For,
    /// The site's host in its ASCII form, or the program's name.
    pub name: String,
    pub source: Source,
    /// Whether the source can be trusted enough for a row to be left chosen.
    pub sure: bool,
    /// The site was reached over `http`, so that what is typed into it can be
    /// read on the way.
    pub insecure: bool,
    /// A site the title names, that an item is for, where the tab is on
    /// another that none is.
    #[serde(rename = "titleNames")]
    pub title_names: String,
    pub items: Vec<Suggested>,
    /// What a copy made now is to be remembered under, or nothing where it
    /// is not to be.
    pub learn: String,
}

/// The machine as this looks at it: each part another in a test.
pub struct Machine<'a> {
    pub proc: &'a Path,
    pub suffixes: Suffixes,
    /// The lists of domains Bitwarden holds equal.
    pub equal: Vec<Vec<String>>,
    /// The session's bus, or None to ask nothing of accessibility.
    pub session: Option<String>,
    pub by: Instant,
}

pub fn answer(ask: &Ask, machine: &Machine) -> Answer {
    match program::of(machine.proc, ask.window.pid) {
        Some(Program::Browser) => for_site(ask, machine),
        Some(Program::App { key, name }) => for_app(ask, key, name),
        None => Answer::default(),
    }
}

/// A program's own: the item copied here the last time, where it still is.
fn for_app(ask: &Ask, key: String, name: String) -> Answer {
    let items = learned(ask, &key)
        .map(|item| Suggested { id: item.id.clone(), why: Why::Copied })
        .into_iter()
        .collect();
    Answer {
        of: For::App,
        name,
        source: Source::Program,
        sure: true,
        items,
        learn: key,
        ..Answer::default()
    }
}

fn learned<'a>(ask: &'a Ask, key: &str) -> Option<&'a Item> {
    let id = ask.learned.get(key)?;
    ask.items.iter().find(|item| item.id == *id)
}

fn for_site(ask: &Ask, machine: &Machine) -> Answer {
    let window = &ask.window;
    let page_title = title::of_page(&window.title);

    let heard = machine
        .session
        .as_deref()
        .and_then(|bus| atspi::heard(bus, window.pid, &window.title, machine.by));
    let (at, source, sure, plain) = match heard {
        Some(said) => (Some(said.at), Source::Accessibility, said.sure, said.plain),
        // Its files are asked of a window that is not private alone: a private
        // one's pages are not in them, so one of that title there is another.
        None => {
            let at = page_title.and_then(|own| firefox::asked(machine.proc, window.pid, own));
            (at, Source::Browser, false, true)
        }
    };
    let pages = match at {
        Some(Where::On(pages)) => pages,
        // A page that has its title and is on another site is one that can
        // have taken it, and its title says no more than that page would.
        Some(Where::NoOneSite) => return Answer::default(),
        None => return by_title(ask, machine),
    };
    let page = &pages[0];

    let items = belonging(ask, machine, &pages);
    let site = page.site();
    let key = format!("site:{site}");
    let title_names =
        if items.is_empty() { named_instead(ask, machine, page) } else { String::new() };
    let mut answer = Answer {
        of: For::Site,
        name: site,
        source,
        sure,
        insecure: page.open_to_reading(),
        title_names,
        items,
        // Nothing is remembered of a private window, nor of one that may be.
        learn: if page_title.is_some() && plain { key.clone() } else { String::new() },
    };
    put_learned_first(ask, &key, &mut answer);
    answer
}

/// The items whose addresses are the tab's, its very host's before the rest of
/// its site's, and otherwise in the order they came.
fn belonging(ask: &Ask, machine: &Machine, pages: &[Page]) -> Vec<Suggested> {
    let matcher = Matcher::new(pages, &machine.suffixes, &machine.equal);
    let mut found: Vec<(Near, &Item)> = ask
        .items
        .iter()
        .filter_map(|item| {
            let near = item
                .uris
                .iter()
                .filter_map(|a| matcher.near(a.uri.as_deref()?, How::of(a.how)))
                .max()?;
            Some((near, item))
        })
        .collect();
    found.sort_by_key(|(near, _)| std::cmp::Reverse(*near));
    found
        .into_iter()
        .take(MOST)
        .map(|(_, item)| Suggested { id: item.id.clone(), why: Why::Address })
        .collect()
}

/// The item last copied on this site, first: where its address is the site's,
/// ahead of the others whose are, and where it has no address at all, before
/// them. One saved for other sites is not this one's for having been copied
/// here, which is what a person does on a page dressed as the one they meant.
fn put_learned_first(ask: &Ask, key: &str, answer: &mut Answer) {
    let Some(item) = learned(ask, key) else { return };
    if let Some(at) = answer.items.iter().position(|s| s.id == item.id) {
        let first = answer.items.remove(at);
        answer.items.insert(0, first);
        return;
    }
    let has_address =
        item.uris.iter().any(|a| a.uri.as_deref().is_some_and(|u| !u.trim().is_empty()));
    if !has_address && !answer.insecure {
        answer.items.insert(0, Suggested { id: item.id.clone(), why: Why::Copied });
    }
}

/// The site a title says, where nothing better is known: one that an item is
/// for, and no other in the same title. Remembered nowhere.
fn by_title(ask: &Ask, machine: &Machine) -> Answer {
    let mut named: Option<(Page, Vec<Suggested>)> = None;
    for host in title::hosts(&ask.window.title, &machine.suffixes) {
        let Some(page) = Page::named(&host) else { continue };
        let items = belonging(ask, machine, std::slice::from_ref(&page));
        if items.is_empty() {
            continue;
        }
        if let Some((other, _)) = &named {
            if other.domain(&machine.suffixes) != page.domain(&machine.suffixes) {
                return Answer::default();
            }
            continue;
        }
        named = Some((page, items));
    }
    let Some((page, items)) = named else { return Answer::default() };
    Answer { of: For::Site, name: page.site(), source: Source::Title, items, ..Answer::default() }
}

/// The site a title names though its tab is on `page`, which none of the
/// vault's items is for: an address in it that an item is for, or an item's
/// site by its name, `github` of `github.com`, as a word of its own. A word
/// is enough here, and nowhere else, since nothing is suggested by it: it is
/// for saying that the page and its title do not agree.
fn named_instead(ask: &Ask, machine: &Machine, page: &Page) -> String {
    let own = page.domain(&machine.suffixes);
    for host in title::hosts(&ask.window.title, &machine.suffixes) {
        let Some(other) = Page::named(&host) else { continue };
        if other.domain(&machine.suffixes) != own
            && !belonging(ask, machine, std::slice::from_ref(&other)).is_empty()
        {
            return other.site();
        }
    }
    let shown = title::of_page(&ask.window.title).unwrap_or(&ask.window.title);
    for item in &ask.items {
        for address in &item.uris {
            // A pattern is no address, and one never to be matched is for none.
            if matches!(How::of(address.how), How::Pattern | How::Never) {
                continue;
            }
            let Some(uri) = address.uri.as_deref().map(str::trim) else { continue };
            let site = if uri.contains("://") {
                Page::at(uri)
            } else {
                Page::named(uri.split('/').next().unwrap_or(uri))
            };
            let Some(domain) = site.and_then(|p| p.domain(&machine.suffixes)) else { continue };
            let label = domain.split('.').next().unwrap_or_default();
            if label.len() >= SHORTEST_NAME
                && Some(&domain) != own.as_ref()
                && title::has_word(shown, label)
            {
                return domain;
            }
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Firefox, Made, Say, Told};
    use std::time::Duration;

    const LIST: &str = "com\norg\nexample\ntest\nuk\nco.uk\ngithub.io\n";
    const FIREFOX: &str = " \u{2014} Mozilla Firefox";

    /// An ask of the window titled `title`, over a vault of a few items.
    fn ask(title: &str) -> Ask {
        let text = serde_json::json!({
            "window": {"pid": Made::PID, "title": title},
            "items": [
                {"id": "bank", "uris": [{"uri": "https://bank.example"}]},
                {"id": "bank-www", "uris": [{"uri": null}, {"uri": "https://www.bank.example/login", "match": 0}]},
                {"id": "hub", "uris": [{"uri": "https://github.com/login", "match": null}]},
                {"id": "mail", "uris": [{"uri": "https://mail.example", "match": 5}]},
                {"id": "router", "uris": [{"uri": "http://router.test"}]},
                {"id": "nas", "uris": [{"uri": "https://www.storage.example:8443", "match": 1}]},
                {"id": "nas-www", "uris": [{"uri": "https://www.storage.example", "match": 1}]},
                {"id": "x", "uris": [{"uri": "https://x.com"}]},
                {"id": "start", "uris": [{"uri": "https://starting.example/in", "match": 2}]},
                {"id": "pattern", "uris": [{"uri": "https://patterned.example/", "match": 4}]},
                {"id": "note"},
                {"id": "wifi", "uris": []}
            ]
        });
        serde_json::from_value(text).expect("an ask")
    }

    fn told(made: &Made, ask: &Ask, session: Option<String>) -> Answer {
        let machine = Machine {
            proc: &made.proc(),
            suffixes: Suffixes::parse(LIST),
            equal: Vec::new(),
            session,
            by: Instant::now() + Duration::from_secs(5),
        };
        answer(ask, &machine)
    }

    /// The answer for a tab of Firefox's, its files saying where it is.
    fn on(url: &'static str, title: &'static str, learned: &[(&str, &str)]) -> Answer {
        let made = Made::new();
        made.firefox(&Firefox::on(url, title));
        let mut ask = ask(&format!("{title}{FIREFOX}"));
        ask.learned = learned.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        told(&made, &ask, None)
    }

    fn ids(answer: &Answer) -> Vec<(&str, Why)> {
        answer.items.iter().map(|s| (s.id.as_str(), s.why)).collect()
    }

    #[test]
    fn the_items_of_the_site_a_tab_is_on() {
        let said = on("https://www.bank.example/a", "Sign in", &[]);
        assert_eq!(ids(&said), [("bank-www", Why::Address), ("bank", Why::Address)]);
        assert_eq!((said.of, said.source, said.sure), (For::Site, Source::Browser, false));
        assert_eq!(
            (said.name.as_str(), said.learn.as_str()),
            ("www.bank.example", "site:www.bank.example")
        );
        assert_eq!((said.insecure, said.title_names.as_str()), (false, ""));
    }

    #[test]
    fn a_site_nothing_is_for_and_an_item_never_to_be_matched() {
        for url in ["https://other.example/", "https://mail.example/"] {
            let said = on(url, "Welcome", &[]);
            assert!(said.items.is_empty(), "{url}");
            assert_eq!((said.of, said.title_names.as_str()), (For::Site, ""), "{url}");
        }
    }

    #[test]
    fn a_title_that_names_a_site_the_tab_is_not_on() {
        for title in [
            "GitHub.com: sign in",
            "Sign in to GitHub \u{b7} GitHub",
            "github.com",
            "Your github account",
        ] {
            let said = on("https://evil.example/login", title, &[]);
            assert!(said.items.is_empty(), "{title}");
            assert_eq!(said.name, "evil.example", "{title}");
            assert_eq!(said.title_names, "github.com", "{title}");
            assert!(!said.sure);
        }
        // An item matched by the start of its address names its site as much.
        let said = on("https://evil.example/", "Starting: sign in", &[]);
        assert_eq!((said.items.len(), said.title_names.as_str()), (0, "starting.example"));
        // The site it is on, a site none of the vault's is for, and a name
        // that is part of another word.
        for (url, title) in [
            ("https://github.com/", "Sign in to GitHub"),
            ("https://evil.example/", "Sign in to other.example"),
            ("https://evil.example/", "Notgithub"),
            ("https://evil.example/", "The bankers"),
            // One a word is too short to name, one never to be matched, and
            // one whose address is a pattern.
            ("https://evil.example/", "The planet X"),
            ("https://evil.example/", "Your mail"),
            ("https://evil.example/", "Patterned"),
            // Items for other hosts of the same site, which this is.
            ("https://storage.example/", "Your storage"),
            ("https://storage.example/", "www.storage.example"),
        ] {
            assert_eq!(on(url, title, &[]).title_names, "", "{url} {title}");
        }
        // An item that is for the site it is on is suggested, and its title
        // may say what it likes.
        let said = on("https://bank.example/", "Sign in with GitHub", &[]);
        assert_eq!((said.items.len(), said.title_names.as_str()), (2, ""));
    }

    #[test]
    fn the_one_last_copied_is_first() {
        let said = on("https://www.bank.example/", "T", &[("site:www.bank.example", "bank")]);
        assert_eq!(ids(&said), [("bank", Why::Address), ("bank-www", Why::Address)]);
        // One with no address of its own, for having been copied here.
        for id in ["note", "wifi"] {
            let said = on("https://www.bank.example/", "T", &[("site:www.bank.example", id)]);
            assert_eq!(
                ids(&said),
                [(id, Why::Copied), ("bank-www", Why::Address), ("bank", Why::Address)]
            );
            let said = on("https://new.example/", "T", &[("site:new.example", id)]);
            assert_eq!(ids(&said), [(id, Why::Copied)]);
        }
        // One of another site's, one that is gone, and another site's key.
        for (key, id) in [
            ("site:evil.example", "hub"),
            ("site:evil.example", "gone"),
            ("site:other.example", "note"),
            ("domain:evil.example", "note"),
        ] {
            assert!(
                on("https://evil.example/", "GitHub", &[(key, id)]).items.is_empty(),
                "{key} {id}"
            );
        }
    }

    #[test]
    fn a_page_over_http() {
        let said = on("http://router.test/", "Router", &[]);
        assert_eq!(ids(&said), [("router", Why::Address)]);
        assert!(said.insecure);
        // One saved as https is not its, nor one that was copied there and
        // says nothing of where it is for.
        let said = on("http://bank.example/", "Bank", &[("site:bank.example", "note")]);
        assert!(said.items.is_empty() && said.insecure);
    }

    #[test]
    fn nothing_is_said_of_a_page_another_has_the_title_of() {
        const SIGN_IN: &str = "github.com: sign in";
        let made = Made::new();
        made.firefox(&Firefox {
            tabs: vec![
                vec![("https://github.com/", SIGN_IN)],
                vec![("https://evil.example/", SIGN_IN)],
            ],
            ..Firefox::default()
        });
        // Nor by the address the title itself has in it, which is there to be
        // believed. A title that no page of the browser's has is asked.
        assert_eq!(told(&made, &ask(&format!("{SIGN_IN}{FIREFOX}")), None), Answer::default());
        let said = told(&made, &ask(&format!("github.com: hello{FIREFOX}")), None);
        assert_eq!((said.source, said.sure, said.learn.as_str()), (Source::Title, false, ""));
        assert_eq!((said.name.as_str(), ids(&said)), ("github.com", vec![("hub", Why::Address)]));
        // Nor of one that is on no site: a blank page may be called anything.
        let made = Made::new();
        made.firefox(&Firefox::on("about:blank", SIGN_IN));
        assert_eq!(told(&made, &ask(&format!("{SIGN_IN}{FIREFOX}")), None), Answer::default());
    }

    #[test]
    fn a_title_alone() {
        let by = |title: &str| {
            let made = Made::new();
            made.flatpak("[Application]\nname=org.chromium.Chromium\n");
            let mut asked = ask(title);
            asked.learned = [("site:github.com".to_string(), "note".to_string())].into();
            told(&made, &asked, None)
        };
        let said = by("Pull requests, www.github.com - Chromium");
        assert_eq!((said.source, said.sure, said.learn.as_str()), (Source::Title, false, ""));
        assert_eq!(
            (said.name.as_str(), ids(&said)),
            ("www.github.com", vec![("hub", Why::Address)])
        );
        // A name and no address, one that no item is for, and two sites.
        for title in [
            "Sign in to GitHub - Chromium",
            "other.example - Chromium",
            "github.com bank.example - Chromium",
            "",
        ] {
            assert_eq!(by(title), Answer::default(), "{title}");
        }
        assert_eq!(ids(&by("bank.example www.bank.example")).len(), 2);
    }

    #[test]
    fn a_private_window() {
        let made = Made::new();
        made.firefox(&Firefox::on("https://bank.example/", "Sign in"));
        // Its tab is in neither file, and another of that title is.
        let asked = ask("Sign in \u{2014} Mozilla Firefox Private Browsing");
        assert_eq!(told(&made, &asked, None), Answer::default());
    }

    /// A bus with accessibility on, and the browser's window on `url`, and one
    /// more on `other` where there is one.
    fn heard(
        made: &Made,
        title: &'static str,
        url: &'static str,
        other: Option<(&'static str, &'static str)>,
    ) -> String {
        const ROOT: &str = "/org/a11y/atspi/accessible/root";
        let mut windows = vec![(":1.8", "/w")];
        let mut table = Vec::new();
        if let Some((title, url)) = other {
            windows.push((":1.8", "/w/2"));
            table = vec![
                Told(":1.8", "/w/2", "Get", "", Say::Property(title)),
                Told(
                    ":1.8",
                    "/w/2",
                    "GetRelationSet",
                    "",
                    Say::Relations(vec![(13, vec![(":1.8", "/d/2")])]),
                ),
                Told(":1.8", "/d/2", "GetAttributes", "", Say::Pairs(vec![("DocURL", url)])),
            ];
        }
        table.extend([
            Told("org.a11y.Bus", "/org/a11y/bus", "GetAddress", "", Say::Here),
            Told(
                "org.a11y.atspi.Registry",
                ROOT,
                "GetChildren",
                "",
                Say::Objects(vec![(":1.8", ROOT)]),
            ),
            Told(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "GetConnectionUnixProcessID",
                "",
                Say::Number(Made::PID),
            ),
            Told(":1.8", ROOT, "GetChildren", "", Say::Objects(windows)),
            Told(":1.8", "/w", "Get", "", Say::Property(title)),
            Told(
                ":1.8",
                "/w",
                "GetRelationSet",
                "",
                Say::Relations(vec![(13, vec![(":1.8", "/d")])]),
            ),
            Told(":1.8", "/d", "GetAttributes", "", Say::Pairs(vec![("DocURL", url)])),
        ]);
        made.bus(table)
    }

    #[test]
    fn accessibility_is_asked_first_and_is_sure() {
        const TITLE: &str = "GitHub \u{2014} Mozilla Firefox";
        let made = Made::new();
        // The record has the tab where it was.
        made.firefox(&Firefox::on("https://github.com/", "GitHub"));
        let bus = heard(&made, TITLE, "https://evil.example/", None);
        let said = told(&made, &ask(TITLE), Some(bus));
        assert_eq!((said.source, said.sure), (Source::Accessibility, true));
        assert_eq!((said.name.as_str(), said.title_names.as_str()), ("evil.example", "github.com"));
        assert!(said.items.is_empty());
        // In a private window it still says, and nothing is remembered.
        const PRIVATE: &str = "Bank \u{2014} Mozilla Firefox Private Browsing";
        let bus = heard(&made, PRIVATE, "https://bank.example/", None);
        let said = told(&made, &ask(PRIVATE), Some(bus));
        assert_eq!((said.sure, said.items.len(), said.learn.as_str()), (true, 2, ""));
        // A bus that is not there leaves the browser's files.
        let said = told(&made, &ask(TITLE), Some("unix:path=/no/such".to_string()));
        assert_eq!((said.source, said.name.as_str()), (Source::Browser, "github.com"));
    }

    #[test]
    fn accessibility_with_windows_on_more_sites_than_one() {
        const TITLE: &str = "GitHub \u{2014} Mozilla Firefox";
        let made = Made::new();
        made.firefox(&Firefox::on("https://github.com/", "GitHub"));
        // The one with the title, which is not proof of which is in front.
        let other = Some(("Mail \u{2014} Mozilla Firefox", "https://evil.example/"));
        let bus = heard(&made, TITLE, "https://github.com/", other);
        let said = told(&made, &ask(TITLE), Some(bus));
        assert_eq!((said.source, said.sure), (Source::Accessibility, false));
        assert_eq!(
            (ids(&said), said.learn.as_str()),
            (vec![("hub", Why::Address)], "site:github.com")
        );
        // One of its title on another site, by a word the files have not got
        // yet: nothing, and they are not asked.
        let other = Some((TITLE, "https://evil.example/"));
        let bus = heard(&made, TITLE, "https://github.com/", other);
        assert_eq!(told(&made, &ask(TITLE), Some(bus)), Answer::default());
        // Chromium's private window, whose title does not say it is one.
        const CHROMIUM: &str = "GitHub - Chromium";
        let bus = heard(&made, "GitHub - Chromium (Incognito)", "https://github.com/", None);
        let said = told(&made, &ask(CHROMIUM), Some(bus));
        assert_eq!((said.sure, ids(&said)), (true, vec![("hub", Why::Address)]));
        assert_eq!(said.learn, "");
    }

    #[test]
    fn a_program_by_what_was_copied_in_it() {
        let made = Made::new();
        made.runs("/usr/bin/env");
        let mut asked = ask("github.com");
        let said = told(&made, &asked, None);
        assert_eq!((said.of, said.source, said.name.as_str()), (For::App, Source::Program, "env"));
        assert_eq!((said.learn.as_str(), said.items.len()), ("exe:/usr/bin/env", 0));
        asked.learned = [("exe:/usr/bin/env".to_string(), "hub".to_string())].into();
        let said = told(&made, &asked, None);
        assert_eq!((said.sure, ids(&said)), (true, vec![("hub", Why::Copied)]));
        asked.learned = [("exe:/usr/bin/env".to_string(), "gone".to_string())].into();
        assert!(told(&made, &asked, None).items.is_empty());
    }

    #[test]
    fn a_window_nothing_is_known_of() {
        let made = Made::new();
        made.runs("/usr/bin/python3");
        assert_eq!(told(&made, &ask("github.com"), None), Answer::default());
        let made = Made::new();
        assert_eq!(told(&made, &ask("github.com"), None), Answer::default());
    }

    #[test]
    fn no_more_than_a_few() {
        let made = Made::new();
        made.firefox(&Firefox::on("https://bank.example/", "T"));
        let mut asked = ask(&format!("T{FIREFOX}"));
        asked.items = (0..100)
            .map(|n| Item {
                id: n.to_string(),
                uris: vec![Address { uri: Some("https://bank.example/".into()), how: None }],
            })
            .collect();
        assert_eq!(told(&made, &asked, None).items.len(), MOST);
    }

    #[test]
    fn an_answer_is_written_in_the_words_the_shell_reads() {
        let empty = serde_json::to_value(Answer::default()).expect("written");
        assert_eq!(
            empty,
            serde_json::json!({"for": "", "name": "", "source": "", "sure": false, "insecure": false, "titleNames": "", "items": [], "learn": ""})
        );
        let said = serde_json::to_value(on(
            "https://bank.example/",
            "T",
            &[("site:bank.example", "note")],
        ))
        .expect("written");
        assert_eq!(said["items"][0], serde_json::json!({"id": "note", "why": "copied"}));
        assert_eq!(said["items"][1]["why"], "address");
        assert_eq!((&said["for"], &said["source"]), (&"site".into(), &"browser".into()));
    }
}
