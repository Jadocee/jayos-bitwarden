//! A press, from the offer to what stands in the field, over a made-up
//! desktop (made/mod.rs). What changes on the way is changed at a moment that
//! is chosen: as the press is looked at, while the vault is waited for, at the
//! very last look before something is written, and as the name lands.
#![cfg(debug_assertions)]

mod made;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use made::{Change, Desktop, LOGIN, Made, NAME, OTHER, PASSWORD, Page, Pipe, Standin, login, open};
use serde_json::json;

const BANK: &str = "https://bank.test/login";
const FIREFOX: &str = "Sign in — Mozilla Firefox";
const ANOTHER: &str = "Another page — Mozilla Firefox";

/// A made-up desktop with an offer that can be pressed.
fn offered() -> (Made, Standin, serde_json::Value) {
    offered_by(|_| ())
}

fn offered_by(how: impl FnOnce(&mut Page)) -> (Made, Standin, serde_json::Value) {
    let mut made = Made::new();
    made.begin();
    let mut page = Page::signin(FIREFOX, BANK);
    how(&mut page);
    let browser = made::show(&made, FIREFOX, page);
    let offer = made.offer();
    std::thread::sleep(Duration::from_millis(600));
    (made, browser, offer)
}

fn written(browser: &Standin) -> Vec<(String, String)> {
    browser.change(|page| page.written.clone())
}

fn both() -> Vec<(String, String)> {
    vec![("n".into(), NAME.into()), ("x".into(), PASSWORD.into())]
}

#[test]
fn a_press_fills_the_name_and_then_the_password() {
    let (mut made, browser, offer) = offered();
    made.press_now(&offer);
    assert_eq!(made.ended(), "filled");
    assert_eq!(written(&browser), both());
    assert_eq!(made.file("asked"), format!("fill-login {LOGIN}\n"));
    // It is over, and what is full is offered nothing.
    let over = made.wait_for(|said| said.get("offer").is_some());
    assert!(over["offer"].is_null());
    made.press_now(&offer);
    assert_eq!(made.ended(), "stale");
    assert_eq!(written(&browser).len(), 2);
}

/// What could change, and how a press ends for it.
type How = fn(&Desktop, Pipe) -> Change;

fn page(change: impl FnOnce(&mut Page) + Send + 'static) -> Change {
    Box::new(change)
}

/// Something the shell says, which has the time to be heard before the
/// browser answers.
fn told(pipe: Pipe, line: &'static str) -> Change {
    Box::new(move |_| {
        pipe.tell(line);
        std::thread::sleep(Duration::from_millis(150));
    })
}

