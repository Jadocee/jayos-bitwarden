//! The registrable domain of a host, by the public suffix list: the part a
//! person registers, `example.co.uk` of `www.example.co.uk`, which is what
//! Bitwarden matches an address by unless its item says otherwise.
//!
//! The list is the publicsuffix-list package's, which this one depends on,
//! read as it stands at each run rather than built in, so that it is as new as
//! the machine's packages. Its private section counts, as it does for
//! Bitwarden: `a.github.io` and `b.github.io` are two people's.

use std::collections::HashSet;
use std::path::Path;

/// Where the publicsuffix-list package puts it.
pub const LIST: &str = "/usr/share/publicsuffix/public_suffix_list.dat";

/// The most of it that is read: the list is a quarter of a megabyte.
const MOST: u64 = 4 * 1024 * 1024;

/// The rules, each host-shaped and in its ASCII form.
#[derive(Default)]
pub struct Suffixes {
    rules: HashSet<String>,
}

impl Suffixes {
    /// The list at `path`, or None where there is none to read, which leaves
    /// every host its own and matches nothing across two.
    pub fn read(path: &Path) -> Option<Self> {
        let size = std::fs::metadata(path).ok()?.len();
        if size > MOST {
            return None;
        }
        let list = Self::parse(&std::fs::read_to_string(path).ok()?);
        if list.rules.is_empty() { None } else { Some(list) }
    }

    pub fn parse(text: &str) -> Self {
        let mut rules = HashSet::new();
        for line in text.lines() {
            // A rule is a line's first word, and a comment is a line of its own.
            let Some(rule) = line.split_whitespace().next() else { continue };
            if rule.starts_with("//") {
                continue;
            }
            // `!` and `*.` are kept as they are, and the host after them put
            // in the form an address has it in.
            let (mark, host) = match rule {
                r if r.starts_with('!') => ("!", &r[1..]),
                r if r.starts_with("*.") => ("*.", &r[2..]),
                r => ("", r),
            };
            if let Some(host) = ascii(host) {
                rules.insert(format!("{mark}{host}"));
            }
        }
        Self { rules }
    }

    /// How many labels at the end of `labels` are the public suffix. A host
    /// no rule names has its last label for one, as the list says.
    fn suffix(&self, labels: &[&str]) -> usize {
        let mut longest = 1;
        for at in 0..labels.len() {
            let host = labels[at..].join(".");
            let long = labels.len() - at;
            // An exception is the host itself, whose suffix is one label less.
            if self.rules.contains(&format!("!{host}")) {
                return long - 1;
            }
            if self.rules.contains(&host) {
                longest = longest.max(long);
            }
            if at > 0 && self.rules.contains(&format!("*.{host}")) {
                longest = longest.max(long + 1);
            }
        }
        longest
    }

    /// Whether a rule of the list names `label` as a top-level domain, for a
    /// word of a title that is shaped like a host.
    pub fn knows(&self, label: &str) -> bool {
        self.rules.contains(label) || self.rules.contains(&format!("*.{label}"))
    }

    /// The domain a person registers, or None for a host that is a public
    /// suffix itself, or one label alone.
    pub fn registrable(&self, host: &str) -> Option<String> {
        let labels: Vec<&str> = host.split('.').collect();
        if labels.iter().any(|l| l.is_empty()) {
            return None;
        }
        let suffix = self.suffix(&labels);
        if labels.len() <= suffix {
            return None;
        }
        Some(labels[labels.len() - suffix - 1..].join("."))
    }
}

/// A host in lower case and its ASCII form, or None for what is no host.
fn ascii(host: &str) -> Option<String> {
    if host.is_ascii() {
        return Some(host.to_ascii_lowercase());
    }
    match url::Host::parse(host) {
        Ok(url::Host::Domain(name)) => Some(name),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOME: &str = "// ===BEGIN ICANN DOMAINS===\n\ncom\nuk\nco.uk\nau\ncom.au\njp\n*.kawasaki.jp\n\
        !city.kawasaki.jp\n*.ck\n!www.ck\ncn\n公司.cn\n// ===BEGIN PRIVATE DOMAINS===\ngithub.io\nblogspot.com\n";

    fn of(host: &str) -> Option<String> {
        Suffixes::parse(SOME).registrable(host)
    }

    #[test]
    fn what_a_person_registers() {
        assert_eq!(of("example.com").as_deref(), Some("example.com"));
        assert_eq!(of("a.b.example.com").as_deref(), Some("example.com"));
        assert_eq!(of("www.example.co.uk").as_deref(), Some("example.co.uk"));
        assert_eq!(of("example.uk").as_deref(), Some("example.uk"));
        assert_eq!(of("shop.example.com.au").as_deref(), Some("example.com.au"));
    }

    #[test]
    fn a_suffix_is_nobodys() {
        for host in ["com", "co.uk", "github.io", "kawasaki.jp.", "", ".com", "a..com"] {
            assert_eq!(of(host), None, "{host}");
        }
    }

    #[test]
    fn a_private_suffix_keeps_two_people_apart() {
        assert_eq!(of("one.github.io").as_deref(), Some("one.github.io"));
        assert_eq!(of("deep.one.github.io").as_deref(), Some("one.github.io"));
    }

    #[test]
    fn a_wildcard_and_its_exception() {
        assert_eq!(of("a.b.kawasaki.jp").as_deref(), Some("a.b.kawasaki.jp"));
        assert_eq!(of("b.kawasaki.jp"), None);
        assert_eq!(of("city.kawasaki.jp").as_deref(), Some("city.kawasaki.jp"));
        assert_eq!(of("www.city.kawasaki.jp").as_deref(), Some("city.kawasaki.jp"));
        assert_eq!(of("www.ck").as_deref(), Some("www.ck"));
        assert_eq!(of("a.www.ck").as_deref(), Some("www.ck"));
    }

    #[test]
    fn a_rule_in_another_script_is_matched_by_its_ascii_form() {
        assert_eq!(of("example.xn--55qx5d.cn").as_deref(), Some("example.xn--55qx5d.cn"));
        assert_eq!(of("a.example.xn--55qx5d.cn").as_deref(), Some("example.xn--55qx5d.cn"));
    }

    #[test]
    fn a_name_no_rule_has_ends_in_a_suffix_of_one_label() {
        assert_eq!(of("nas.home.arpa").as_deref(), Some("home.arpa"));
        assert_eq!(of("intranet"), None);
    }
}
