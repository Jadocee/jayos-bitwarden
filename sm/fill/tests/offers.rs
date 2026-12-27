//! What is offered and what is not, over a made-up desktop (made/mod.rs).
#![cfg(debug_assertions)]

mod made;

use std::time::Duration;

use made::{LOGIN, Made, OTHER, Page, SEEN, TILED, login, open, show};
use serde_json::json;

const BANK: &str = "https://bank.test/login";
const FIREFOX: &str = "Sign in — Mozilla Firefox";

#[test]
fn a_sign_in_whose_login_there_is_gets_an_offer() {
    let mut made = Made::new();
    made.begin();
    let browser = open(&made, FIREFOX, BANK);
    let offer = made.offer();
    assert_eq!(offer["site"], "bank.test");
    assert_eq!(offer["browser"], "firefox");
    assert_eq!(offer["logins"], json!([{ "id": LOGIN, "own": true }]));
    assert_eq!((&offer["locked"], &offer["focus"]), (&json!(false), &json!(true)));
    // The field on the desktop: in its window, which is at 1000, 50.
    assert_eq!(offer["field"], json!([1100, 310, 300, 30]));
    assert_eq!(offer["window"], json!([1000, 50, 800, 600]));
    assert!(made.said.iter().any(|said| said["browsers"] == json!(["firefox"])));
    // And nothing was asked of the vault for it, nor written.
    assert_eq!(made.file("asked"), "");
    assert!(browser.change(|page| page.written.is_empty()));
}

/// The same page with one thing about it another way, and no offer.
fn none_with(what: &str, title: &str, how: impl FnOnce(&mut Page)) {
    let mut made = Made::new();
    made.begin();
    let mut page = Page::signin(title, BANK);
    how(&mut page);
    let _browser = show(&made, title, page);
    assert!(made.no_offer(), "{what}: {:?}", made.said);
}

#[test]
fn a_page_that_is_not_the_logins_gets_none() {
    none_with("an impostor's title", "First National - Sign in — Mozilla Firefox", |page| {
        page.at("d").address = Some("https://bank.test.evil.example/login".into());
    });
    none_with("http", FIREFOX, |page| {
        page.at("d").address = Some("http://bank.test/login".into());
    });
    none_with("another script", FIREFOX, |page| {
        page.at("d").address = Some("https://xn--bnk-5cd.test/login".into());
    });
    none_with("a name in the address", FIREFOX, |page| {
        page.at("d").address = Some("https://bank.test@evil.example/".into());
    });
}

/// Nor is one question asked of the browser while one is in front.
#[test]
fn a_private_window_gets_none() {
    for title in
        ["Sign in — Mozilla Firefox Private Browsing", "Navigation privée de Mozilla Firefox"]
    {
        let mut made = Made::new();
        made.begin();
        let browser = open(&made, title, BANK);
        assert!(made.no_offer(), "{title}: {:?}", made.said);
        assert!(browser.change(|page| page.asked.is_empty()), "{title}: the browser was asked");
    }
}

#[test]
fn a_field_that_nobody_could_type_into_gets_none() {
    none_with("two on show", FIREFOX, |page| {
        page.add("y", "form", 40).place = [100, 320, 300, 30];
    });
    none_with("nothing with the focus", FIREFOX, |page| page.focus(""));
    none_with("something in it", FIREFOX, |page| page.at("x").text = "typed".into());
    none_with("too small", FIREFOX, |page| page.at("x").place = [100, 260, 300, 4]);
    none_with("read only", FIREFOX, |page| page.at("x").states |= 1 << 43);
    none_with("off the window", FIREFOX, |page| page.at("x").place = [100, 700, 300, 30]);
}

