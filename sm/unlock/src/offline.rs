//! The offline key, and the SSH keys held under it until they can be
//! uploaded: from 1.5.0, for jayos-bitwarden's ssh-create and ssh-import
//! while the Bitwarden server cannot be reached.
//!
//! WHY A KEY PAIR, AND WHY ITS PRIVATE HALF IS IN THE VAULT. `bw create item`
//! sends the new item to the server before it keeps it
//! (`cipherService.createWithServer` in apps/cli/src/vault/create.command.ts
//! of bitwarden/clients, read), so a key made offline has to wait on this
//! computer. Kept in the clear it would be a private SSH key on the disk that
//! anything able to read the disk could take, with the vault locked or the
//! machine off. Encrypted to a key this program holds it would be no better,
//! since that key would be on the disk beside it. So it is sealed to the
//! public half of an X25519 pair whose private half is kept in the vault
//! itself, as an item of this package's: the private half is on the disk
//! only inside the vault's own encrypted cache, which only the vault's key
//! opens, and so a held key opens only where the vault is unlocked.
//!
//! WHY THE PUBLIC HALF IS READ FROM THE VAULT WHEN A KEY IS SEALED. The
//! public half is kept on the disk too (`offline-key`, beside the PIN's
//! record), so that the command knows without the vault whether there is an
//! offline key at all. But a file on the disk is one somebody with the disk
//! can change, and a key sealed to a public half of theirs would be theirs to
//! open. Sealing needs the vault unlocked anyway -- the key is made only from
//! an unlocked vault, offline from its local cache -- so `seal_held` is
//! handed the private half from the vault, works the public half out of it,
//! and seals to that. The file's copy has to match it, or nothing is sealed
//! and the mismatch is said ([`Failure::Changed`]): the file is never what a
//! key is sealed to, only a check that it is still what the vault says. At
//! every unlock jayos-bitwarden binds the file to the vault again
//! ([`bind`]), and a file found changed is written back from the vault and
//! said, so a change made while the vault was locked is found at the next
//! unlock even if nothing was sealed in between.
//!
//! THE FILES. The key file is JSON, `{"version":1,"id":…,"publicKey":…}`:
//! the vault item's id and the public half, base64, 0600. A held key is the
//! item `bw create item` would have been handed, its JSON sealed for
//! [`HELD`] (src/seal.rs) and written 0600 under a name the command gives
//! it. Neither holds a secret in the clear: the key file's public half is no
//! secret, and the held key is ciphertext under a key that is not on the
//! disk.

use std::collections::BTreeMap;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::{Zeroize, Zeroizing};

use crate::{files, seal};

/// What a held SSH key is sealed for: its own magic and context string, so
/// that a sealed session never opens as a held key, nor a held key as one.
pub const HELD: seal::Context =
    seal::Context { magic: b"JBH1", info: b"jayos-bitwarden held SSH key 1" };

/// The key file's format.
const VERSION: u32 = 1;

/// Why a step did not do what it was asked, each with the status the
/// program exits with, which jayos-bitwarden reads.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// Anything else: a file that could not be read or written.
    Failed(String),
    /// What was given is not what the step takes.
    Input(String),
    /// The key file does not match the private half the vault holds.
    Changed,
    /// There is no key file, so no offline key.
    NoKey,
    /// A held key that did not open: sealed to another key, or changed.
    Unopened,
}

impl Failure {
    pub fn status(&self) -> u8 {
        match self {
            Failure::Failed(_) => 1,
            Failure::Input(_) => 2,
            Failure::Changed => 11,
            Failure::NoKey => 12,
            Failure::Unopened => 13,
        }
    }

    pub fn sentence(&self) -> String {
        match self {
            Failure::Failed(why) | Failure::Input(why) => why.clone(),
            Failure::Changed => {
                "The offline key's public half on this computer is not the one the vault \
                                 holds, so nothing was sealed to it."
                    .into()
            }
            Failure::NoKey => "There is no offline key on this computer.".into(),
            Failure::Unopened => "A held SSH key did not open with the vault's offline key.".into(),
        }
    }
}

