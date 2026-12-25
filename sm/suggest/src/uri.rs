//! Whether an item's saved address belongs to a page, by Bitwarden's rules.
//!
//! Read from bitwarden/clients at the CLI's 2026.2.0:
//! `libs/common/src/vault/models/view/login-uri.view.ts` (matchesUri),
//! `platform/misc/utils.ts` (getDomain, getHost, DomainMatchBlacklist) and
//! `autofill/services/domain-settings.service.ts` (the domains held equal).
//! An address is matched by its own way, or by the default where it has none,
//! which is the registrable domain.
//!
//! STRICTER IN ONE THING: an address saved as `https` belongs to no page that
//! came over `http`. Bitwarden's extension matches the two and asks before it
//! fills; nothing asks here, and such a page is what somebody between the
//! person and the site can answer with.

use std::collections::HashSet;

use fancy_regex::RegexBuilder;
use url::{Host, Url};

use crate::suffix::Suffixes;

/// The longest address that is read, a page's or an item's.
pub const LONGEST: usize = 16 * 1024;
/// The longest regular expression that is run.
const LONGEST_PATTERN: usize = 4 * 1024;

/// The page a tab is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    url: Url,
    /// The address as the browser says it, or None where only the site is
    /// known, from a title.
    text: Option<String>,
}

impl Page {
    /// The page at an address a browser gave, where it is a site's.
    pub fn at(address: &str) -> Option<Self> {
        if address.len() > LONGEST {
            return None;
        }
        let url = Url::parse(address).ok()?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none_or(str::is_empty) {
            return None;
        }
        Some(Self { url, text: Some(address.to_string()) })
    }

    /// A site named and nothing more, as a title names one.
    pub fn named(host: &str) -> Option<Self> {
        let mut page = Self::at(&format!("https://{host}/"))?;
        page.text = None;
        Some(page)
    }

    /// Whether there are some and every one is on one site, reached one way.
    fn all_of_one_site(pages: &[Self]) -> bool {
        let Some(first) = pages.first() else { return false };
        pages
            .iter()
            .all(|p| p.site() == first.site() && p.open_to_reading() == first.open_to_reading())
    }

    /// The site, as it is said and as it is remembered: the host in its ASCII
    /// form, so one written in another script says so, and its port where it
    /// is not the scheme's own.
    pub fn site(&self) -> String {
        host_and_port(&self.url).unwrap_or_default()
    }

    pub fn host(&self) -> &str {
        self.url.host_str().unwrap_or_default()
    }

    /// Whether what is typed into the page can be read on the way to it. This
    /// machine's own pages have no way to go.
    pub fn open_to_reading(&self) -> bool {
        self.url.scheme() != "https" && !is_loopback(&self.url)
    }

    pub fn domain(&self, suffixes: &Suffixes) -> Option<String> {
        domain_of(&self.url, suffixes)
    }
}

/// Where the window in front is, by a browser or its files.
#[derive(Debug, Clone, PartialEq)]
pub enum Where {
    /// Each page it could be at, all on one site.
    On(Vec<Page>),
    /// At a page of one site or of another, or at one on none. Nothing is said
    /// of it then, by its title either.
    NoOneSite,
}

impl Where {
    /// Each page the window could be at, None for one on no site.
    pub fn among(pages: Vec<Option<Page>>) -> Self {
        match pages.into_iter().collect::<Option<Vec<Page>>>() {
            Some(pages) if Page::all_of_one_site(&pages) => Self::On(pages),
            _ => Self::NoOneSite,
        }
    }
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name == "localhost" || name.ends_with(".localhost")
        }
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

fn host_and_port(url: &Url) -> Option<String> {
    let host = url.host_str().filter(|h| !h.is_empty())?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    })
}

/// Whether a host is one of Google's whose pages are anybody's, which Bitwarden
/// leaves out by name. A dot at its end is the same host, and gets the same
/// page.
pub fn is_anybodys(host: Option<&str>) -> bool {
    host.is_some_and(|host| host.trim_end_matches('.') == "script.google.com")
}