/// What a field is in leads out to the document that the window says it shows
/// and to that window, or it is not the field of that window's page.
#[test]
fn a_field_that_is_in_something_else_gets_none() {
    // Two documents in one window, and the field in the one beside the tab's.
    none_with("another document of the window's", FIREFOX, |page| {
        page.at("d").address = Some("https://evil.example/".into());
        page.document("beside", "w", BANK);
        page.at("form").says_within = Some("beside".into());
    });
    // And one that is found in the tab's, and leads out to the window past it.
    none_with("a document that leads past the tab's", FIREFOX, |page| {
        page.document("beside", "d", "https://login.bank.test/form");
        page.at("beside-frame").says_within = Some("w".into());
        page.at("form").within = "beside".into();
    });
    none_with("a window in the window", FIREFOX, |page| {
        page.add("inner", "w", 23);
        page.at("d-frame").within = "inner".into();
    });
    none_with("something of nobody's", FIREFOX, |page| {
        page.at("form").says_within = Some("nowhere".into());
    });
    none_with("something of another program's", FIREFOX, |page| {
        page.at("x").whose = Some(":1.77".into());
    });
    // Round and round, and never out to a window.
    none_with("itself", FIREFOX, |page| page.at("form").says_within = Some("form".into()));
}

/// A window that says it shows nobody's document has none to be asked about.
#[test]
fn a_window_that_shows_nothing_is_asked_nothing_more() {
    let mut made = Made::new();
    made.begin();
    let mut page = Page::signin(FIREFOX, BANK);
    page.at("w").shows = None;
    let browser = show(&made, FIREFOX, page);
    assert!(made.no_offer(), "{:?}", made.said);
    let (windows, addresses) =
        browser.change(|page| (page.times("GetRelationSet"), page.times("GetAttributeValue")));
    assert!(windows > 0, "its window was not looked at");
    assert_eq!(addresses, 0);
}

/// A sign-in in a frame, on the site of the page around it or not, each way
/// round. The vault has a login for every one of the sites, so that it is not
/// for want of one that there is no offer.
#[test]
fn every_page_around_a_field_is_of_one_site() {
    let framed = |outer: &str, inner: &str| {
        let mut page = Page::default();
        page.window("w", FIREFOX);
        page.document("top", "w", outer);
        page.document("d", "top", inner);
        page.form("d");
        page.at("w").shows = Some("top".into());
        page.at("x").states = SEEN | made::FOCUSED;
        page
    };
    for (outer, inner, offered) in [
        ("https://www.bank.test/", "https://login.bank.test/form", true),
        ("https://evil.example/", "https://bank.test/login", false),
        ("https://bank.test/", "https://evil.example/", false),
        ("http://bank.test/", "https://bank.test/login", false),
    ] {
        let mut made = Made::new();
        made.begin_with(&json!({ "logins": [
            login(LOGIN, "https://bank.test"),
            login(OTHER, "https://evil.example"),
        ] }));
        let _browser = show(&made, FIREFOX, framed(outer, inner));
        if offered {
            assert_eq!(made.offer()["site"], "login.bank.test");
        } else {
            assert!(made.no_offer(), "{inner} in {outer}: {:?}", made.said);
        }
    }
}

#[test]
fn a_login_of_the_very_host_comes_first() {
    let mut made = Made::new();
    made.begin_with(&json!({ "logins": [
        login(OTHER, "https://www.bank.test"),
        login(LOGIN, "https://bank.test"),
        login("somewhere-else", "https://evil.example"),
    ] }));
    let _browser = open(&made, FIREFOX, BANK);
    let logins = made.offer()["logins"].clone();
    assert_eq!(logins, json!([{ "id": LOGIN, "own": true }, { "id": OTHER, "own": false }]));
}

#[test]
fn a_locked_vault_offers_to_be_unlocked_and_then_says_whose_page_it_is() {
    let mut made = Made::new();
    made.begin_with(&json!({ "locked": true }));
    let _browser = open(&made, FIREFOX, BANK);
    let offer = made.offer();
    assert_eq!((&offer["locked"], &offer["logins"]), (&json!(true), &json!([])));
    // Opened from there, and with nothing for the page, it says so, once.
    let others = json!([login(OTHER, "https://evil.example")]);
    made.tell(&json!({ "logins": others, "tell": true }));
    let offer = made.offer();
    assert_eq!((&offer["locked"], &offer["logins"]), (&json!(false), &json!([])));
    // With something for it, it has it, under a number of its own.
    made.tell(&json!({ "logins": [login(LOGIN, "https://bank.test")] }));
    let next = made.offer();
    assert_eq!(next["logins"], json!([{ "id": LOGIN, "own": true }]));
    assert_ne!(next["number"], offer["number"]);
}