/// A new offline key pair, both halves base64: the private half for the
/// vault's item, the public half for the key file.
pub struct Pair {
    pub private: Zeroizing<String>,
    pub public: String,
}

/// A new pair, from the kernel's random source.
pub fn make() -> Result<Pair, String> {
    let secret = StaticSecret::from(crate::random::<32>()?);
    let public = public_text(&secret);
    let bytes = Zeroizing::new(secret.to_bytes());
    Ok(Pair { private: Zeroizing::new(B64.encode(*bytes)), public })
}

/// The public half of `secret`, base64.
pub fn public_text(secret: &StaticSecret) -> String {
    B64.encode(PublicKey::from(secret).as_bytes())
}

/// The private half from the first line of `input`, base64 of 32 bytes,
/// the decoding wiped once the key is made of it.
pub fn private_from(input: &[u8]) -> Result<StaticSecret, Failure> {
    let line = input.split(|b| *b == b'\n').next().unwrap_or_default();
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let bad = || Failure::Input("There was no offline key's private half on stdin.".into());
    let decoded = Zeroizing::new(B64.decode(line).map_err(|_| bad())?);
    if decoded.len() != 32 {
        return Err(bad());
    }
    let mut bytes = Zeroizing::new([0u8; 32]);
    bytes.copy_from_slice(&decoded);
    Ok(StaticSecret::from(*bytes))
}

/// An item id as bw writes them, as the command's id_ok holds one.
fn id_ok(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '-')
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyFile {
    pub version: u32,
    pub id: String,
    #[serde(rename = "publicKey")]
    pub public_key: String,
}

/// The key file, or `None` where there is none. One that does not read as
/// a key file is `Some` of nothing that matches, so that [`bind`] writes it
/// again and [`seal_held`] refuses it.
pub fn read_key(path: &Path) -> Result<Option<KeyFile>, Failure> {
    let Some(bytes) =
        files::read(path).map_err(|e| Failure::Failed(format!("{}: {e}", path.display())))?
    else {
        return Ok(None);
    };
    Ok(Some(serde_json::from_slice(&bytes).unwrap_or(KeyFile {
        version: 0,
        id: String::new(),
        public_key: String::new(),
    })))
}

/// What [`bind`] found.
#[derive(Debug, PartialEq, Eq)]
pub enum Bound {
    /// The key file was already the vault's.
    Same,
    /// There was none, and it is written now.
    Written,
    /// It was another, and is written again from the vault.
    Changed,
}

/// The key file made the vault's: `id`, and the public half of `secret`,
/// the private half the vault's item `id` holds.
pub fn bind(keyfile: &Path, id: &str, secret: &StaticSecret) -> Result<Bound, Failure> {
    if !id_ok(id) {
        return Err(Failure::Input("That is not the id of a vault item.".into()));
    }
    let want = KeyFile { version: VERSION, id: id.to_string(), public_key: public_text(secret) };
    let found = read_key(keyfile)?;
    if found.as_ref() == Some(&want) {
        return Ok(Bound::Same);
    }
    let text = serde_json::to_vec(&want).map_err(|e| Failure::Failed(e.to_string()))?;
    files::write(keyfile, &text)
        .map_err(|e| Failure::Failed(format!("{} could not be written: {e}", keyfile.display())))?;
    Ok(if found.is_none() { Bound::Written } else { Bound::Changed })
}

/// The most of an item a held key may be: an SSH key item of bw's shape is
/// a few kilobytes, an RSA key of 16384 bits about thirteen.
pub const MAX_ITEM: usize = 48 * 1024;

/// An SSH key item sealed for [`HELD`] and written to `out`: `input` is the
/// vault's private half of the offline key, a line, and then the item's
/// JSON, one object. The public half the item is sealed to is worked out of
/// that private half, never read from the key file, which has to match it.
/// `input` is wiped before this returns, whatever it returns, and nothing is
/// written where anything is refused.
pub fn seal_held(keyfile: &Path, out: &Path, input: &mut [u8]) -> Result<(), Failure> {
    let result = seal_held_from(keyfile, out, input);
    input.zeroize();
    result
}

