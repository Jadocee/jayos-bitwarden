//! Whether a login may be filled into a page.
//!
//! STRICTER THAN WHETHER IT IS SHOWN BESIDE ONE. A row of a list is read
//! before anything is copied out of it; a fill hands the password to the page.
//! And two of Bitwarden's ways to match an address say more than they look to:
//! "starts with" compares letters, so `https://bank.example` starts
//! `https://bank.example.evil.example` as well, and a regular expression says
//! whatever it says. So two things have to hold here, in this order:
//!
//!   the domain     the page's registrable domain, by the public suffix list
//!                  with its private part, or its whole host where it has none,
//!                  is that of one of the login's own saved addresses, or one
//!                  that Bitwarden holds equal to it.
//!   the address    one saved address lets the page in by its own way. A way
//!                  can only say no to a page the domain let through: "starts
//!                  with", exact and host are held to their own address's
//!                  domain, and a regular expression to that of another
//!                  address of the same login, having none of its own.
//!
//! ONE READING FOR BOTH SIDES (`read`): a page's address and a saved one go
//! through the same parser, so that a name before an `@`, a dot at the end, a
//! capital or a port cannot mean one thing on one side and another on the
//! other.
//!
//! A PAGE IS NO PAGE HERE where it is not `https`, where its host has an
//! `xn--` label, which is how a letter of another script that looks like one
//! of ours is written, or where its address carries a name or a password,
//! which no sign-in's does and a disguise might.

use std::collections::HashSet;

use jayos_bitwarden_suggest::rule::Address;
use jayos_bitwarden_suggest::suffix::Suffixes;
use jayos_bitwarden_suggest::uri::{How, LONGEST, Near, Pattern, is_anybodys};
use url::{Host, Url};

/// A page that a login could be filled into, whose login it is aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// Its address as the browser said it, which "starts with" and exact read.
    text: String,
    url: Url,
}

impl Page {
    /// The page at an address a browser gave, or None where nothing may be
    /// filled.
    pub fn at(address: &str) -> Option<Self> {
        let url = read(address)?;
        let named = !url.username().is_empty() || url.password().is_some();
        if url.scheme() != "https" || named || in_another_script(&url) {
            return None;
        }
        Some(Self { text: address.to_string(), url })
    }

    pub fn address(&self) -> &str {
        &self.text
    }

    /// The site as it is said to a person: the host, and its port where that
    /// is not the one every `https` page has.
    pub fn site(&self) -> String {
        host_and_port(&self.url).unwrap_or_default()
    }

    /// Whether another page, one around this one, is on this one's site.
    pub fn shares_a_site(&self, other: &Self, suffixes: &Suffixes) -> bool {
        domain(&self.url, suffixes).is_some_and(|d| Some(d) == domain(&other.url, suffixes))
    }
}

/// An address, a page's or a saved one. One with no scheme is taken for a
/// site's, as Bitwarden takes it.
fn read(address: &str) -> Option<Url> {
    let address = address.trim();
    if address.is_empty() || address.len() > LONGEST {
        return None;
    }
    let begins =
        |with: &str| address.get(..with.len()).is_some_and(|a| a.eq_ignore_ascii_case(with));
    let url = if address.contains("://") || begins("http:/") || begins("https:/") {
        Url::parse(address)
    } else {
        Url::parse(&format!("https://{address}"))
    }
    .ok()?;
    let a_sites = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some_and(|host| !host.is_empty());
    a_sites.then_some(url)
}

fn in_another_script(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        host.split('.').any(|label| label.get(..4).is_some_and(|l| l.eq_ignore_ascii_case("xn--")))
    })
}

fn host_and_port(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    })
}

/// What two addresses have to share: the domain a person registers, or the
/// whole host where there is none to register, as an address in numbers has
/// none, a name of one word, and a public suffix itself.
fn domain(url: &Url, suffixes: &Suffixes) -> Option<String> {
    match url.host()? {
        Host::Domain(name) => {
            let name = name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase();
            let fine = !name.is_empty()
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
            if !fine {
                return None;
            }
            Some(suffixes.registrable(&name).unwrap_or(name))
        }
        _ => url.host_str().map(str::to_string),
    }
}

/// A page, and what a login's addresses are held to for it.
pub struct Site<'a> {
    page: &'a Page,
    suffixes: &'a Suffixes,
    domain: String,
    /// That domain, and every one Bitwarden holds equal to it.
    equal: HashSet<String>,
}

