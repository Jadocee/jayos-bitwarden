//! The tab a Firefox window is on, from the browser's own files, for Firefox
//! and what is built from it.
//!
//! THE BROWSER WRITES THEM AND THE PAGE DOES NOT, which is what makes them
//! better than a title. But neither names the window on the screen, so what
//! is found in them is found by the window's title, which the page chose. So
//! it is not enough that some page of the browser's has the title. EVERY PAGE
//! IT COULD BE HAS TO BE ON ONE SITE:
//!
//!   - every page a tab is at or can go back or forward to, by the browser's
//!     record of its tabs (record.rs), which is written every fifteen seconds
//!     at most, and in Zen every sixty;
//!   - every page gone to since that was written, and in the two minutes
//!     before, by its history (history.rs), which has a page before the page
//!     has loaded.
//!
//! Between them they hold every tab there is, so a page that has the title of
//! another site's is found beside the one it copies, and then nothing is said
//! of either, by the title itself among the rest.
//!
//! WHAT IT CAN STILL GET WRONG, and why it is never called sure (lib.rs): a
//! page that has been open for longer than that, and has only now taken the
//! title of another that is open, is not known by that title until the record
//! is written again. A browser that keeps no history is not asked at all,
//! since a page it went to since the record would be missed, and a private
//! window is in neither file.
//!
//! WHAT IS READ AND KEPT. The two files have a person's reading in them, and
//! the record their form text and cookies. Addresses and titles are parsed
//! out, those with the one title are compared, and the rest is let go:
//! nothing of it is written, printed or handed on but the site's name.

use std::path::Path;
use std::time::Duration;

use crate::uri::{Page, Where};
use crate::{history, program, record};

/// How long before the record was written the history is read from: the
/// browser may leave a tab's last change out of a record for as long as it
/// waits between two, a minute at most.
const BEFORE: Duration = Duration::from_secs(120);

/// Where the window titled `title`, the page's own part of it, is, for the
/// browser process `pid`; or None where its files cannot be asked, or have no
/// page of that title.
pub fn asked(proc: &Path, pid: u32, title: &str) -> Option<Where> {
    let title = title.trim();
    let mut found: Vec<Option<Page>> = Vec::new();
    // One profile for each process, in every browser there is; were there
    // two, each would be asked.
    for profile in program::directories_holding(proc, pid, ".parentlock").iter().take(4) {
        let profile = program::from_its_root(proc, pid, profile);
        let record = record::read(&profile)?;
        let lately = history::since(&profile, title, record.written.checked_sub(BEFORE)?)?;
        // Not a page gone to since the session began: none is being kept.
        if lately.last < record.began {
            return None;
        }
        for page in record.titled(title).into_iter().chain(lately.pages) {
            if !found.contains(&page) {
                found.push(page);
            }
        }
    }
    (!found.is_empty()).then(|| Where::among(found))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Firefox, Made};

    const BANK: (&str, &str) = ("https://bank.example/login", "Sign in");
    const EVIL: (&str, &str) = ("https://evil.example/login", "Sign in");

    /// The site, or `?` where it is no one site.
    fn site(firefox: &Firefox) -> Option<String> {
        let made = Made::new();
        made.firefox(firefox);
        asked(&made.proc(), Made::PID, "Sign in").map(|at| match at {
            Where::On(pages) => pages[0].site(),
            Where::NoOneSite => "?".to_string(),
        })
    }

    #[test]
    fn a_tab_the_record_has() {
        let one = Firefox {
            tabs: vec![vec![BANK], vec![("https://b.example/", "B")]],
            ..Firefox::default()
        };
        assert_eq!(site(&one).as_deref(), Some("bank.example"));
        assert_eq!(site(&Firefox::default()), None);
    }

    #[test]
    fn a_page_gone_to_since_is_in_the_history() {
        let one = Firefox {
            tabs: vec![vec![("https://b.example/", "B")]],
            visits: vec![(1, BANK, 1)],
            ..Firefox::default()
        };
        assert_eq!(site(&one).as_deref(), Some("bank.example"));
    }

    #[test]
    fn a_page_with_the_title_of_another_sites_leaves_both_unsaid() {
        for one in [
            // Two tabs, a page a tab can go back to, one gone to since from
            // the tab that had the title, and one a moment before the record.
            Firefox { tabs: vec![vec![BANK], vec![EVIL]], ..Firefox::default() },
            Firefox { tabs: vec![vec![EVIL, BANK]], ..Firefox::default() },
            Firefox { tabs: vec![vec![BANK]], visits: vec![(1, EVIL, 1)], ..Firefox::default() },
            Firefox { tabs: vec![vec![BANK]], visits: vec![(100, EVIL, 1)], ..Firefox::default() },
            // The one site, and over http.
            Firefox {
                tabs: vec![vec![BANK], vec![("http://bank.example/login", "Sign in")]],
                ..Firefox::default()
            },
        ] {
            assert_eq!(site(&one).as_deref(), Some("?"), "{one:?}");
        }
    }

    #[test]
    fn a_tab_on_no_site_with_the_title_leaves_it_unsaid() {
        for url in ["about:addons", "file:///home/a/x.html"] {
            let one = Firefox {
                tabs: vec![vec![(url, "Sign in")]],
                visits: vec![(1, BANK, 1)],
                ..Firefox::default()
            };
            assert_eq!(site(&one).as_deref(), Some("?"), "{url}");
        }
    }

    #[test]
    fn a_page_of_long_ago_or_in_a_frame_is_no_tab() {
        for visit in [(1_000, EVIL, 1), (1, EVIL, 4), (1, EVIL, 7), (1, EVIL, 8)] {
            let one = Firefox { tabs: vec![vec![BANK]], visits: vec![visit], ..Firefox::default() };
            assert_eq!(site(&one).as_deref(), Some("bank.example"), "{visit:?}");
        }
    }

    #[test]
    fn a_browser_that_keeps_no_history_is_not_asked() {
        // None since the session began, and no file of it.
        let one = Firefox { tabs: vec![vec![BANK]], last_visit: 90_000, ..Firefox::default() };
        assert_eq!(site(&one), None);
        let made = Made::new();
        made.firefox(&Firefox { tabs: vec![vec![BANK]], ..Firefox::default() });
        std::fs::remove_file(made.profile().join("places.sqlite")).expect("gone");
        assert_eq!(asked(&made.proc(), Made::PID, "Sign in"), None);
    }

    #[test]
    fn a_second_profile_that_cannot_be_read_leaves_the_first_unsaid() {
        let made = Made::new();
        made.firefox(&Firefox { tabs: vec![vec![BANK]], ..Firefox::default() });
        assert!(asked(&made.proc(), Made::PID, " Sign in ").is_some());
        assert_eq!(asked(&made.proc(), Made::PID + 1, "Sign in"), None);
        made.holds("/home/a/other/.parentlock");
        assert_eq!(asked(&made.proc(), Made::PID, "Sign in"), None);
    }
}
