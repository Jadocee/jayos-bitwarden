//! What a browser's window title says, and how little it proves: the page
//! writes its own title, and the browser puts its name after it.

use std::collections::BTreeSet;

use crate::suffix::Suffixes;

/// The name each browser puts at the end of a window's title, after the
/// page's own, and nothing after it. A private window's title goes on past
/// the name, in the person's language, so a title that ends in a name alone
/// is of a window that is not private.
///
/// "Little Zen" is the window Zen opens for a link from another program, and it
/// opens one from no private window (ZenLittleWindow.sys.mjs in Zen 1.28).
const NAMES: [&str; 18] = [
    " \u{2014} Mozilla Firefox",
    " \u{2014} Firefox Developer Edition",
    " \u{2014} Firefox Nightly",
    " \u{2014} Nightly",
    " \u{2014} Zen Browser",
    " \u{2014} Zen Twilight",
    " \u{2014} Little Zen",
    " \u{2014} LibreWolf",
    " \u{2014} Floorp",
    " \u{2014} Waterfox",
    " - Chromium",
    " - Google Chrome",
    " - Brave",
    " - Vivaldi",
    " - Helium",
    " - Opera",
    " - Microsoft Edge",
    " - Microsoft\u{200b} Edge",
];

/// The page's own title, where the window's is a page's in a window that is
/// not private, or None.
pub fn of_page(window: &str) -> Option<&str> {
    NAMES.iter().find_map(|name| window.strip_suffix(name)).filter(|page| !page.is_empty())
}

/// The words of a title that are shaped like a host whose ending is a real
/// one, in the order they come, each once. A few at most, since a title is a
/// line and what is made of it is one name.
pub fn hosts(title: &str, suffixes: &Suffixes) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for word in title.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
        let word = word.trim_matches(['.', '-']).to_ascii_lowercase();
        if word.len() > 253 || !is_host(&word, suffixes) || !seen.insert(word.clone()) {
            continue;
        }
        found.push(word);
        if found.len() == 8 {
            break;
        }
    }
    found
}

fn is_host(word: &str, suffixes: &Suffixes) -> bool {
    let labels: Vec<&str> = word.split('.').collect();
    let Some(last) = labels.last() else { return false };
    labels.len() >= 2
        && labels
            .iter()
            .all(|l| !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && !l.ends_with('-'))
        && last.len() >= 2
        && last.bytes().all(|b| b.is_ascii_alphabetic())
        && suffixes.knows(last)
}

/// Whether a title has `word` in it as a word of its own, its case aside.
pub fn has_word(title: &str, word: &str) -> bool {
    title.split(|c: char| !(c.is_alphanumeric() || c == '-')).any(|w| w.eq_ignore_ascii_case(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Suffixes {
        Suffixes::parse("com\norg\nio\nuk\nco.uk\nau\ncom.au\nexample\nmd\n")
    }

    #[test]
    fn the_pages_own_part_of_a_title() {
        for (window, page) in [
            ("Sign in \u{2014} Mozilla Firefox", Some("Sign in")),
            ("A \u{2014} B \u{2014} Zen Browser", Some("A \u{2014} B")),
            ("Sign in - Chromium", Some("Sign in")),
            ("Mozilla Firefox", None),
            ("Sign in \u{2014} Mozilla Firefox Private Browsing", None),
            ("Sign in \u{2014} Mozilla Firefox Privater Modus", None),
            ("Sign in - Chromium (Incognito)", None),
            ("Sign in", None),
            (" \u{2014} Zen Browser", None),
            ("", None),
        ] {
            assert_eq!(of_page(window), page, "{window}");
        }
    }

    #[test]
    fn the_hosts_a_title_says() {
        let of = |title| hosts(title, &list());
        assert_eq!(of("Sign in to GitHub.com \u{b7} GitHub"), ["github.com"]);
        assert_eq!(
            of("(3) a@mail.example.org, www.shop.co.uk | x"),
            ["mail.example.org", "www.shop.co.uk"]
        );
        assert_eq!(of("one.com one.com two.com"), ["one.com", "two.com"]);
        assert_eq!(of("index.html v1.2 3.14 127.0.0.1 a..com .com -x.com com"), ["x.com"]);
        assert_eq!(of("b\u{fc}cher.com gith\u{443}b.com"), ["cher.com", "b.com"]);
        assert_eq!(of(&"a.com ".repeat(100)), ["a.com"]);
        assert_eq!(
            hosts(&(0..40).map(|n| format!("h{n}.com ")).collect::<String>(), &list()).len(),
            8
        );
    }

    #[test]
    fn a_word_of_its_own() {
        assert!(has_word("Sign in to GitHub \u{b7} GitHub", "github"));
        assert!(has_word("github", "github"));
        assert!(!has_word("Notgithub", "github"));
        assert!(!has_word("git hub", "github"));
        assert!(!has_word("", "github"));
    }
}