impl<'a> Site<'a> {
    pub fn of(page: &'a Page, suffixes: &'a Suffixes, equal: &[Vec<String>]) -> Option<Self> {
        let domain = domain(&page.url, suffixes)?;
        let mut all: HashSet<String> = equal
            .iter()
            .filter(|list| list.contains(&domain))
            .flat_map(|list| list.iter().cloned())
            .collect();
        all.insert(domain.clone());
        Some(Self { page, suffixes, domain, equal: all })
    }

    /// Whether any of these addresses is of the page's domain, or of one held
    /// equal to it: without which nothing is filled into it, however an
    /// address is to be matched.
    pub fn is_home_to(&self, addresses: &[Address]) -> bool {
        addresses.iter().filter_map(Saved::of).any(|saved| self.is_home(&saved))
    }

    fn is_home(&self, saved: &Saved) -> bool {
        self.domain_of(saved).is_some_and(|domain| self.equal.contains(&domain))
    }

    /// Whether a login with these addresses may be filled into the page, and
    /// whether the page's very host, its port with it, is one of them.
    pub fn takes(&self, addresses: &[Address]) -> Option<Near> {
        let saved: Vec<Saved> = addresses.iter().filter_map(Saved::of).collect();
        // A regular expression has no domain of its own to be held to, so it
        // is held to those of the login's other addresses.
        let at_home = saved.iter().any(|s| self.is_home(s));
        if !saved.iter().any(|s| self.lets_in(s, at_home)) {
            return None;
        }
        let own = saved
            .iter()
            .filter_map(|s| s.url.as_ref())
            .any(|url| host_and_port(url) == host_and_port(&self.page.url));
        Some(if own { Near::Host } else { Near::Site })
    }

    fn domain_of(&self, saved: &Saved) -> Option<String> {
        domain(saved.url.as_ref()?, self.suffixes)
    }

    fn lets_in(&self, saved: &Saved, at_home: bool) -> bool {
        let same = self.domain_of(saved).as_ref() == Some(&self.domain);
        match saved.how {
            How::Never => false,
            How::Domain => self.is_home(saved) && !is_anybodys(self.page.url.host_str()),
            How::Host => {
                same && saved.url.as_ref().and_then(host_and_port) == host_and_port(&self.page.url)
            }
            How::StartsWith => same && self.page.text.starts_with(saved.text),
            How::Exact => same && self.page.text == saved.text,
            How::Pattern => {
                at_home && Pattern::of(saved.text).is_some_and(|p| p.finds(&self.page.text))
            }
        }
    }
}

/// An address of a login's, one that is never to be matched left out.
struct Saved<'a> {
    text: &'a str,
    how: How,
    /// None for a regular expression, whatever it looks like, and for what is
    /// no site's.
    url: Option<Url>,
}