const CHANGES: [(&str, &str, How); 27] = [
    ("another window is in front", "left", |desktop, _| {
        let desktop = desktop.clone();
        page(move |_| desktop.change(|_, front| front["address"] = json!("0x1234")))
    }),
    ("no window is in front", "left", |desktop, _| {
        let desktop = desktop.clone();
        page(move |_| desktop.change(|_, front| *front = json!({})))
    }),
    ("the window is another process's", "left", |desktop, _| {
        let desktop = desktop.clone();
        page(move |_| desktop.change(|_, front| front["pid"] = json!(4242)))
    }),
    ("the session is locked", "left", |desktop, _| {
        let desktop = desktop.clone();
        page(move |_| desktop.change(|locked, _| *locked = true))
    }),
    ("the shell says that the screen is shared", "left", |_, pipe| told(pipe, r#"{"quiet":true}"#)),
    ("the vault is locked", "left", |_, pipe| told(pipe, r#"{"locked":true}"#)),
    ("the browser is no longer one of the chosen", "left", |_, pipe| {
        told(pipe, r#"{"browsers":["zen"]}"#)
    }),
    ("the field is in another of its windows", "changed", |desktop, _| {
        let desktop = desktop.clone();
        page(move |_| desktop.change(|_, front| front["title"] = json!(ANOTHER)))
    }),
    ("the window is a private one", "changed", |desktop, _| {
        let desktop = desktop.clone();
        page(move |page| {
            let title = "Sign in — Mozilla Firefox Private Browsing";
            page.at("w").name = title.into();
            desktop.change(|_, front| front["title"] = json!(title));
        })
    }),
    ("the page is another of the same site's", "changed", |_, _| {
        page(|page| page.at("d").address = Some("https://bank.test/elsewhere".into()))
    }),
    ("the page is another site's", "changed", |_, _| {
        page(|page| page.at("d").address = Some("https://evil.example/login".into()))
    }),
    ("the page has no address", "changed", |_, _| page(|page| page.at("d").address = None)),
    ("the field is in something else", "changed", |_, _| {
        page(|page| {
            page.add("e", "d", 85);
            page.at("x").within = "e".into();
        })
    }),
    ("there is a second password field", "changed", |_, _| {
        page(|page| {
            page.add("y", "form", 40).place = [100, 320, 300, 30];
        })
    }),
    ("another password field is on show in its place", "changed", |_, _| {
        page(|page| {
            page.add("y", "form", 40).place = [100, 260, 300, 30];
            page.take_away("x");
        })
    }),
    ("the field is no password field", "changed", |_, _| page(|page| page.at("x").kind = 79)),
    ("the name's field is none", "changed", |_, _| page(|page| page.at("n").kind = 40)),
    ("the field is gone", "changed", |_, _| page(|page| page.take_away("x"))),
    ("the field is not on show", "changed", |_, _| page(|page| page.at("x").states &= !(1 << 30))),
    ("the field is out of view", "changed", |_, _| page(|page| page.at("x").states &= !(1 << 25))),
    ("the field is read only", "changed", |_, _| page(|page| page.at("x").states |= 1 << 43)),
    ("the field is out of use", "changed", |_, _| page(|page| page.at("x").states &= !(1 << 8))),
    ("the name's field is out of use", "changed", |_, _| {
        page(|page| page.at("n").states &= !(1 << 8))
    }),
    ("the field is too small to see", "changed", |_, _| {
        page(|page| page.at("x").place = [100, 260, 2, 2])
    }),
    ("there is something in the field", "changed", |_, _| {
        page(|page| page.at("x").text = "a".into())
    }),
    ("the focus is elsewhere", "changed", |_, _| page(|page| page.focus(""))),
    ("the browser says nothing", "changed", |_, _| page(|page| page.hung = true)),
];

/// Runs every change at once, each on a desktop of its own.
fn each(at: impl Fn(&str, &str, How) + Sync) {
    std::thread::scope(|scope| {
        for (what, why, how) in CHANGES {
            let at = &at;
            scope.spawn(move || at(what, why, how));
            // Not all of them on one processor's back in one moment.
            std::thread::sleep(Duration::from_millis(40));
        }
    });
}

/// The page is looked at again before the vault is asked for anything.
#[test]
fn what_is_not_as_it_was_at_the_press_asks_the_vault_nothing() {
    each(|what, why, how| {
        let (mut made, browser, offer) = offered();
        let change = how(&made.desktop, made.pipe());
        let now = made.dir.clone();
        browser.change(|page| page.at_going_through = Some((now, change)));
        made.press_now(&offer);
        let ended = made.ended();
        // Where the shell says something the press is not looked at in: that
        // is for the next look, a quarter of a second later.
        let late = ["the shell", "the vault", "the browser is no longer"];
        if late.iter().any(|begins| what.starts_with(begins)) {
            assert_eq!(ended, why, "{what}");
        } else {
            assert!([why, "stale"].contains(&ended.as_str()), "{what}: {ended}");
            assert_eq!(made.file("asked"), "", "{what}");
        }
        assert!(written(&browser).is_empty(), "{what}");
    });
}

/// It is called off, the vault's command with it, and what the command would
/// have given goes nowhere.
#[test]
fn what_changes_while_the_vault_is_waited_for_calls_the_press_off() {
    each(|what, why, how| {
        // The page is not gone through while it is waited for, only its
        // objects are asked.
        let whole = ["the field is in something else", "there is a second"];
        if whole.iter().any(|begins| what.starts_with(begins)) {
            return;
        }
        let (mut made, browser, offer) = offered();
        made.holds_the_vault();
        made.press_now(&offer);
        made.vault_is_asked();
        assert!(made.vault_runs());
        let change = how(&made.desktop, made.pipe());
        browser.change(change);
        assert_eq!(made.ended(), why, "{what}");
        let by = Instant::now() + made::PATIENCE;
        while made.vault_runs() {
            assert!(Instant::now() < by, "{what}: the vault's command goes on");
            std::thread::sleep(Duration::from_millis(10));
        }
        made.lets_the_vault_go();
        std::thread::sleep(Duration::from_millis(200));
        assert!(written(&browser).is_empty(), "{what}");
        assert_eq!(made.file("over"), "", "{what}");
    });
}

/// The vault has given the login, and the page changes as the last question
/// about it is asked.
#[test]
fn what_changes_at_the_last_look_is_written_nothing() {
    each(|what, why, how| {
        let (mut made, browser, offer) = offered();
        let change = how(&made.desktop, made.pipe());
        let given = made.dir.join("over");
        browser.change(|page| page.at_going_through = Some((given, change)));
        made.press_now(&offer);
        assert_eq!(made.ended(), why, "{what}");
        assert!(made.dir.join("over").exists(), "{what}: the vault gave nothing");
        assert!(written(&browser).is_empty(), "{what}");
    });
}

/// The vault's answer and then a word of the shell's, both come while a look
/// is still under way, with something else before the two: the word is heard
/// before anything is written.
#[test]
fn what_the_shell_says_beside_the_vaults_answer_is_heard_first() {
    for line in [r#"{"quiet":true}"#, r#"{"locked":true}"#, r#"{"browsers":["zen"]}"#] {
        // A look that took too long, as one can on a busy machine, ends the
        // press for a reason of its own, and is no answer to this.
        let heard = (0..5).any(|_| {
            let (mut made, browser, offer) = offered();
            made.holds_the_vault();
            made.press_now(&offer);
            made.vault_is_asked();
            let (pipe, dir) = (made.pipe(), made.dir.clone());
            browser.change(move |_| {
                // The browser says nothing for as long as this goes on, and
                // four times a second it is asked something.
                std::thread::sleep(Duration::from_millis(300));
                pipe.tell(r#"{"ping":1}"#);
                std::fs::write(dir.join("go"), "").unwrap();
                let by = Instant::now() + Duration::from_millis(400);
                while !dir.join("over").exists() && Instant::now() < by {
                    std::thread::sleep(Duration::from_millis(5));
                }
                std::thread::sleep(Duration::from_millis(60));
                pipe.tell(line);
                std::thread::sleep(Duration::from_millis(60));
            });
            let ended = made.ended();
            assert!(written(&browser).is_empty(), "{line}: {ended}");
            assert!(["left", "changed"].contains(&ended.as_str()), "{line}: {ended}");
            ended == "left"
        });
        assert!(heard, "{line}: every look took too long");
    }
}

/// The name has landed, and the page changes for it before the password
/// follows.
#[test]
fn what_changes_as_the_name_lands_keeps_the_password() {
    each(|what, why, how| {
        let (mut made, browser, offer) = offered();
        let change = how(&made.desktop, made.pipe());
        browser.change(|page| page.at_writing.push(("n".into(), change)));
        made.press_now(&offer);
        assert_eq!(made.ended(), why, "{what}");
        assert_eq!(written(&browser), [("n".into(), NAME.into())], "{what}");
    });
}

/// The page around the one the field is in, which is another document's.
#[test]
fn a_page_around_the_fields_own_that_changes_is_a_change() {
    let (mut made, browser, offer) = {
        let mut made = Made::new();
        made.begin();
        let mut page = Page::default();
        page.window("w", FIREFOX);
        page.document("top", "w", "https://www.bank.test/");
        page.document("d", "top", BANK);
        page.form("d");
        page.at("w").shows = Some("top".into());
        page.at("x").states |= made::FOCUSED;
        let browser = made::show(&made, FIREFOX, page);
        let offer = made.offer();
        (made, browser, offer)
    };
    let change = page(|page| page.at("top").address = Some("https://evil.example/".into()));
    let given = made.dir.join("over");
    browser.change(|page| page.at_going_through = Some((given, change)));
    made.press(&offer);
    assert_eq!(made.ended(), "changed");
    assert!(written(&browser).is_empty());
}

/// The browser's own file is not the one its process runs, as the vault has
/// given, and as the name lands.
#[test]
fn a_process_that_is_no_browser_by_then_gets_nothing() {
    let (mut made, browser, offer) = offered();
    std::fs::write(made.dir.join("another"), "no browser").unwrap();
    made.press_now(&offer);
    assert_eq!(made.ended(), "changed");
    assert!(made.dir.join("over").exists());
    assert!(written(&browser).is_empty());

    let (mut made, browser, offer) = offered();
    let link = made.dir.join("browser");
    let change = page(move |_| {
        std::fs::remove_file(&link).unwrap();
        std::fs::write(&link, "no browser").unwrap();
    });
    browser.change(|page| page.at_writing.push(("n".into(), change)));
    made.press_now(&offer);
    assert_eq!(made.ended(), "changed");
    assert_eq!(written(&browser), [("n".into(), NAME.into())]);
}

/// What the shell said of a login is not what the vault says of it.
#[test]
fn the_vaults_own_addresses_are_what_counts() {
    for (uri, how) in [
        ("https://evil.example", None),
        // Where it may be filled into by no way of matching.
        ("https://bank.test", Some(5)),
        ("https://bank.test.evil.example", Some(2)),
    ] {
        let (mut made, browser, offer) = offered();
        made.gives(&json!({ "uris": [{ "uri": uri, "match": how }] }), PASSWORD);
        made.press_now(&offer);
        assert_eq!(made.ended(), "other", "{uri}");
        assert!(written(&browser).is_empty(), "{uri}");
    }
}

#[test]
fn a_press_is_for_an_offer_that_stands_and_a_login_that_is_in_it() {
    let (mut made, browser, offer) = offered();
    let number = offer["number"].as_u64().unwrap();
    for (which, id) in [(number + 1, LOGIN), (number - 1, LOGIN), (number, OTHER), (number, "")] {
        made.tell(&json!({ "press": { "offer": which, "id": id, "from": "pill" } }));
        assert_eq!(made.ended(), "stale", "{which} {id}");
        made.tell(&json!({ "press": { "offer": which, "id": id, "from": "popup" } }));
        assert_eq!(made.ended(), "stale", "{which} {id}");
    }
    assert_eq!(made.file("asked"), "");
    assert!(written(&browser).is_empty());
}

/// Neither as it comes up nor where it has just moved to: a click that was
/// meant for the page is not a press.
#[test]
fn a_pill_is_not_pressed_as_it_comes_up_or_moves() {
    let mut made = Made::new();
    made.begin();
    let browser = open(&made, FIREFOX, BANK);
    let offer = made.offer();
    made.press_now(&offer);
    assert_eq!(made.ended(), "soon");
    std::thread::sleep(Duration::from_millis(600));
    browser.change(|page| page.at("x").place = [100, 300, 300, 30]);
    // It goes, and comes back once it has settled, to be pressed after that.
    let moved = made.offer();
    assert_ne!(moved["field"], offer["field"]);
    made.press_now(&moved);
    assert_eq!(made.ended(), "soon");
    assert_eq!(made.file("asked"), "");
    made.press(&moved);
    assert_eq!(made.ended(), "filled");
}

/// Nor where the focus has just taken it to the other field, which is no
/// other offer.
#[test]
fn a_pill_is_not_pressed_as_it_goes_to_the_other_field() {
    let (mut made, browser, offer) = offered();
    browser.change(|page| page.focus("n"));
    let there = made.offer();
    assert_eq!(there["number"], offer["number"]);
    assert_ne!(there["field"], offer["field"]);
    made.press_now(&there);
    assert_eq!(made.ended(), "soon");
    assert_eq!(made.file("asked"), "");
    made.press(&there);
    assert_eq!(made.ended(), "filled");
    assert_eq!(written(&browser), both());
}

#[test]
fn one_press_at_a_time() {
    let (mut made, browser, offer) = offered();
    made.holds_the_vault();
    made.press_now(&offer);
    made.vault_is_asked();
    made.press_now(&offer);
    assert_eq!(made.ended(), "busy");
    made.lets_the_vault_go();
    assert_eq!(made.ended(), "filled");
    assert_eq!(made.file("asked").lines().count(), 1);
    assert_eq!(written(&browser), both());
}

/// Where the person wants to be asked each time, a press without anything to
/// show it is them does nothing; with it, what was typed goes to the command.
#[test]
fn asked_first_a_press_brings_what_was_typed() {
    let (mut made, browser, offer) = offered();
    made.tell(&json!({ "askFirst": true }));
    made.press_now(&offer);
    assert_eq!(made.ended(), "asks");
    assert_eq!(made.file("asked"), "");
    let press = json!({ "press": {
        "offer": offer["number"], "id": LOGIN, "from": "pill", "with": "pin", "typed": true,
    } });
    made.tell(&press);
    made.tell_line("2468 made up");
    assert_eq!(made.ended(), "filled");
    assert_eq!(made.file("asked"), format!("fill-login {LOGIN} --pin\n"));
    assert_eq!(made.file("typed"), "2468 made up");
    assert_eq!(written(&browser), both());
}

/// What the command says of itself is passed on, and nothing is written.
#[test]
fn a_vault_that_will_not_give_it_says_why() {
    for (status, why) in [("3", "asks"), ("4", "wrong"), ("1", "failed"), ("0", "failed")] {
        let (mut made, browser, offer) = offered();
        std::fs::write(made.dir.join("says"), "Something else first.\nThis\u{7} is\u{1b} why.\n")
            .unwrap();
        std::fs::write(made.dir.join("status"), status).unwrap();
        made.press_now(&offer);
        let ended = made.ended_with();
        assert_eq!(ended["why"], why, "{status}");
        if status != "0" {
            assert_eq!(ended["says"], "This is why.", "{status}");
        }
        assert!(written(&browser).is_empty(), "{status}");
    }
}

/// A login with no password, one line alone, one that is no answer, and one
/// with more to it than is kept, whose password would be the first part of it.
#[test]
fn half_an_answer_of_the_vaults_is_none() {
    let more = "a".repeat(128 * 1024);
    for (given, password) in [
        ("{\"uris\":[{\"uri\":\"https://bank.test\"}],\"username\":\"a\"}\n", more.as_str()),
        ("{\"uris\":[],\"username\":\"a\"}\n", ""),
        ("{\"uris\":[{\"uri\":\"https://bank.test\"}],\"username\":\"a\"}\n", ""),
        ("{\"uris\":[{\"uri\":\"https://bank.test\"}],\"username\":\"a\"}", ""),
        ("not this\n", PASSWORD),
        ("\n", PASSWORD),
        ("", PASSWORD),
    ] {
        let (mut made, browser, offer) = offered();
        std::fs::write(made.dir.join("given"), given).unwrap();
        std::fs::write(made.dir.join("password"), password).unwrap();
        made.press_now(&offer);
        assert_eq!(made.ended(), "failed", "{given}");
        assert!(written(&browser).is_empty(), "{given}");
    }
}

/// Nor is a whole one of a command that says, as it ends, that it did not work.
#[test]
fn an_answer_that_ended_badly_is_none() {
    for status in ["1", "2", "137"] {
        let (mut made, browser, offer) = offered();
        std::fs::write(made.dir.join("ends"), status).unwrap();
        made.press_now(&offer);
        assert_eq!(made.ended(), "failed", "{status}");
        assert!(made.dir.join("over").exists(), "{status}: it gave nothing");
        assert!(written(&browser).is_empty(), "{status}");
    }
}

/// The name that is there already is the person's, or is the same one.
#[test]
fn a_name_that_is_there_already_is_left() {
    for (there, why) in [("somebody else", "named"), (&NAME.to_uppercase(), "filled")] {
        let (mut made, browser, offer) = offered_by(|page| page.at("n").text = there.into());
        made.press_now(&offer);
        assert_eq!(made.ended(), why, "{there}");
        assert_eq!(written(&browser), [("x".into(), PASSWORD.into())], "{there}");
        assert_eq!(browser.change(|page| page.at("n").text.clone()), there);
    }
}

#[test]
fn a_page_with_no_field_for_a_name_gets_the_password_alone() {
    let (mut made, browser, offer) = offered_by(|page| page.take_away("n"));
    made.press_now(&offer);
    assert_eq!(made.ended(), "filled");
    assert_eq!(written(&browser), [("x".into(), PASSWORD.into())]);
}

/// "Filled" is said of what the field holds after, not of what the browser
/// said of the write.
#[test]
fn what_the_field_holds_after_is_what_is_said() {
    type Keeps = fn(&mut Page);
    let cases: [(&str, Keeps); 5] = [
        ("short", |page| page.at("x").most = Some(5)),
        ("unwritten", |page| page.at("x").most = Some(0)),
        ("unwritten", |page| page.at("x").refuses = true),
        // Not taken, and gone after it: nothing is there to say otherwise.
        ("unwritten", |page| {
            page.at("x").refuses = true;
            page.at_writing.push(("x".into(), Box::new(|page| page.take_away("x"))));
        }),
        // It signed in by itself, and its page has gone.
        ("filled", |page| {
            page.at_writing.push(("x".into(), Box::new(|page| page.take_away("x"))));
        }),
    ];
    for (why, how) in cases {
        let (mut made, browser, offer) = offered_by(how);
        made.press_now(&offer);
        assert_eq!(made.ended(), why);
        assert_eq!(written(&browser), both());
    }
}

/// The popup is still there as its press comes, and has the focus.
#[test]
fn a_press_in_the_popup_waits_for_the_focus_to_come_back() {
    let press = |offer: &serde_json::Value| json!({ "press": { "offer": offer["number"], "id": LOGIN, "from": "popup" } });
    let (mut made, browser, offer) = offered();
    browser.change(|page| page.focus(""));
    let without = made.offer();
    assert_eq!((&without["number"], &without["focus"]), (&offer["number"], &json!(false)));
    // The pill's own place is not pressed while it is not there.
    made.press_now(&offer);
    assert_eq!(made.ended(), "soon");
    made.tell(&press(&offer));
    made.vault_is_asked();
    std::thread::sleep(Duration::from_millis(400));
    assert!(written(&browser).is_empty(), "written with the focus elsewhere");
    browser.change(|page| page.focus("x"));
    assert_eq!(made.ended(), "filled");
    assert_eq!(written(&browser), both());

    // And one it never comes back to gets nothing.
    let (mut made, browser, offer) = offered();
    browser.change(|page| page.focus(""));
    made.offer();
    made.tell(&press(&offer));
    assert_eq!(made.ended(), "changed");
    assert!(written(&browser).is_empty());
}

/// The vault has half a minute, and then the press is over and the command
/// with it.
#[test]
fn a_vault_that_never_answers_is_given_up_on() {
    let (mut made, browser, offer) = offered();
    made.holds_the_vault();
    made.press_now(&offer);
    made.vault_is_asked();
    let ended = made.within(Duration::from_secs(36), |said| said["fill"].is_object());
    assert_eq!(ended.expect("an end")["fill"]["why"], "failed");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!made.vault_runs(), "the vault's command goes on");
    made.lets_the_vault_go();
    std::thread::sleep(Duration::from_millis(200));
    assert!(written(&browser).is_empty());
}

/// A long password in letters of more than one byte each arrives whole.
#[test]
fn a_password_arrives_as_the_vault_has_it() {
    for password in [
        "  with spaces at each end  ".to_string(),
        "\u{1f511}\u{e9}\u{4e2d}\"\\'$(x)`\t".repeat(40),
        "a".repeat(5000),
    ] {
        let (mut made, browser, offer) = offered();
        made.gives(&login(LOGIN, "https://bank.test"), &password);
        made.press_now(&offer);
        assert_eq!(made.ended(), "filled");
        assert_eq!(written(&browser)[1].1, password);
    }
}

/// Everything there is under a directory, by its bytes.
fn files(dir: &std::path::Path, found: &mut Vec<(PathBuf, Vec<u8>)>) {
    for one in std::fs::read_dir(dir).unwrap().flatten() {
        if one.file_type().unwrap().is_dir() {
            files(&one.path(), found);
        } else {
            // A socket has a name and no bytes.
            found.push((one.path(), std::fs::read(one.path()).unwrap_or_default()));
        }
    }
}

/// Nothing of a site, a login or a fill is written down, however it ended.
#[test]
fn nothing_is_left_of_a_fill() {
    let mut made = Made::new();
    // The made-up vault's own files hold all of it, and are kept elsewhere.
    let inside = |made: &Made| {
        let mut found = Vec::new();
        files(&made.dir.join("run"), &mut found);
        let stderr = made.dir.join("stderr");
        found.push((stderr.clone(), std::fs::read(stderr).unwrap()));
        found
    };
    made.begin();
    let browser = open(&made, FIREFOX, BANK);
    let mut offer = made.offer();
    for how in ["filled", "failed", "other", "changed"] {
        match how {
            "failed" => {
                std::fs::write(made.dir.join("says"), "This is why.").unwrap();
                std::fs::write(made.dir.join("status"), "1").unwrap();
            }
            "other" => {
                std::fs::remove_file(made.dir.join("status")).unwrap();
                made.gives(&login(LOGIN, "https://evil.example"), PASSWORD);
            }
            "changed" => {
                made.gives(&login(LOGIN, "https://bank.test"), PASSWORD);
                let change = page(|page| page.at("x").kind = 79);
                browser.change(|page| page.at_writing.push(("n".into(), change)));
            }
            _ => {}
        }
        made.press(&offer);
        assert_eq!(made.ended(), how);
        if how == "filled" {
            // What was filled is offered nothing until it is empty again.
            made.wait_for(|said| said.get("offer").is_some_and(|offer| offer.is_null()));
            browser.change(|page| {
                page.at("x").text = String::new();
                page.at("n").text = String::new();
            });
            offer = made.offer();
        }
    }
    let running = inside(&made);
    made.hang_up();
    assert_eq!(made.end(), Some(0));
    for (path, bytes) in running.iter().chain(&inside(&made)) {
        let text = String::from_utf8_lossy(bytes);
        let name = path.display().to_string();
        for word in ["bank", "evil", LOGIN, NAME, PASSWORD, "Sign in", "fill-login"] {
            assert!(!text.contains(word), "{word} in {name}");
            assert!(!name.ends_with(word), "{word} in {name}");
        }
    }
    assert_eq!(made.file("stderr"), "");
    // Its one file was the socket, and that went with it.
    assert!(running.iter().any(|(path, _)| *path == made.socket));
    assert!(!made.socket.exists());
}