fn seal_held_from(keyfile: &Path, out: &Path, input: &[u8]) -> Result<(), Failure> {
    let at = input.iter().position(|b| *b == b'\n').ok_or_else(|| {
        Failure::Input(
            "The offline key's private half and the item come on stdin, a line and then JSON."
                .into(),
        )
    })?;
    let secret = private_from(&input[..at])?;
    let item = &input[at + 1..];
    if item.len() > MAX_ITEM {
        return Err(Failure::Input("The item is too large to hold.".into()));
    }
    // Read through, keeping no value: only that it is one JSON object.
    if serde_json::from_slice::<BTreeMap<String, IgnoredAny>>(item).is_err() {
        return Err(Failure::Input("The item to hold is not one JSON object.".into()));
    }
    let public = public_text(&secret);
    match read_key(keyfile)? {
        None => return Err(Failure::NoKey),
        Some(kept) if kept.version != VERSION || kept.public_key != public => {
            return Err(Failure::Changed);
        }
        Some(_) => {}
    }
    if std::fs::symlink_metadata(out).is_ok() {
        return Err(Failure::Failed(format!(
            "{} is there already, so nothing was held.",
            out.display()
        )));
    }
    let sealed = seal::seal_for(&HELD, &PublicKey::from(&secret), item).map_err(Failure::Failed)?;
    files::write(out, &sealed)
        .map_err(|e| Failure::Failed(format!("{} could not be written: {e}", out.display())))
}