#[test]
fn with_unlocking_not_offered_a_locked_vault_asks_nothing_of_a_browser() {
    let mut made = Made::new();
    made.tell(&json!({ "browsers": ["firefox"], "offerUnlock": false, "quiet": false }));
    made.tell(&json!({ "locked": true }));
    made.wait_for(|said| said["listening"] == true);
    let browser = open(&made, FIREFOX, BANK);
    assert!(made.no_offer());
    assert!(browser.change(|page| page.asked.is_empty()), "the browser was asked");
}

/// Before the shell has said how the vault is, there is nothing to look for.
#[test]
fn until_the_vault_is_spoken_of_nothing_is_asked_of_a_browser() {
    let mut made = Made::new();
    made.tell(&json!({ "browsers": ["firefox"], "offerUnlock": true, "quiet": false }));
    made.wait_for(|said| said["listening"] == true);
    let browser = open(&made, FIREFOX, BANK);
    assert!(made.no_offer());
    assert!(browser.change(|page| page.asked.is_empty()), "the browser was asked");
    made.tell(&json!({ "logins": [login(LOGIN, "https://bank.test")] }));
    made.offer();
}

/// Another program's window with the very title of the browser's: the browser
/// is not in front, whatever its own window holds.
#[test]
fn while_another_program_is_in_front_nothing_is_asked_of_a_browser() {
    let mut made = Made::new();
    made.begin();
    made.desktop.change(|_, front| {
        *front = json!({
            "address": "0x55d0c0ffee01", "mapped": true, "hidden": false, "at": [1000, 50],
            "size": [800, 600], "title": FIREFOX, "pid": 4242, "xwayland": false,
        });
    });
    let browser = made::Standin::at(&made.socket, Page::signin(FIREFOX, BANK));
    assert!(made.no_offer());
    assert!(browser.change(|page| page.asked.is_empty()), "the browser was asked");
    made.desktop.front(FIREFOX);
    made.offer();
}

/// The window in front is the one of its title, and no other is asked what it
/// shows.
#[test]
fn the_browsers_other_windows_are_let_be() {
    let mut made = Made::new();
    made.begin();
    let mut page = Page::signin("Another — Mozilla Firefox", BANK);
    page.window("front", FIREFOX);
    page.document("f", "front", "https://bank.test/nothing-here");
    page.at("front").shows = Some("f".into());
    let browser = show(&made, FIREFOX, page);
    assert!(made.no_offer(), "{:?}", made.said);
    let (all, gone_into) =
        browser.change(|page| (page.times("GetChildren"), page.times("GetRelationSet")));
    assert!(all > 0, "nothing was asked at all");
    // They may have been listed this moment, and the one not gone into yet.
    let each = gone_into == all || gone_into + 1 == all;
    assert!(each, "one window of two, each time they are listed: {gone_into} of {all}");
    // The two change places.
    browser.change(|page| {
        page.at("front").name = "Another — Mozilla Firefox".into();
        page.at("w").name = FIREFOX.into();
    });
    made.offer();
}

/// How long a window's name is, is for the page in it to say: one of a length
/// that nothing here would keep, in another window, ends nothing.
#[test]
fn a_name_too_long_to_read_is_no_name_and_the_browser_stays() {
    let mut made = Made::new();
    made.begin();
    let mut page = Page::signin(FIREFOX, BANK);
    page.window("other", &"a".repeat(2 * 1024 * 1024));
    let browser = show(&made, FIREFOX, page);
    made.offer();
    // And once there is an offer, an answer about the very field that is.
    browser.change(|page| page.at("w").name = "a".repeat(2 * 1024 * 1024));
    let over = made.wait_for(|said| said.get("offer").is_some());
    assert!(over["offer"].is_null());
    browser.change(|page| page.at("w").name = FIREFOX.into());
    made.offer();
    assert!(!made.said.iter().any(|said| said["browsers"] == json!([])), "{:?}", made.said);
}