/// The registrable domain, or the host itself where it is an address in
/// numbers or this machine's own name, as Bitwarden's getDomain has it: a dot
/// before a host passed over, and one with a character no host has, the star
/// of `*.example.com`, none.
fn domain_of(url: &Url, suffixes: &Suffixes) -> Option<String> {
    match url.host()? {
        Host::Domain(name) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            let name = name.strip_prefix('.').unwrap_or(&name);
            let fine = name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
            if !fine {
                return None;
            }
            if name == "localhost" { Some(name.to_string()) } else { suffixes.registrable(name) }
        }
        _ => url.host_str().map(str::to_string),
    }
}

fn starts(address: &str, with: &str) -> bool {
    address.get(..with.len()).is_some_and(|start| start.eq_ignore_ascii_case(with))
}

/// An address as a person saved it, read as Bitwarden reads one: one with no
/// scheme is a site's over `http` where it has a dot in it.
fn saved(address: &str) -> Option<Url> {
    if address.contains("://") {
        return Url::parse(address).ok();
    }
    if address.contains('.') { Url::parse(&format!("http://{address}")).ok() } else { None }
}

/// The domain of a saved address, which Bitwarden reads by other means than a
/// host, and more of: one with a slash too few, and `localhost`, which has no
/// dot in it.
fn saved_domain(address: &str, suffixes: &Suffixes) -> Option<String> {
    if starts(address, "http:/") || starts(address, "https:/") {
        return domain_of(&Url::parse(address).ok()?, suffixes);
    }
    if let Some(url) = saved(address) {
        return domain_of(&url, suffixes);
    }
    let host = address.split(['/', ':', '?', '#']).next()?;
    host.eq_ignore_ascii_case("localhost").then(|| "localhost".to_string())
}

/// How an address is to be matched, by Bitwarden's number for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Domain,
    Host,
    StartsWith,
    Exact,
    Pattern,
    Never,
}

impl How {
    /// None is the default, and a number Bitwarden has not given a meaning
    /// here matches nothing, as it does there.
    pub fn of(number: Option<i64>) -> Self {
        match number {
            None | Some(0) => Self::Domain,
            Some(1) => Self::Host,
            Some(2) => Self::StartsWith,
            Some(3) => Self::Exact,
            Some(4) => Self::Pattern,
            _ => Self::Never,
        }
    }
}

/// How near an item's address is to the page: its very host, or its site.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Near {
    Site,
    Host,
}

/// What an item's addresses are matched against: the page a tab is on, or
/// each it could be, all of one site.
pub struct Matcher<'a> {
    pages: &'a [Page],
    suffixes: &'a Suffixes,
    /// The site's domain and every one Bitwarden holds equal to it.
    domains: HashSet<String>,
}

impl<'a> Matcher<'a> {
    /// Over `pages`, of which there is one at least.
    pub fn new(pages: &'a [Page], suffixes: &'a Suffixes, equal: &[Vec<String>]) -> Self {
        let mut domains = HashSet::new();
        if let Some(domain) = pages[0].domain(suffixes) {
            for list in equal.iter().filter(|list| list.contains(&domain)) {
                domains.extend(list.iter().cloned());
            }
            domains.insert(domain);
        }
        Self { pages, suffixes, domains }
    }

    /// Whether every page it could be is one of the site's own that `test`
    /// passes. A site known by its name alone has no page to pass.
    fn every(&self, test: impl Fn(&str) -> bool) -> bool {
        self.pages.iter().all(|page| page.text.as_deref().is_some_and(&test))
    }

    /// Whether `address`, matched `how`, is this page's, and how near.
    pub fn near(&self, address: &str, how: How) -> Option<Near> {
        let address = address.trim();
        if address.is_empty() || address.len() > LONGEST || !self.belongs(address, how) {
            return None;
        }
        let same = how != How::Pattern
            && saved(address).and_then(|url| url.host_str().map(str::to_string)).as_deref()
                == Some(self.pages[0].host());
        Some(if same { Near::Host } else { Near::Site })
    }