/// A held key's item, opened with the vault's private half.
pub fn open_held(secret: &StaticSecret, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Failure> {
    seal::open_for(&HELD, secret, sealed).map_err(|_| Failure::Unopened)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn dir() -> Dir {
        let tag = u64::from_ne_bytes(crate::random::<8>().unwrap());
        let path = std::env::temp_dir().join(format!("jayos-bitwarden-offline-{tag:016x}"));
        fs::create_dir(&path).unwrap();
        Dir(path)
    }

    const ITEM: &[u8] = br#"{"type":5,"name":"Deploy","sshKey":{"privateKey":"-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----\n","publicKey":"ssh-ed25519 AAAA","keyFingerprint":"SHA256:x"}}"#;

    fn input(private: &str, item: &[u8]) -> Vec<u8> {
        let mut out = format!("{private}\n").into_bytes();
        out.extend_from_slice(item);
        out
    }

    fn bound(d: &Dir) -> (Pair, StaticSecret, PathBuf) {
        let pair = make().unwrap();
        let secret = private_from(pair.private.as_bytes()).unwrap();
        let keyfile = d.0.join("offline-key");
        assert_eq!(bind(&keyfile, "0f0e-item", &secret), Ok(Bound::Written));
        (pair, secret, keyfile)
    }

    #[test]
    fn a_pair_made_is_one_pair() {
        let pair = make().unwrap();
        let secret = private_from(pair.private.as_bytes()).unwrap();
        assert_eq!(public_text(&secret), pair.public);
        assert_ne!(make().unwrap().public, pair.public, "each pair is new");
    }

    #[test]
    fn a_held_key_round_trips_with_the_vaults_private_half() {
        let d = dir();
        let (pair, secret, keyfile) = bound(&d);
        let out = d.0.join("held-1.sealed");
        let mut given = input(&pair.private, ITEM);
        seal_held(&keyfile, &out, &mut given).unwrap();
        let sealed = fs::read(&out).unwrap();
        assert_eq!(&sealed[..4], b"JBH1");
        assert!(!sealed.windows(4).any(|w| w == b"AAAA"), "the item is not in the file");
        assert_eq!(open_held(&secret, &sealed).unwrap().as_slice(), ITEM);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&out).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_byte_changed_in_any_part_and_a_held_key_does_not_open() {
        let d = dir();
        let (pair, secret, keyfile) = bound(&d);
        let out = d.0.join("held.sealed");
        seal_held(&keyfile, &out, &mut input(&pair.private, ITEM)).unwrap();
        let sealed = fs::read(&out).unwrap();
        // The magic, the sealing's public half, the nonce, the ciphertext and
        // the tag: every byte of every part.
        for at in 0..sealed.len() {
            let mut changed = sealed.clone();
            changed[at] ^= 0x80;
            assert_eq!(open_held(&secret, &changed), Err(Failure::Unopened), "byte {at}");
        }
        assert_eq!(open_held(&secret, &sealed[..sealed.len() - 1]), Err(Failure::Unopened));
        assert_eq!(open_held(&secret, &[]), Err(Failure::Unopened));
    }

    #[test]
    fn another_private_half_does_not_open_it() {
        let d = dir();
        let (pair, _, keyfile) = bound(&d);
        let out = d.0.join("held.sealed");
        seal_held(&keyfile, &out, &mut input(&pair.private, ITEM)).unwrap();
        let other = private_from(make().unwrap().private.as_bytes()).unwrap();
        assert_eq!(open_held(&other, &fs::read(&out).unwrap()), Err(Failure::Unopened));
    }

    #[test]
    fn a_sealed_session_and_a_held_key_never_open_as_each_other() {
        let secret = private_from(make().unwrap().private.as_bytes()).unwrap();
        let public = PublicKey::from(&secret);
        let session = seal::seal(&public, ITEM).unwrap();
        assert_eq!(open_held(&secret, &session), Err(Failure::Unopened));
        let held = seal::seal_for(&HELD, &public, ITEM).unwrap();
        assert!(seal::open(&secret, &held).is_err());
        // The magic put right is not enough: the key is derived under the
        // other context string, and the tag does not verify.
        let mut relabelled = held.clone();
        relabelled[..4].copy_from_slice(b"JBS1");
        assert!(seal::open(&secret, &relabelled).is_err());
    }

    #[test]
    fn the_context_string_is_part_of_the_key() {
        // The held key's own magic, with the session's context string: a key
        // derived under another string, so the tag does not verify.
        let secret = private_from(make().unwrap().private.as_bytes()).unwrap();
        let held = seal::seal_for(&HELD, &PublicKey::from(&secret), ITEM).unwrap();
        let other = seal::Context { magic: HELD.magic, info: seal::SESSION.info };
        assert!(seal::open_for(&other, &secret, &held).is_err());
        assert_ne!(HELD.info, seal::SESSION.info);
        assert!(seal::open_for(&HELD, &secret, &held).is_ok());
    }

    #[test]
    fn a_key_file_changed_on_the_disk_is_refused_and_nothing_is_sealed() {
        let d = dir();
        let (pair, _, keyfile) = bound(&d);
        // Somebody's own public half put in the file, so that a key sealed to
        // it would be theirs to open.
        let theirs = make().unwrap();
        fs::write(
            &keyfile,
            format!(r#"{{"version":1,"id":"0f0e-item","publicKey":"{}"}}"#, theirs.public),
        )
        .unwrap();
        let out = d.0.join("held.sealed");
        let mut given = input(&pair.private, ITEM);
        assert_eq!(seal_held(&keyfile, &out, &mut given), Err(Failure::Changed));
        assert!(!out.exists());
        assert!(given.iter().all(|b| *b == 0), "the input is wiped when refused too");
        fs::write(&keyfile, b"not json").unwrap();
        assert_eq!(
            seal_held(&keyfile, &out, &mut input(&pair.private, ITEM)),
            Err(Failure::Changed)
        );
        assert!(!out.exists());
    }

    #[test]
    fn with_no_key_file_nothing_is_held() {
        let d = dir();
        let pair = make().unwrap();
        let out = d.0.join("held.sealed");
        assert_eq!(
            seal_held(&d.0.join("offline-key"), &out, &mut input(&pair.private, ITEM)),
            Err(Failure::NoKey)
        );
        assert!(!out.exists());
    }

    #[test]
    fn the_input_is_wiped_once_it_is_sealed() {
        let d = dir();
        let (pair, _, keyfile) = bound(&d);
        let mut given = input(&pair.private, ITEM);
        seal_held(&keyfile, &d.0.join("held.sealed"), &mut given).unwrap();
        assert_eq!(given.len(), pair.private.len() + 1 + ITEM.len());
        assert!(given.iter().all(|b| *b == 0), "the private half and the item are zeros");
    }

    #[test]
    fn what_is_not_an_item_or_a_private_half_is_refused() {
        let d = dir();
        let (pair, _, keyfile) = bound(&d);
        let out = d.0.join("held.sealed");
        for item in [&b"[1,2]"[..], b"\"text\"", b"{\"a\":", b""] {
            assert!(matches!(
                seal_held(&keyfile, &out, &mut input(&pair.private, item)),
                Err(Failure::Input(_))
            ));
        }
        assert!(matches!(
            seal_held(&keyfile, &out, &mut input("AAAA", ITEM)),
            Err(Failure::Input(_))
        ));
        assert!(matches!(
            seal_held(&keyfile, &out, &mut pair.private.as_bytes().to_vec()),
            Err(Failure::Input(_))
        ));
        let mut big = input(&pair.private, b"{\"a\":\"");
        big.extend(std::iter::repeat_n(b'x', MAX_ITEM));
        big.extend_from_slice(b"\"}");
        assert!(matches!(seal_held(&keyfile, &out, &mut big), Err(Failure::Input(_))));
        assert!(!out.exists());
    }

    #[test]
    fn a_held_key_is_never_written_over_one_there() {
        let d = dir();
        let (pair, _, keyfile) = bound(&d);
        let out = d.0.join("held.sealed");
        fs::write(&out, b"somebody's").unwrap();
        assert!(matches!(
            seal_held(&keyfile, &out, &mut input(&pair.private, ITEM)),
            Err(Failure::Failed(_))
        ));
        assert_eq!(fs::read(&out).unwrap(), b"somebody's");
    }

    #[test]
    fn binding_writes_the_file_keeps_it_and_writes_a_changed_one_again() {
        let d = dir();
        let (_, secret, keyfile) = bound(&d);
        assert_eq!(bind(&keyfile, "0f0e-item", &secret), Ok(Bound::Same));
        let kept: serde_json::Value = serde_json::from_slice(&fs::read(&keyfile).unwrap()).unwrap();
        assert_eq!(kept["id"], "0f0e-item");
        assert_eq!(kept["publicKey"], public_text(&secret));
        assert_eq!(
            kept.as_object().unwrap().len(),
            3,
            "an id and a public half, and nothing secret"
        );
        fs::write(&keyfile, br#"{"version":1,"id":"0f0e-item","publicKey":"c29tZWJvZHk="}"#)
            .unwrap();
        assert_eq!(bind(&keyfile, "0f0e-item", &secret), Ok(Bound::Changed));
        assert_eq!(bind(&keyfile, "0f0e-item", &secret), Ok(Bound::Same));
        assert_eq!(bind(&keyfile, "another-item", &secret), Ok(Bound::Changed));
        assert!(matches!(bind(&keyfile, "-rf", &secret), Err(Failure::Input(_))));
        assert!(matches!(bind(&keyfile, "../x", &secret), Err(Failure::Input(_))));
    }

    #[test]
    fn a_private_half_is_32_bytes_of_base64() {
        assert!(private_from(B64.encode([7u8; 32]).as_bytes()).is_ok());
        assert!(private_from(format!("{}\r\nrest", B64.encode([7u8; 32])).as_bytes()).is_ok());
        assert!(private_from(B64.encode([7u8; 31]).as_bytes()).is_err());
        assert!(private_from(b"not base64!").is_err());
        assert!(private_from(b"").is_err());
    }
}