#[test]
fn while_the_shell_is_quiet_nothing_is_asked_and_nothing_offered() {
    let mut made = Made::new();
    made.begin();
    let browser = open(&made, FIREFOX, BANK);
    made.offer();
    made.tell(&json!({ "quiet": true }));
    made.wait_for(|said| said["offer"].is_null() && said.get("offer").is_some());
    std::thread::sleep(Duration::from_millis(300));
    let asked = browser.change(|page| page.asked.len());
    assert!(made.no_offer());
    assert_eq!(browser.change(|page| page.asked.len()), asked, "asked while quiet");
    made.tell(&json!({ "quiet": false }));
    made.offer();
}

/// What ends an offer that stands, each on its own.
#[test]
fn an_offer_ends_with_what_it_was_made_for() {
    type Ends = fn(&Made, &made::Standin);
    let ends: [(&str, Ends); 8] = [
        ("another window", |made, _| made.desktop.change(|_, w| w["address"] = json!("0x1234"))),
        ("the lock", |made, _| made.desktop.change(|locked, _| *locked = true)),
        ("typing", |_, b| b.change(|page| page.at("x").text = "a".into())),
        ("another address", |_, b| {
            b.change(|page| page.at("d").address = Some("https://bank.test/other".into()));
        }),
        ("another kind", |_, b| b.change(|page| page.at("x").kind = 79)),
        ("gone", |_, b| b.change(|page| page.take_away("x"))),
        ("hidden", |_, b| b.change(|page| page.at("x").states &= !(1 << 25))),
        ("the browser", |_, b| b.close()),
    ];
    std::thread::scope(|scope| {
        for (what, end) in ends {
            scope.spawn(move || {
                let mut made = Made::new();
                made.begin();
                let browser = open(&made, FIREFOX, BANK);
                made.offer();
                end(&made, &browser);
                let over = made.wait_for(|said| said.get("offer").is_some());
                assert!(over["offer"].is_null(), "{what}: {over}");
            });
        }
    });
}

/// The popup has the keyboard, and with it the focus; the offer is still
/// there for it, and says that the focus is not.
#[test]
fn an_offer_outlasts_the_focus_and_says_so() {
    let mut made = Made::new();
    made.begin();
    let browser = open(&made, FIREFOX, BANK);
    let first = made.offer();
    browser.change(|page| page.focus(""));
    let next = made.offer();
    assert_eq!((&next["number"], &next["focus"]), (&first["number"], &json!(false)));
    browser.change(|page| page.focus("n"));
    let last = made.offer();
    assert_eq!((&last["number"], &last["focus"]), (&first["number"], &json!(true)));
    assert_eq!(last["field"], json!([1100, 250, 300, 30]));
}

/// What a browser draws on begins before its window does, by as much as it
/// keeps around that one, and it counts every place from there: a tiled one,
/// a floating one with its shadow, and one that fills the screen.
#[test]
fn a_field_is_where_it_is_drawn_whatever_is_kept_around_the_window() {
    for margin in [TILED, [26, 23], [0, 0]] {
        let mut made = Made::new();
        made.begin();
        let mut page = Page::signin(FIREFOX, BANK);
        page.margin = margin;
        let browser = show(&made, FIREFOX, page);
        let offer = made.offer();
        assert_eq!(offer["field"], json!([1100, 310, 300, 30]), "{margin:?}");
        assert_eq!(offer["window"], json!([1000, 50, 800, 600]), "{margin:?}");
        // At the window's very edge it is whole within it, and past it is not.
        browser.change(|page| page.at("x").place = [500, 570, 300, 30]);
        assert_eq!(made.offer()["field"], json!([1500, 620, 300, 30]), "{margin:?}");
        browser.change(|page| page.at("x").place = [500, 571, 300, 30]);
        assert!(made.no_offer(), "{margin:?}: {:?}", made.said);
    }
}

/// A window that does not say yet where it is has nothing in it that a pill
/// could be put beside.
#[test]
fn a_window_with_no_place_yet_is_waited_for() {
    let mut made = Made::new();
    made.begin();
    let mut page = Page::signin(FIREFOX, BANK);
    page.at("w").place = [-21, -21, -1, -1];
    let browser = show(&made, FIREFOX, page);
    assert!(made.no_offer(), "{:?}", made.said);
    browser.change(|page| page.at("w").place = [0, 0, 800, 600]);
    assert_eq!(made.offer()["field"], json!([1100, 310, 300, 30]));
}