    fn belongs(&self, address: &str, how: How) -> bool {
        let page = &self.pages[0];
        match how {
            How::Never => false,
            How::Domain => {
                let Some(domain) = saved_domain(address, self.suffixes) else { return false };
                self.domains.contains(&domain)
                    && !(domain == "google.com" && is_anybodys(Some(page.host())))
                    && !self.weaker_than(address)
            }
            How::Host => {
                saved(address).and_then(|url| host_and_port(&url)) == Some(page.site())
                    && !self.weaker_than(address)
            }
            How::StartsWith => self.every(|text| text.starts_with(address)),
            How::Exact => self.every(|text| text == address),
            How::Pattern => {
                let Some(pattern) = Pattern::of(address) else { return false };
                self.every(|text| pattern.finds(text))
            }
        }
    }

    /// An address saved as `https`, and a page that is not.
    fn weaker_than(&self, address: &str) -> bool {
        self.pages[0].url.scheme() != "https" && starts(address, "https:/")
    }
}

/// A person's regular expression, tried over an address as JavaScript tries
/// it, its case aside. One this cannot read is none, and one that goes on for
/// too long is given up.
pub struct Pattern(fancy_regex::Regex);

impl Pattern {
    pub fn of(text: &str) -> Option<Self> {
        if text.len() > LONGEST_PATTERN {
            return None;
        }
        RegexBuilder::new(text)
            .case_insensitive(true)
            .backtrack_limit(100_000)
            .delegate_size_limit(1 << 20)
            .build()
            .ok()
            .map(Self)
    }