impl<'a> Saved<'a> {
    fn of(address: &'a Address) -> Option<Self> {
        let text = address.uri.as_deref()?.trim();
        let how = How::of(address.how);
        if how == How::Never || text.is_empty() || text.len() > LONGEST {
            return None;
        }
        let url = if how == How::Pattern { None } else { read(text) };
        Some(Self { text, how, url })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "com\norg\nuk\nco.uk\nau\ncom.au\nexample\ntest\nbank\ngithub.io\nio\n";
    const DOMAIN: Option<i64> = None;
    const HOST: Option<i64> = Some(1);
    const STARTS: Option<i64> = Some(2);
    const EXACT: Option<i64> = Some(3);
    const PATTERN: Option<i64> = Some(4);
    const NEVER: Option<i64> = Some(5);

    fn near_with(page: &str, saved: &[(&str, Option<i64>)], equal: &[&[&str]]) -> Option<Near> {
        let suffixes = Suffixes::parse(LIST);
        let page = Page::at(page)?;
        let equal: Vec<Vec<String>> =
            equal.iter().map(|l| l.iter().map(|d| (*d).to_string()).collect()).collect();
        let addresses: Vec<Address> = saved
            .iter()
            .map(|(uri, how)| Address { uri: Some((*uri).into()), how: *how })
            .collect();
        Site::of(&page, &suffixes, &equal)?.takes(&addresses)
    }

    fn near(page: &str, saved: &[(&str, Option<i64>)]) -> Option<Near> {
        near_with(page, saved, &[])
    }

    #[test]
    fn a_page_is_https_with_a_plain_host_and_no_name_in_it() {
        for page in ["https://bank.test/", "https://bank.test:8443/a?b#c", "https://192.0.2.7/"] {
            assert!(Page::at(page).is_some(), "{page}");
        }
        for page in [
            "http://bank.test/",
            "ftp://bank.test/",
            "file:///home/me/bank.test.html",
            "about:blank",
            "moz-extension://6a61796f/popup.html",
            "javascript:alert(1)",
            "data:text/html,https://bank.test/",
            "view-source:https://bank.test/",
            "https://",
            "",
            "https://me@bank.test/",
            "https://me:word@bank.test/",
            "https://bank.test@evil.test/",
            "https://xn--bnk-ela.test/",
            "https://XN--bnk-ela.test/",
            "https://www.xn--bnk-ela.test/",
            "https://bank.xn--test-9na/",
            "https://b\u{e4}nk.test/",
            "https://b\u{430}nk.test/",
        ] {
            assert_eq!(Page::at(page), None, "{page}");
        }
        assert!(Page::at(&format!("https://bank.test/{}", "a".repeat(LONGEST))).is_none());
    }

    #[test]
    fn a_site_is_said_by_its_host_and_an_odd_port() {
        for (page, says) in [
            ("https://WWW.Bank.test/a", "www.bank.test"),
            ("https://bank.test:443/", "bank.test"),
            ("https://bank.test:8443/", "bank.test:8443"),
        ] {
            assert_eq!(Page::at(page).unwrap().site(), says);
        }
    }

    /// Whichever way an address is to be matched, nothing on another domain
    /// is ever filled, however alike the two are written.
    #[test]
    fn no_way_to_match_reaches_another_domain() {
        for page in [
            "https://bank.test.evil.example/",
            "https://bank.test.evil.example/https://bank.test/",
            "https://evil.example/https://bank.test/",
            "https://evil.example/?https://bank.test/",
            "https://evil.example/#https://bank.test/",
            "https://evil.example\\@bank.test/",
            "https://bank.test-evil.example/",
            "https://bank.testify.example/",
            "https://notbank.test/",
            "https://bank.org/",
            "https://bank.test.com/",
            "https://bank/",
            "https://evil.example:443/bank.test",
        ] {
            for how in [DOMAIN, HOST, STARTS, EXACT] {
                for saved in
                    ["https://bank.test", "https://bank.test/", "bank.test", "https://bank"]
                {
                    // The last is a word of its own, and `bank` its domain.
                    if saved == "https://bank" && page == "https://bank/" {
                        continue;
                    }
                    assert_eq!(near(page, &[(saved, how)]), None, "{page} by {saved} {how:?}");
                }
            }
            for saved in [".*", "bank", "^https://bank\\.test", "https?://.*bank.*"] {
                if page != "https://bank/" {
                    let login = [(saved, PATTERN), ("https://bank.test", DOMAIN)];
                    assert_eq!(near(page, &login), None, "{page} by {saved}");
                }
                assert_eq!(near(page, &[(saved, PATTERN)]), None, "{page} by {saved} alone");
            }
        }
    }

    #[test]
    fn the_domain_a_person_registers_is_the_site() {
        let own = Some(Near::Host);
        let site = Some(Near::Site);
        for (page, saved, says) in [
            ("https://bank.test/login", "https://bank.test", own),
            ("https://www.bank.test/login", "https://bank.test", site),
            ("https://bank.test/login", "https://www.bank.test/x?y", site),
            ("https://bank.test/", "bank.test", own),
            ("https://bank.test/", "http://bank.test", own),
            ("https://bank.co.uk/", "https://bank.co.uk", own),
            ("https://bank.co.uk/", "https://shop.co.uk", None),
            ("https://bank.co.uk/", "https://co.uk", None),
            // Two people's pages at one host, which is what the private part
            // of the list is for.
            ("https://one.github.io/", "https://two.github.io", None),
            ("https://one.github.io/", "https://github.io", None),
            ("https://github.io/", "https://one.github.io", None),
            ("https://one.github.io/", "https://one.github.io", own),
            // No domain to register: the whole host, and nothing near it.
            ("https://192.0.2.7/", "https://192.0.2.7", own),
            ("https://192.0.2.7/", "https://192.0.2.8", None),
            ("https://192.0.2.7/", "https://0.2.7", None),
            ("https://[2001:db8::7]/", "https://[2001:db8:0::7]/", own),
            ("https://[2001:db8::7]/", "https://[2001:db8::8]/", None),
            ("https://router/", "https://router", own),
            ("https://router/", "https://router.test", None),
        ] {
            assert_eq!(near(page, &[(saved, DOMAIN)]), says, "{page} by {saved}");
        }
    }

    /// One parser reads both sides, so that no way of writing a host means
    /// one thing in a page's address and another in a saved one.
    #[test]
    fn hosts_are_compared_once_read_and_by_one_reader() {
        let own = Some(Near::Host);
        for (page, saved, how, says) in [
            // A name before the host is not the host.
            ("https://evil.example/", "https://bank.test@evil.example/", DOMAIN, own),
            ("https://bank.test/", "https://bank.test@evil.example/", DOMAIN, None),
            ("https://bank.test/", "https://bank.test@evil.example/", STARTS, None),
            ("https://bank.test/", "https://evil.example@bank.test/", DOMAIN, own),
            ("https://bank.test/", "https://me:word@bank.test/", HOST, own),
            // A dot at the end is the same domain and another host.
            ("https://bank.test./", "https://bank.test", DOMAIN, Some(Near::Site)),
            ("https://bank.test/", "https://bank.test.", DOMAIN, Some(Near::Site)),
            ("https://bank.test./", "https://bank.test", HOST, None),
            ("https://bank.test.evil.example./", "https://bank.test", DOMAIN, None),
            // Capitals are nothing.
            ("https://BANK.Test/", "https://bank.TEST", DOMAIN, own),
            ("https://BANK.Test/", "HTTPS://bank.TEST", HOST, own),
            ("https://bank.test/", "Bank.Test", HOST, own),
            // A port is a part of a host, and not of a domain.
            ("https://bank.test:8443/", "https://bank.test", DOMAIN, Some(Near::Site)),
            ("https://bank.test:8443/", "https://bank.test", HOST, None),
            ("https://bank.test:8443/", "https://bank.test:8443", HOST, own),
            ("https://bank.test:8443/", "bank.test:8443", HOST, own),
            ("https://bank.test/", "https://bank.test:8443", HOST, None),
            ("https://bank.test:443/", "https://bank.test", HOST, own),
            // Spaces around it are the person's hand.
            ("https://bank.test/", "  https://bank.test ", DOMAIN, own),
            ("https://bank.test/", "https:/bank.test", DOMAIN, own),
            // And these are nobody's address.
            ("https://bank.test/", "", DOMAIN, None),
            ("https://bank.test/", "https://", DOMAIN, None),
            ("https://bank.test/", "First bank.test", DOMAIN, None),
            ("https://bank.test/", "*.bank.test", DOMAIN, None),
            ("https://bank.test/", "https://*.bank.test", DOMAIN, None),
            ("https://bank.test/", "androidapp://bank.test", DOMAIN, None),
            ("https://bank.test/", "javascript://bank.test/", DOMAIN, None),
            ("https://bank.test/", "https:\\\\bank.test", DOMAIN, None),
        ] {
            assert_eq!(near(page, &[(saved, how)]), says, "{page} by {saved} {how:?}");
        }
    }

    #[test]
    fn each_way_to_match_only_says_no_to_more() {
        let own = Some(Near::Host);
        let page = "https://login.bank.test/in?to=x";
        for (saved, how, says) in [
            ("https://login.bank.test", HOST, own),
            ("https://bank.test", HOST, None),
            ("https://login.bank.test/in", STARTS, own),
            ("https://login.bank.test/i", STARTS, own),
            ("https://login.bank.test/out", STARTS, None),
            ("login.bank.test/in", STARTS, None),
            ("https://bank.test", STARTS, None),
            ("https://login.bank.test/in?to=x", EXACT, own),
            ("https://login.bank.test/in", EXACT, None),
            ("https://login.bank.test", EXACT, None),
            ("https://login.bank.test", NEVER, None),
            ("https://login.bank.test/in?to=x", NEVER, None),
            // A number Bitwarden has given no meaning to here.
            ("https://login.bank.test", Some(9), None),
            ("https://login.bank.test", Some(-1), None),
            ("https://login.bank.test", Some(0), own),
        ] {
            assert_eq!(near(page, &[(saved, how)]), says, "{saved} {how:?}");
        }
    }

    #[test]
    fn a_regular_expression_is_held_to_the_logins_other_addresses() {
        let page = "https://login.bank.test/in";
        let all = "^https://[a-z]+\\.bank\\.test/";
        for (saved, says) in [
            (vec![(all, PATTERN)], None),
            (vec![(all, PATTERN), ("https://bank.test", DOMAIN)], Some(Near::Site)),
            // The other's own way says no to the page, and its domain yes to
            // the expression.
            (vec![(all, PATTERN), ("https://www.bank.test", HOST)], Some(Near::Site)),
            (vec![(all, PATTERN), ("https://www.bank.test/a", EXACT)], Some(Near::Site)),
            (vec![(all, PATTERN), ("https://bank.test", NEVER)], None),
            (vec![(all, PATTERN), ("https://bank.org", DOMAIN)], None),
            (vec![(all, PATTERN), (all, PATTERN)], None),
            // An expression that is an address too is still no address.
            (vec![("https://login.bank.test", PATTERN)], None),
            (vec![("^https://no", PATTERN), ("https://www.bank.test", HOST)], None),
            // One that cannot be read lets nothing in.
            (vec![("(", PATTERN), ("https://www.bank.test", HOST)], None),
        ] {
            assert_eq!(near(page, &saved), says, "{saved:?}");
        }
    }

    #[test]
    fn one_address_that_lets_it_in_is_enough_and_one_never_matched_is_no_veto() {
        let page = "https://bank.test/";
        let saved = [("https://other.test", DOMAIN), ("https://bank.test", DOMAIN)];
        assert_eq!(near(page, &saved), Some(Near::Host));
        let saved = [("https://bank.test", NEVER), ("https://www.bank.test", DOMAIN)];
        assert_eq!(near(page, &saved), Some(Near::Site));
        assert_eq!(near(page, &[]), None);
    }

    /// "Starts with" of one address does not borrow the domain of another,
    /// which that one's own way holds to one host.
    #[test]
    fn an_address_is_held_to_its_own_domain() {
        let saved = [("https://bank.test", STARTS), ("https://evil.example", HOST)];
        assert_eq!(near("https://bank.test.evil.example/", &saved), None);
        assert_eq!(near("https://evil.example/", &saved), Some(Near::Host));
    }

    #[test]
    fn domains_held_equal_are_equal_for_the_domain_alone() {
        let lists: &[&[&str]] = &[&["bank.test", "bank.org"], &["shop.test", "shop.org"]];
        let page = "https://www.bank.org/";
        for (saved, how, says) in [
            ("https://bank.test", DOMAIN, Some(Near::Site)),
            ("https://login.bank.test", DOMAIN, Some(Near::Site)),
            ("https://shop.test", DOMAIN, None),
            ("https://bank.test", HOST, None),
            ("https://www.bank.org.bank.test", HOST, None),
            ("https://www.bank.test/", STARTS, None),
            ("https://bank.test", NEVER, None),
        ] {
            assert_eq!(near_with(page, &[(saved, how)], lists), says, "{saved} {how:?}");
        }
        let saved = [("^https://www\\.", PATTERN), ("https://bank.test", HOST)];
        assert_eq!(near_with(page, &saved, lists), Some(Near::Site));
        // A page of anybody's, on a domain of Google's.
        let lists: &[&[&str]] = &[&["google.com", "youtube.com"]];
        for saved in ["https://accounts.google.com", "https://youtube.com"] {
            // A dot at the end is the same host, and gets the same page.
            for page in ["https://script.google.com/s/x", "https://script.google.com./s/x"] {
                assert_eq!(near_with(page, &[(saved, DOMAIN)], lists), None, "{page} {saved}");
            }
            for page in ["https://accounts.google.com/", "https://accounts.google.com./"] {
                assert!(near_with(page, &[(saved, DOMAIN)], lists).is_some(), "{page} {saved}");
            }
        }
    }

    /// What is asked before a page is gone through never says no where a
    /// fill would say yes.
    #[test]
    fn a_page_that_takes_a_login_is_home_to_one() {
        let suffixes = Suffixes::parse(LIST);
        let page = Page::at("https://login.bank.test/in").unwrap();
        let equal = [vec!["bank.test".to_string(), "bank.org".to_string()]];
        let site = Site::of(&page, &suffixes, &equal).unwrap();
        let home = |uri: &str, how| site.is_home_to(&[Address { uri: Some(uri.into()), how }]);
        for how in [DOMAIN, HOST, STARTS, EXACT] {
            assert!(home("https://bank.test", how), "{how:?}");
            assert!(home("https://www.bank.org", how), "{how:?}");
            assert!(!home("https://evil.example", how), "{how:?}");
            assert!(!home("https://login.bank.test.evil.example", how), "{how:?}");
        }
        assert!(!home("https://bank.test", NEVER));
        assert!(!home(".*", PATTERN));
        assert!(!site.is_home_to(&[]));
    }

    #[test]
    fn a_page_around_another_is_on_its_site_or_is_not() {
        let suffixes = Suffixes::parse(LIST);
        let shares =
            |a: &str, b: &str| Page::at(a).unwrap().shares_a_site(&Page::at(b).unwrap(), &suffixes);
        assert!(shares("https://login.bank.test/", "https://www.bank.test:8443/x"));
        assert!(!shares("https://bank.test/", "https://evil.example/"));
        assert!(!shares("https://one.github.io/", "https://two.github.io/"));
        assert!(!shares("https://192.0.2.7/", "https://192.0.2.8/"));
    }
}