/// While a page is still being put together its field is here and then there,
/// and there is nothing to press until it has stayed where it is.
#[test]
fn nothing_is_offered_of_a_field_that_moves() {
    let mut made = Made::new();
    made.begin();
    let browser = open(&made, FIREFOX, BANK);
    for step in 0..12 {
        browser.change(|page| page.at("x").place = [100, 240 + step, 300, 30]);
        let none = made.within(Duration::from_millis(150), |said| said["offer"].is_object());
        assert!(none.is_none(), "offered as it moved: {none:?}");
    }
    assert_eq!(made.offer()["field"], json!([1100, 301, 300, 30]));
}

/// A login of the page's own domain that its own way of matching keeps from
/// the page is offered no more than one of another's.
#[test]
fn a_login_whose_own_way_says_no_is_not_offered() {
    let mut made = Made::new();
    let exact = json!({ "uri": "https://bank.test/elsewhere", "match": 3 });
    made.begin_with(&json!({ "logins": [{ "id": LOGIN, "uris": [exact] }] }));
    let browser = open(&made, FIREFOX, BANK);
    assert!(made.no_offer(), "{:?}", made.said);
    assert!(browser.change(|page| page.times("GetMatches")) > 0, "nothing was looked for");
}

/// That no login is for a page is said of the page the vault was opened from,
/// and of none after it.
#[test]
fn that_nothing_is_for_a_page_is_said_of_one_page() {
    let mut made = Made::new();
    made.begin_with(&json!({ "locked": true }));
    let browser = open(&made, FIREFOX, BANK);
    made.offer();
    let others = json!([login(OTHER, "https://evil.example")]);
    made.tell(&json!({ "logins": others, "tell": true }));
    assert_eq!(made.offer()["logins"], json!([]));
    browser.change(|page| page.at("d").address = Some("https://bank.test/next".into()));
    let over = made.wait_for(|said| said.get("offer").is_some());
    assert!(over["offer"].is_null(), "{over}");
    assert!(made.no_offer(), "{:?}", made.said);
}

/// Going through a page that takes a browser long is done seldom: its time is
/// the page's.
#[test]
fn a_page_that_takes_long_is_gone_through_seldom() {
    for (slow, least, most) in [(0, 4, 40), (60, 1, 1)] {
        let mut made = Made::new();
        made.begin();
        let mut page = Page::signin(FIREFOX, BANK);
        // Nothing to find, so that it is looked for again and again.
        page.take_away("x");
        page.slow = Duration::from_millis(slow);
        let browser = show(&made, FIREFOX, page);
        assert!(made.no_offer());
        let through = browser.change(|page| page.times("GetMatches"));
        assert!((least..=most).contains(&through), "{slow} ms: {through} times");
    }
}

/// Where there is no login for a page's domain, its page is not gone through.
#[test]
fn a_page_nothing_is_for_is_not_gone_through() {
    let mut made = Made::new();
    made.begin_with(&json!({ "logins": [login(OTHER, "https://evil.example")] }));
    let browser = open(&made, FIREFOX, BANK);
    assert!(made.no_offer());
    let (asked, through) = browser.change(|page| (page.asked.len(), page.times("GetMatches")));
    assert!(asked > 0, "nothing was asked at all");
    assert_eq!(through, 0);
}

/// The text field before the password's is its name's where it is by it, and
/// a page's own search box where it is not.
#[test]
fn a_text_field_far_from_the_password_is_not_its_name() {
    for (place, focus, offered) in
        [([100, 200, 300, 30], "n", true), ([500, 10, 200, 30], "n", false)]
    {
        let mut made = Made::new();
        made.begin();
        let mut page = Page::signin(FIREFOX, BANK);
        page.at("n").place = place;
        page.focus(focus);
        let _browser = show(&made, FIREFOX, page);
        if offered {
            assert_eq!(made.offer()["field"], json!([1100, 250, 300, 30]));
        } else {
            assert!(made.no_offer(), "a search box: {:?}", made.said);
        }
    }
}
