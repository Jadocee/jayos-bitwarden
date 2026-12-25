//! The domains Bitwarden holds equal, `google.com` and `youtube.com`: its own
//! lists and any the person made in the web vault. bw keeps both in its data
//! file, beside the vault it keeps encrypted there, as each sync brought them.
//!
//! That one list is parsed out of the file and the rest of it let go. A file
//! that is not there, or not as this reads it, holds none equal, and an item
//! is then its own site's alone.

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;
use serde::de::IgnoredAny;

/// The most of it that is read: a vault of thousands is a tenth of it.
const MOST: u64 = 128 * 1024 * 1024;

pub fn read(path: &Path) -> Vec<Vec<String>> {
    match std::fs::metadata(path) {
        Ok(about) if about.is_file() && about.len() <= MOST => {}
        _ => return Vec::new(),
    }
    std::fs::read(path).ok().and_then(|text| parse(&text)).unwrap_or_default()
}

/// The lists of the account that is signed in: `global_account_activeAccountId`
/// names it, and `user_<id>_domainSettings_equivalentDomains` holds them.
fn parse(text: &[u8]) -> Option<Vec<Vec<String>>> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Kept {
        Lists(Vec<Vec<String>>),
        Id(String),
        Other(IgnoredAny),
    }

    // Each key read on its own, and only the values of the two that matter
    // kept: the rest of the file is the vault and the account's tokens.
    struct Two(Option<String>, HashMap<String, Vec<Vec<String>>>);
    impl<'de> Deserialize<'de> for Two {
        fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
            struct Keys;
            impl<'de> serde::de::Visitor<'de> for Keys {
                type Value = Two;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("bw's data")
                }
                fn visit_map<M: serde::de::MapAccess<'de>>(
                    self,
                    mut map: M,
                ) -> Result<Two, M::Error> {
                    let mut two = Two(None, HashMap::new());
                    while let Some(key) = map.next_key::<String>()? {
                        if key == "global_account_activeAccountId" {
                            if let Kept::Id(id) = map.next_value()? {
                                two.0 = Some(id);
                            }
                        } else if key.ends_with("_domainSettings_equivalentDomains") {
                            if let Kept::Lists(lists) = map.next_value()? {
                                two.1.insert(key, lists);
                            }
                        } else {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                    Ok(two)
                }
            }
            from.deserialize_map(Keys)
        }
    }

    let mut two: Two = serde_json::from_slice(text).ok()?;
    let mut lists = two.1.remove(&format!("user_{}_domainSettings_equivalentDomains", two.0?))?;
    for list in &mut lists {
        for domain in list.iter_mut() {
            domain.make_ascii_lowercase();
        }
    }
    Some(lists)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signed_in_accounts_lists() {
        let file = br#"{"global_account_activeAccountId":"u1","user_u2_domainSettings_equivalentDomains":[["x.com","y.com"]],
            "user_u1_token_accessToken":"t","user_u1_ciphers_ciphers":{"a":{"name":"2.x"}},
            "user_u1_domainSettings_equivalentDomains":[["Google.com","youtube.com"],["a.com"]]}"#;
        assert_eq!(
            parse(file),
            Some(vec![
                vec!["google.com".to_string(), "youtube.com".to_string()],
                vec!["a.com".to_string()]
            ])
        );
    }

    #[test]
    fn a_file_that_does_not_say_holds_none_equal() {
        for text in [
            &b"{}"[..],
            b"",
            b"[]",
            br#"{"global_account_activeAccountId":"u1"}"#,
            br#"{"global_account_activeAccountId":null,"user_u1_domainSettings_equivalentDomains":[["a.com"]]}"#,
            br#"{"global_account_activeAccountId":"u1","user_u1_domainSettings_equivalentDomains":null}"#,
            br#"{"global_account_activeAccountId":"u1","user_u1_domainSettings_equivalentDomains":{"a":1}}"#,
        ] {
            assert_eq!(parse(text), None, "{}", String::from_utf8_lossy(text));
        }
        assert!(read(Path::new("/nowhere/at/all")).is_empty());
        assert!(read(Path::new("/")).is_empty());
    }
}
