//! What goes down the shell's pipe, each way, held to the lists the package
//! hands JayOS of it: contract/fill-ask-keys.txt, fill-keys.txt and
//! fill-words.txt, which tools/contract.sh reads out of the source.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::mpsc;

use jayos_bitwarden_fill::browser::Kind;
use jayos_bitwarden_fill::talk::{
    Ended, From, Line, Lines, Offer, Offered, Say, Why, With, say as say_to,
};
use serde_json::{Value as Json, json};

fn listed(file: &str) -> BTreeSet<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract").join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.filter(|line| !line.starts_with('#')).map(str::to_string).collect()
}

/// Every key in `of`, as a path.
fn keys(of: &Json, at: &str, into: &mut BTreeSet<String>) {
    match of {
        Json::Object(held) => held.iter().for_each(|(key, value)| {
            let dot = if at.is_empty() { "" } else { "." };
            keys(value, &format!("{at}{dot}{key}"), into);
        }),
        Json::Array(held) if held.iter().any(Json::is_object) => {
            held.iter().for_each(|one| keys(one, &format!("{at}[]"), into));
        }
        _ => drop(into.insert(at.to_string())),
    }
}

fn hears(line: &Json) -> Option<(Line, Option<Vec<u8>>)> {
    let text = format!("{line}\n2468\n");
    let (line, typed) = Lines::of(text.as_bytes()).unwrap().hear()?;
    Some((line, typed.map(|typed| typed.bytes().to_vec())))
}

#[test]
fn it_hears_every_key_that_is_listed_and_no_other() {
    let line = json!({
        "browsers": ["firefox"], "offerUnlock": true, "askFirst": true, "quiet": true,
        "locked": true, "logins": [{ "id": "a", "uris": [{ "uri": "b", "match": 0 }] }],
        "tell": true, "ping": 1,
        "press": { "offer": 1, "id": "a", "from": "pill", "with": "pin", "typed": true },
    });
    let mut said = BTreeSet::new();
    keys(&line, "", &mut said);
    assert_eq!(said, listed("fill-ask-keys.txt"));

    let (heard, typed) = hears(&line).expect("a line with every key");
    assert_eq!(heard.browsers, Some(vec![Kind::Firefox]));
    assert_eq!((heard.offer_unlock, heard.ask_first), (Some(true), Some(true)));
    assert_eq!((heard.quiet, heard.locked, heard.tell), (Some(true), true, true));
    assert_eq!(heard.ping, Some(1));
    let logins = heard.logins.unwrap();
    assert_eq!((logins[0].id.as_str(), logins[0].uris[0].uri.as_deref()), ("a", Some("b")));
    let press = heard.press.unwrap();
    assert_eq!((press.offer, press.id.as_str()), (1, "a"));
    assert_eq!((press.from, press.with, press.typed), (From::Pill, Some(With::Pin), true));
    assert_eq!(typed.as_deref(), Some(b"2468".as_slice()));

    for at in ["", "/press"] {
        let mut more = line.clone();
        let into = if at.is_empty() { &mut more } else { more.pointer_mut(at).unwrap() };
        into["another"] = json!(1);
        assert!(hears(&more).is_none(), "another key at {at:?}");
    }
}

#[test]
fn it_says_every_key_that_is_listed_and_no_other() {
    let offer = Offer {
        number: 1,
        browser: Kind::Zen,
        site: "bank.test".into(),
        logins: vec![Offered { id: "a".into(), own: true }],
        locked: false,
        focus: true,
        field: [1, 2, 3, 4],
        window: [1, 2, 3, 4],
    };
    let (tell, told) = mpsc::channel();
    for one in [
        Say::Listening(true),
        Say::Pong(1),
        Say::Browsers(vec![Kind::Firefox]),
        Say::Offer(Some(offer)),
        Say::Fill(Ended { offer: 1, why: Why::Asks, says: "No.".into() }),
    ] {
        tell.send(one).unwrap();
    }
    drop(tell);
    let mut out = Vec::new();
    say_to(&told, &mut out);
    let mut said = BTreeSet::new();
    for line in String::from_utf8(out).unwrap().lines() {
        let line: Json = serde_json::from_str(line).unwrap();
        assert_eq!(line.as_object().unwrap().len(), 1, "one thing a line: {line}");
        keys(&line, "", &mut said);
    }
    assert_eq!(said, listed("fill-keys.txt"));
}

#[test]
fn its_words_are_the_ones_that_are_listed() {
    let words = listed("fill-words.txt");
    let of = |key: &str| -> BTreeSet<String> {
        let rows = words.iter().filter_map(|row| row.split_once(' '));
        rows.filter(|(of, _)| *of == key).map(|(_, word)| word.to_string()).collect()
    };
    let read = |word: &String| Json::String(word.clone());
    let browsers = of("browsers");
    assert!(browsers.iter().all(|word| serde_json::from_value::<Kind>(read(word)).is_ok()));
    let from = of("press.from");
    assert!(from.iter().all(|word| serde_json::from_value::<From>(read(word)).is_ok()));
    let with = of("press.with");
    assert!(with.iter().all(|word| serde_json::from_value::<With>(read(word)).is_ok()));

    let whys = [
        Why::Filled,
        Why::Named,
        Why::Short,
        Why::Changed,
        Why::Left,
        Why::Asks,
        Why::Wrong,
        Why::Other,
        Why::Failed,
        Why::Unwritten,
        Why::Soon,
        Why::Stale,
        Why::Busy,
    ];
    let said = whys.map(|why| serde_json::to_value(why).unwrap().as_str().unwrap().to_string());
    assert_eq!(BTreeSet::from(said), of("fill.why"));
    assert_eq!((browsers.len(), from.len(), with.len()), (2, 2, 3));
    assert_eq!(words.len(), 2 + 2 + 3 + whys.len());
}