    pub fn finds(&self, text: &str) -> bool {
        self.0.is_match(text).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "com\norg\nuk\nco.uk\nau\ncom.au\nexample\ntest\ngithub.io\ncn\n";

    fn near(page: &str, address: &str, how: Option<i64>) -> Option<Near> {
        near_with(page, address, how, &[])
    }

    fn near_with(
        page: &str,
        address: &str,
        how: Option<i64>,
        equal: &[Vec<String>],
    ) -> Option<Near> {
        let suffixes = Suffixes::parse(LIST);
        let page = [Page::at(page).expect("a page")];
        Matcher::new(&page, &suffixes, equal).near(address, How::of(how))
    }

    #[test]
    fn a_site_by_its_registrable_domain() {
        for address in [
            "https://github.com",
            "github.com",
            "  https://github.com/login  ",
            "http://www.github.com/",
            "https://gist.github.com/x",
            "GitHub.com",
            ".github.com",
            "https:/github.com",
            "https://github.com.",
        ] {
            assert!(near("https://github.com/login", address, None).is_some(), "{address}");
            assert!(near("https://github.com/login", address, Some(0)).is_some(), "{address}");
        }
        for address in [
            "https://github.org",
            "https://github.com.evil.example",
            "https://notgithub.com",
            "https://xn--gthub-n4a.com",
            "github",
            "",
            "https://",
            "*.github.com",
            "https://*.github.com",
            "..github.com",
            "javascript:github.com",
            "file:///github.com",
        ] {
            assert_eq!(near("https://github.com/login", address, None), None, "{address}");
        }
    }

    #[test]
    fn two_peoples_pages_at_one_host_are_two_sites() {
        assert_eq!(near("https://one.github.io/", "https://two.github.io/", None), None);
        assert_eq!(
            near("https://one.github.io/", "https://one.github.io/", None),
            Some(Near::Host)
        );
        assert_eq!(near("https://shop.co.uk/", "https://bank.co.uk/", None), None);
    }

    #[test]
    fn the_very_host_is_nearer_than_its_site() {
        assert_eq!(near("https://a.site.com/", "https://a.site.com/x", None), Some(Near::Host));
        assert_eq!(near("https://a.site.com/", "https://site.com", None), Some(Near::Site));
        assert!(Near::Host > Near::Site);
    }

    #[test]
    fn a_host_by_its_port_too() {
        assert!(near("https://nas.site.com:8443/", "https://nas.site.com:8443", Some(1)).is_some());
        assert_eq!(near("https://nas.site.com:8443/", "https://nas.site.com", Some(1)), None);
        assert_eq!(near("https://nas.site.com/", "https://www.nas.site.com", Some(1)), None);
        assert!(near("https://nas.site.com/", "https://nas.site.com:443/", Some(1)).is_some());
        assert_eq!(near("http://localhost:8080/", "localhost:8080", Some(1)), None);
        assert!(near("http://localhost:8080/", "localhost:8080", None).is_some());
        assert!(near("http://localhost:8080/", "http://localhost:8080", Some(1)).is_some());
    }

    #[test]
    fn an_address_in_numbers_is_its_own() {
        assert!(near("http://192.168.1.1/", "http://192.168.1.1", None).is_some());
        assert!(near("http://192.168.1.1/", "192.168.1.1", None).is_some());
        assert_eq!(near("http://192.168.1.1/", "http://192.168.1.10", None), None);
        assert!(near("http://[::1]:3000/", "http://[::1]:3000/x", None).is_some());
    }

    #[test]
    fn the_start_the_whole_and_a_pattern() {
        let page = "https://site.com/login?next=%2F";
        assert!(near(page, "https://site.com/login", Some(2)).is_some());
        assert_eq!(near(page, "https://site.com/admin", Some(2)), None);
        assert!(near(page, page, Some(3)).is_some());
        assert_eq!(near(page, "https://site.com/login", Some(3)), None);
        for pattern in [
            r"^https:\/\/site\.com\/.*$",
            r"^https://SITE\.com/login",
            r"^(?!.*evil).*site\.com",
            r"site\.(com|org)/",
        ] {
            assert!(near(page, pattern, Some(4)).is_some(), "{pattern}");
        }
        for pattern in [r"^http:\/\/site", r"(", r"[", r"\kx", ""] {
            assert_eq!(near(page, pattern, Some(4)), None, "{pattern}");
        }
    }

    #[test]
    fn a_pattern_that_never_ends_is_given_up() {
        let page = format!("https://site.com/{}!", "a".repeat(4000));
        let began = std::time::Instant::now();
        assert_eq!(near(&page, r"/(?:(a|aa)(?=[a!]))+$", Some(4)), None);
        assert!(began.elapsed() < std::time::Duration::from_secs(5), "{:?}", began.elapsed());
        let long = format!("site|{}", "a".repeat(LONGEST_PATTERN));
        assert_eq!(near("https://site.com/", &long, Some(4)), None);
        assert!(near("https://site.com/", &long[..LONGEST_PATTERN], Some(4)).is_some());
    }

    #[test]
    fn never_is_never_and_an_unknown_way_too() {
        for how in [Some(5), Some(6), Some(-1), Some(99)] {
            assert_eq!(near("https://site.com/", "https://site.com/", how), None);
        }
    }

    #[test]
    fn an_address_saved_as_https_is_no_page_over_http() {
        for how in [None, Some(1)] {
            assert_eq!(near("http://site.com/", "https://site.com", how), None);
            assert_eq!(near("http://site.com/", "HTTPS://site.com", how), None);
            assert_eq!(near("http://site.com/", "https:/site.com", how), None);
            assert!(near("http://site.com/", "http://site.com", how).is_some());
            assert!(near("http://site.com/", "site.com", how).is_some());
            assert!(near("https://site.com/", "http://site.com", how).is_some());
        }
    }

    #[test]
    fn domains_held_equal() {
        let equal = vec![
            vec!["google.com".to_string(), "youtube.com".to_string(), "gmail.com".to_string()],
            vec!["other.com".to_string(), "another.com".to_string()],
        ];
        let page = "https://www.youtube.com/";
        assert_eq!(near_with(page, "https://google.com", None, &equal), Some(Near::Site));
        assert_eq!(near_with(page, "https://other.com", None, &equal), None);
        // Held equal by a domain, never by a host.
        assert_eq!(near_with(page, "https://google.com", Some(1), &equal), None);
        assert_eq!(near(page, "https://google.com", None), None);
    }

    #[test]
    fn a_script_anybody_hosts_at_google_is_not_google() {
        // A dot at the end is the same host, and gets the same page.
        for page in ["https://script.google.com/x", "https://script.google.com./x"] {
            assert_eq!(near(page, "https://google.com", None), None, "{page}");
        }
        for page in ["https://mail.google.com/x", "https://mail.google.com./x"] {
            assert!(near(page, "https://google.com", None).is_some(), "{page}");
        }
        let equal = vec![vec!["google.com".to_string(), "youtube.com".to_string()]];
        assert!(
            near_with("https://script.google.com/x", "https://youtube.com", None, &equal).is_some()
        );
    }

    #[test]
    fn a_site_named_and_nothing_more_is_matched_by_its_site_alone() {
        let suffixes = Suffixes::parse(LIST);
        let page = [Page::named("github.com").expect("a page")];
        let at = Matcher::new(&page, &suffixes, &[]);
        assert!(at.near("https://github.com", How::Domain).is_some());
        assert!(at.near("https://github.com", How::Host).is_some());
        for how in [How::StartsWith, How::Exact, How::Pattern] {
            assert_eq!(at.near("https://github.com/", how), None);
        }
    }

    #[test]
    fn what_is_a_page() {
        for address in ["about:blank", "file:///etc/passwd", "moz-extension://x/y.html", "", "x"] {
            assert_eq!(Page::at(address), None, "{address}");
        }
        assert_eq!(
            Page::at("https://bücher.example/").map(|p| p.site()).as_deref(),
            Some("xn--bcher-kva.example")
        );
        assert_eq!(
            Page::at("https://site.com:8443/x").map(|p| p.site()).as_deref(),
            Some("site.com:8443")
        );
        assert!(Page::at("http://site.com/").is_some_and(|p| p.open_to_reading()));
        for safe in [
            "https://site.com/",
            "http://localhost:1/",
            "http://127.0.0.1/",
            "http://[::1]/",
            "http://a.localhost/",
        ] {
            assert!(Page::at(safe).is_some_and(|p| !p.open_to_reading()), "{safe}");
        }
    }

    #[test]
    fn a_tab_that_could_be_at_several_pages_of_a_site() {
        let suffixes = Suffixes::parse(LIST);
        let pages: Vec<Page> = ["https://a.site.com/login?x=1", "https://a.site.com/login?x=2"]
            .iter()
            .filter_map(|p| Page::at(p))
            .collect();
        let at = Matcher::new(&pages, &suffixes, &[]);
        assert_eq!(at.near("https://site.com", How::Domain), Some(Near::Site));
        assert_eq!(at.near("https://a.site.com", How::Host), Some(Near::Host));
        // What is so of every one of them, and of one alone.
        assert!(at.near("https://a.site.com/login", How::StartsWith).is_some());
        assert!(at.near(r"/login\?x=\d$", How::Pattern).is_some());
        assert_eq!(at.near("https://a.site.com/login?x=1", How::StartsWith), None);
        assert_eq!(at.near("https://a.site.com/login?x=1", How::Exact), None);
        assert_eq!(at.near(r"x=2$", How::Pattern), None);
    }

    #[test]
    fn pages_of_one_site() {
        let of = |pages: &[&str]| {
            let pages: Vec<Page> = pages.iter().filter_map(|p| Page::at(p)).collect();
            matches!(Where::among(pages.into_iter().map(Some).collect()), Where::On(_))
        };
        assert!(of(&["https://a.com/1"]) && of(&["https://a.com/1", "https://a.com/2?q"]));
        for pages in [
            &[][..],
            &["https://a.com/", "https://b.com/"],
            &["https://a.com/", "https://www.a.com/"],
            &["https://a.com/", "https://a.com:8443/"],
            &["https://a.com/", "http://a.com/"],
            &["https://a.com/", "https://a.com/", "https://b.com/"],
        ] {
            assert!(!of(pages), "{pages:?}");
        }
    }
}
