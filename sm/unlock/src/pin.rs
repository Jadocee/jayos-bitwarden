//! The PIN: its record, the attempt count beside it, and the three steps
//! that use them -- a PIN set, a session sealed, a session opened.
//!
//! THE RECORD, `$STATE/quickshell/bitwarden/pin`, is JSON:
//!
//!   {"version":1,"kdf":"argon2id","memoryKiB":…,"iterations":…,
//!    "parallelism":…,"salt":…,"nonce":…,"privateKey":…,"publicKey":…}
//!
//! salt, nonce and the two keys base64. privateKey is the X25519 key pair's
//! private half encrypted with XChaCha20-Poly1305 under the 32 bytes Argon2id
//! makes of the PIN and the salt at the record's own cost, so that a cost
//! raised in a later release reads every record made before it; a record
//! made at less than [`COST`] is made again at it, under the same key pair,
//! the next time its PIN opens it. The cost, the salt and the public half are
//! the cipher's associated data: a record with any of them changed does not
//! open, and is counted as a wrong PIN, since the two cannot be told apart.
//!
//! THE COUNT, `pin-tries` beside it, is the wrong PINs in a row, written
//! BEFORE the PIN is tried and cleared after it opened, so that a run killed
//! while Argon2 works -- the way to try a PIN for free, were the count written
//! after -- has spent its try. At the limit the sealed session is wiped, not
//! the record: the master password is then needed once, which seals the next
//! session to the same record. Every seal clears the count, since a seal
//! follows every unlock, whichever way it came.

use std::path::Path;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::{Zeroize, Zeroizing};

use crate::{files, seal};

/// Argon2id's cost for a new record: 192 MiB of memory, three passes, one
/// lane. RFC 9106's second recommended option is 64 MiB and three passes,
/// and this is three times its memory: a PIN is short, so every guess has to
/// cost what a person waiting for the vault can bear, which is about half a
/// second. pin-set at this cost took 0.46 to 0.56 s, the program's start
/// included, over five runs on a 2.3 GHz Xeon; 128 MiB took 0.31 to 0.38 s
/// and 256 MiB 0.61 to 0.66 s. A laptop's core is about as fast, and its
/// memory, which Argon2 is bound by, no faster. One lane, because argon2
/// without its `parallel` feature fills lanes one after another, so a second
/// would cost the person its time and a guesser nothing more. Kept in every
/// record, so it can be raised (above).
pub const COST: Cost = Cost { memory_kib: 192 * 1024, iterations: 3, parallelism: 1 };

// The floor every new record is held to, RFC 9106's second option, checked
// when the program is built: a COST lowered under it does not compile.
const _: () =
    assert!(COST.memory_kib >= 64 * 1024 && COST.iterations >= 3 && COST.parallelism == 1);

/// The most a record may ask of Argon2: past this a record is unreadable
/// rather than a reason to hold 4 GiB or derive for minutes.
const MOST: Cost = Cost { memory_kib: 4 * 1024 * 1024, iterations: 64, parallelism: 16 };

/// A PIN's length, in characters.
pub const SHORTEST: usize = 4;
pub const LONGEST: usize = 64;

/// The cost Argon2id is run at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl Cost {
    fn below(&self, other: &Cost) -> bool {
        self.memory_kib < other.memory_kib
            || self.iterations < other.iterations
            || self.parallelism < other.parallelism
    }
}

/// Why a step did not do what it was asked, each with the status the
/// program exits with, which jayos-bitwarden reads.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// What was given is not what the step takes: a PIN of the wrong length.
    Input(String),
    /// There is no PIN record.
    NoRecord,
    /// There is no sealed session to open.
    NoSealed,
    /// The PIN was wrong for the last time allowed, and the sealed session
    /// is wiped.
    Spent,
    /// The PIN was wrong, and this many tries are left.
    Wrong(u32),
    /// The PIN was right, but the sealed session did not open, and is wiped.
    Unsealable,
    /// Anything else: a file that could not be read or written.
    Failed(String),
}

impl Failure {
    pub fn status(&self) -> u8 {
        match self {
            Failure::Failed(_) => 1,
            Failure::Input(_) => 2,
            Failure::NoRecord => 3,
            Failure::NoSealed => 4,
            Failure::Spent => 5,
            Failure::Wrong(_) => 6,
            Failure::Unsealable => 7,
        }
    }

    pub fn sentence(&self) -> String {
        match self {
            Failure::Input(why) | Failure::Failed(why) => why.clone(),
            Failure::NoRecord => "There is no PIN set.".into(),
            Failure::NoSealed => "There is no session sealed to the PIN.".into(),
            Failure::Spent => "Too many wrong PINs, so the sealed session is wiped.".into(),
            Failure::Wrong(1) => "That is not the PIN. One try is left.".into(),
            Failure::Wrong(left) => format!("That is not the PIN. {left} tries are left."),
            Failure::Unsealable => {
                "The PIN was right, but the session sealed to it did not open, so it is wiped."
                    .into()
            }
        }
    }
}

/// The PIN, as given on stdin: the first line, without its newline. Between
/// [`SHORTEST`] and [`LONGEST`] characters, none of them a control
/// character, which a PIN typed into a box never has and a paste gone wrong
/// does. The bytes are the PIN Argon2 is given, so `1234` and `１２３４` are
/// two PINs.
pub fn pin_from(stdin: &[u8]) -> Result<Zeroizing<Vec<u8>>, Failure> {
    let line = stdin.split(|b| *b == b'\n').next().unwrap_or_default();
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let pin = Zeroizing::new(line.to_vec());
    let text =
        std::str::from_utf8(&pin).map_err(|_| Failure::Input("The PIN has to be text.".into()))?;
    let length = text.chars().count();
    if !(SHORTEST..=LONGEST).contains(&length) || text.chars().any(char::is_control) {
        return Err(Failure::Input(format!(
            "A PIN is {SHORTEST} to {LONGEST} characters, none of them a control character."
        )));
    }
    Ok(pin)
}

/// The record, as kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub version: u32,
    pub kdf: String,
    #[serde(rename = "memoryKiB")]
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
    pub salt: String,
    pub nonce: String,
    #[serde(rename = "privateKey")]
    pub private_key: String,
    #[serde(rename = "publicKey")]
    pub public_key: String,
}

fn derive(pin: &[u8], salt: &[u8], cost: Cost) -> Result<Zeroizing<[u8; 32]>, Failure> {
    let params = Params::new(cost.memory_kib, cost.iterations, cost.parallelism, Some(32))
        .map_err(|e| Failure::Failed(format!("Argon2 refused the record's cost: {e}")))?;
    // The memory Argon2 fills is the caller's, so that it is zeroed when it
    // goes: what argon2 allocates itself it frees as it was left.
    let mut memory = Zeroizing::new(vec![Block::new(); params.block_count()]);
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(pin, salt, key.as_mut(), &mut memory[..])
        .map_err(|e| Failure::Failed(format!("Argon2 could not derive the key: {e}")))?;
    Ok(key)
}

fn decode<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut bytes = Zeroizing::new(B64.decode(text).ok()?);
    let out: [u8; N] = bytes.as_slice().try_into().ok()?;
    bytes.zeroize();
    Some(out)
}

impl Record {
    fn cost(&self) -> Cost {
        Cost {
            memory_kib: self.memory_kib,
            iterations: self.iterations,
            parallelism: self.parallelism,
        }
    }

    /// The associated data: everything but the encrypted half and its nonce.
    fn aad(&self) -> Vec<u8> {
        format!(
            "jayos-bitwarden pin {} {} {} {} {} {} {}",
            self.version,
            self.kdf,
            self.memory_kib,
            self.iterations,
            self.parallelism,
            self.salt,
            self.public_key
        )
        .into_bytes()
    }

    /// A record of `secret`, under `pin` at `cost`, with a salt and a nonce
    /// of its own.
    pub fn make(pin: &[u8], secret: &StaticSecret, cost: Cost) -> Result<Record, Failure> {
        let salt = crate::random::<16>().map_err(Failure::Failed)?;
        let nonce = crate::random::<24>().map_err(Failure::Failed)?;
        let mut record = Record {
            version: 1,
            kdf: "argon2id".into(),
            memory_kib: cost.memory_kib,
            iterations: cost.iterations,
            parallelism: cost.parallelism,
            salt: B64.encode(salt),
            nonce: B64.encode(nonce),
            private_key: String::new(),
            public_key: B64.encode(PublicKey::from(secret).as_bytes()),
        };
        let key = derive(pin, &salt, cost)?;
        let aad = record.aad();
        let sealed = XChaCha20Poly1305::new(&(*key).into())
            .encrypt(&XNonce::from(nonce), Payload { msg: secret.as_bytes(), aad: &aad })
            .map_err(|_| Failure::Failed("The PIN's key could not be encrypted.".into()))?;
        record.private_key = B64.encode(sealed);
        Ok(record)
    }

    /// The public half, which needs no PIN.
    pub fn public(&self) -> Result<PublicKey, Failure> {
        decode::<32>(&self.public_key)
            .map(PublicKey::from)
            .ok_or_else(|| Failure::Failed("The PIN record is not one this program reads.".into()))
    }

    fn readable(&self) -> bool {
        let cost = self.cost();
        self.version == 1
            && self.kdf == "argon2id"
            && (1..=MOST.parallelism).contains(&cost.parallelism)
            && (1..=MOST.iterations).contains(&cost.iterations)
            && (8 * cost.parallelism..=MOST.memory_kib).contains(&cost.memory_kib)
            && decode::<16>(&self.salt).is_some()
            && decode::<24>(&self.nonce).is_some()
            && decode::<48>(&self.private_key).is_some()
            && decode::<32>(&self.public_key).is_some()
    }

    /// The private half, opened with `pin`: `Wrong(0)` where the PIN does not
    /// open it, the count being the caller's.
    pub fn open(&self, pin: &[u8]) -> Result<StaticSecret, Failure> {
        if !self.readable() {
            return Err(Failure::Failed("The PIN record is not one this program reads.".into()));
        }
        let salt = decode::<16>(&self.salt).unwrap_or_default();
        let nonce = decode::<24>(&self.nonce).unwrap_or_default();
        let sealed = decode::<48>(&self.private_key).unwrap_or([0; 48]);
        let key = derive(pin, &salt, self.cost())?;
        let aad = self.aad();
        let opened = Zeroizing::new(
            XChaCha20Poly1305::new(&(*key).into())
                .decrypt(&XNonce::from(nonce), Payload { msg: &sealed, aad: &aad })
                .map_err(|_| Failure::Wrong(0))?,
        );
        let bytes: [u8; 32] = opened.as_slice().try_into().map_err(|_| Failure::Wrong(0))?;
        let secret = StaticSecret::from(bytes);
        if PublicKey::from(&secret) != self.public()? {
            return Err(Failure::Wrong(0));
        }
        Ok(secret)
    }

    pub fn load(path: &Path) -> Result<Record, Failure> {
        let bytes = files::read(path)
            .map_err(|e| Failure::Failed(format!("The PIN record could not be read: {e}")))?
            .ok_or(Failure::NoRecord)?;
        serde_json::from_slice(&bytes)
            .map_err(|_| Failure::Failed("The PIN record is not one this program reads.".into()))
    }

    fn save(&self, path: &Path) -> Result<(), Failure> {
        let text =
            Zeroizing::new(serde_json::to_vec(self).map_err(|e| Failure::Failed(format!("{e}")))?);
        files::write(path, &text)
            .map_err(|e| Failure::Failed(format!("The PIN record could not be written: {e}")))
    }
}

/// The wrong PINs in a row the count file says. None is none; a file that
/// does not hold a number is read as every try spent, so that writing
/// nonsense into it never buys tries.
pub fn spent(tries: &Path) -> u32 {
    match files::read(tries) {
        Ok(None) => 0,
        Ok(Some(bytes)) => std::str::from_utf8(&bytes)
            .ok()
            .and_then(|t| t.trim().parse::<u32>().ok())
            .unwrap_or(u32::MAX),
        Err(_) => u32::MAX,
    }
}

fn count(tries: &Path, n: u32) -> Result<(), Failure> {
    files::write(tries, format!("{n}\n").as_bytes())
        .map_err(|e| Failure::Failed(format!("The wrong PINs could not be counted: {e}")))
}

fn clear(tries: &Path) -> Result<(), Failure> {
    files::wipe(tries)
        .map_err(|e| Failure::Failed(format!("The wrong PINs could not be cleared: {e}")))
}

/// pin-set: a new key pair under `pin`, its record written over any before
/// it, and the count cleared. The session is sealed after it, by [`seal`].
pub fn set(record: &Path, tries: &Path, pin: &[u8], cost: Cost) -> Result<(), Failure> {
    let secret = StaticSecret::from(crate::random::<32>().map_err(Failure::Failed)?);
    Record::make(pin, &secret, cost)?.save(record)?;
    clear(tries)
}

/// seal: `session` sealed to the record's public half and written to
/// `sealed`, and the count cleared, since a seal follows an unlock.
pub fn seal(record: &Path, sealed: &Path, tries: &Path, session: &[u8]) -> Result<(), Failure> {
    let public = Record::load(record)?.public()?;
    let bytes = seal::seal(&public, session).map_err(Failure::Failed)?;
    files::write(sealed, &bytes)
        .map_err(|e| Failure::Failed(format!("The sealed session could not be written: {e}")))?;
    clear(tries)
}

/// open: the session sealed to the record, opened with `pin`, with at most
/// `limit` wrong PINs in a row (the module's comment says how they are
/// counted); a record made below `cost` made again at it.
pub fn open(
    record: &Path,
    sealed: &Path,
    tries: &Path,
    pin: &[u8],
    limit: u32,
    cost: Cost,
) -> Result<Zeroizing<Vec<u8>>, Failure> {
    let kept = Record::load(record)?;
    let Some(sealed_bytes) = files::read(sealed)
        .map_err(|e| Failure::Failed(format!("The sealed session could not be read: {e}")))?
    else {
        return Err(Failure::NoSealed);
    };
    let before = spent(tries);
    if before >= limit {
        let _ = files::wipe(sealed);
        return Err(Failure::Spent);
    }
    count(tries, before + 1)?;
    let secret = match kept.open(pin) {
        Ok(secret) => secret,
        Err(Failure::Wrong(_)) if before + 1 >= limit => {
            let _ = files::wipe(sealed);
            return Err(Failure::Spent);
        }
        Err(Failure::Wrong(_)) => return Err(Failure::Wrong(limit - before - 1)),
        Err(other) => return Err(other),
    };
    clear(tries)?;
    let Ok(session) = seal::open(&secret, &sealed_bytes) else {
        let _ = files::wipe(sealed);
        return Err(Failure::Unsealable);
    };
    if kept.cost().below(&cost) {
        // Best done now, while the PIN is here; a record that could not be
        // written again still opens at its old cost next time.
        if let Ok(again) = Record::make(pin, &secret, cost) {
            let _ = again.save(record);
        }
    }
    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// The least Argon2 takes, so that a test derives in a moment; the cost
    /// the program uses is held by its own test below.
    const CHEAP: Cost = Cost { memory_kib: 8, iterations: 1, parallelism: 1 };

    struct Dir(std::path::PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn dir() -> Dir {
        let tag = u64::from_ne_bytes(crate::random::<8>().unwrap());
        let path = std::env::temp_dir().join(format!("jayos-bitwarden-unlock-{tag:016x}"));
        fs::create_dir(&path).unwrap();
        Dir(path)
    }

    #[test]
    fn a_pin_is_four_to_sixty_four_characters_of_its_first_line() {
        assert_eq!(pin_from(b"1234\n").unwrap().as_slice(), b"1234");
        assert_eq!(pin_from(b"1234\r\nrest").unwrap().as_slice(), b"1234");
        assert_eq!(pin_from("ññññ".as_bytes()).unwrap().as_slice(), "ññññ".as_bytes());
        assert!(pin_from(b"123\n").is_err());
        assert!(pin_from(b"").is_err());
        assert!(pin_from(&[b'1'; 65]).is_err());
        assert!(pin_from(&[b'1'; 64]).is_ok());
        assert!(pin_from(b"12\t34").is_err());
        assert!(pin_from(&[0xff, 0xfe, 0x31, 0x32]).is_err());
    }

    #[test]
    fn a_session_sealed_with_no_pin_opens_with_the_pin() {
        let d = dir();
        let (record, sealed, tries) = (d.0.join("pin"), d.0.join("sealed"), d.0.join("tries"));
        set(&record, &tries, b"2468", CHEAP).unwrap();
        seal(&record, &sealed, &tries, b"session-one").unwrap();
        assert_eq!(
            open(&record, &sealed, &tries, b"2468", 5, CHEAP).unwrap().as_slice(),
            b"session-one"
        );
        // A new session, sealed with no PIN, replaces the old one.
        seal(&record, &sealed, &tries, b"session-two").unwrap();
        assert_eq!(
            open(&record, &sealed, &tries, b"2468", 5, CHEAP).unwrap().as_slice(),
            b"session-two"
        );
    }

    #[test]
    fn the_record_keeps_its_cost_and_no_secret() {
        let d = dir();
        let (record, tries) = (d.0.join("pin"), d.0.join("tries"));
        set(&record, &tries, b"2468", CHEAP).unwrap();
        let text = fs::read_to_string(&record).unwrap();
        let kept: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(kept["kdf"], "argon2id");
        assert_eq!(kept["memoryKiB"], 8);
        assert_eq!(kept["iterations"], 1);
        assert_eq!(kept["parallelism"], 1);
        assert_eq!(B64.decode(kept["salt"].as_str().unwrap()).unwrap().len(), 16);
        assert!(!text.contains("2468"));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&record).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_wrong_pin_is_counted_and_five_wipe_the_sealed_session_and_not_the_record() {
        let d = dir();
        let (record, sealed, tries) = (d.0.join("pin"), d.0.join("sealed"), d.0.join("tries"));
        set(&record, &tries, b"2468", CHEAP).unwrap();
        seal(&record, &sealed, &tries, b"session").unwrap();
        for left in (1..5).rev() {
            assert_eq!(
                open(&record, &sealed, &tries, b"1357", 5, CHEAP),
                Err(Failure::Wrong(left))
            );
            assert_eq!(spent(&tries), 5 - left);
        }
        assert_eq!(open(&record, &sealed, &tries, b"1357", 5, CHEAP), Err(Failure::Spent));
        assert!(!sealed.exists());
        assert!(record.exists());
        // The right PIN now has nothing to open.
        assert_eq!(open(&record, &sealed, &tries, b"2468", 5, CHEAP), Err(Failure::NoSealed));
        // A seal, which follows the master password, arms it again.
        seal(&record, &sealed, &tries, b"session-again").unwrap();
        assert_eq!(spent(&tries), 0);
        assert_eq!(
            open(&record, &sealed, &tries, b"2468", 5, CHEAP).unwrap().as_slice(),
            b"session-again"
        );
    }

    #[test]
    fn a_right_pin_clears_the_count() {
        let d = dir();
        let (record, sealed, tries) = (d.0.join("pin"), d.0.join("sealed"), d.0.join("tries"));
        set(&record, &tries, b"2468", CHEAP).unwrap();
        seal(&record, &sealed, &tries, b"session").unwrap();
        assert_eq!(open(&record, &sealed, &tries, b"0000", 5, CHEAP), Err(Failure::Wrong(4)));
        assert_eq!(open(&record, &sealed, &tries, b"0000", 5, CHEAP), Err(Failure::Wrong(3)));
        assert!(open(&record, &sealed, &tries, b"2468", 5, CHEAP).is_ok());
        assert_eq!(spent(&tries), 0);
        assert!(!tries.exists());
        assert_eq!(open(&record, &sealed, &tries, b"0000", 5, CHEAP), Err(Failure::Wrong(4)));
    }

    #[test]
    fn the_count_is_spent_before_the_pin_is_tried() {
        // A count that says four is the last try: a wrong PIN wipes, and a
        // count file that holds no number buys nothing.
        let d = dir();
        let (record, sealed, tries) = (d.0.join("pin"), d.0.join("sealed"), d.0.join("tries"));
        set(&record, &tries, b"2468", CHEAP).unwrap();
        seal(&record, &sealed, &tries, b"session").unwrap();
        fs::write(&tries, "4\n").unwrap();
        assert_eq!(open(&record, &sealed, &tries, b"0000", 5, CHEAP), Err(Failure::Spent));
        seal(&record, &sealed, &tries, b"session").unwrap();
        fs::write(&tries, "plenty\n").unwrap();
        assert_eq!(open(&record, &sealed, &tries, b"2468", 5, CHEAP), Err(Failure::Spent));
        assert!(!sealed.exists());
    }

    #[test]
    fn a_try_is_counted_before_argon2_runs() {
        // A derivation that never ends, as a run killed while Argon2 works
        // ends, has spent its try: here, a record whose cost Argon2 refuses,
        // which fails where the derivation would have run.
        let d = dir();
        let (record, sealed, tries) = (d.0.join("pin"), d.0.join("sealed"), d.0.join("tries"));
        set(&record, &tries, b"2468", CHEAP).unwrap();
        seal(&record, &sealed, &tries, b"session").unwrap();
        let kept = Record::load(&record).unwrap();
        Record { memory_kib: 7, ..kept }.save(&record).unwrap();
        assert!(matches!(
            open(&record, &sealed, &tries, b"2468", 5, CHEAP),
            Err(Failure::Failed(_))
        ));
        assert_eq!(spent(&tries), 1);
    }

    #[test]
    fn a_record_changed_anywhere_does_not_open() {
        let d = dir();
        let (record, tries) = (d.0.join("pin"), d.0.join("tries"));
        set(&record, &tries, b"2468", CHEAP).unwrap();
        let kept = Record::load(&record).unwrap();
        assert!(kept.open(b"2468").is_ok());
        let other_salt = B64.encode([7u8; 16]);
        let other_key = B64.encode(PublicKey::from(&StaticSecret::from([9u8; 32])).as_bytes());
        for changed in [
            Record { memory_kib: 16, ..kept.clone() },
            Record { iterations: 2, ..kept.clone() },
            Record { salt: other_salt, ..kept.clone() },
            Record { public_key: other_key, ..kept.clone() },
        ] {
            assert_eq!(changed.open(b"2468").err(), Some(Failure::Wrong(0)), "{changed:?}");
        }
        let mut bytes = B64.decode(&kept.private_key).unwrap();
        bytes[0] ^= 1;
        let flipped = Record { private_key: B64.encode(bytes), ..kept.clone() };
        assert_eq!(flipped.open(b"2468").err(), Some(Failure::Wrong(0)));
        // And one past what this reads is not tried at all.
        let greedy = Record { memory_kib: MOST.memory_kib + 1, ..kept.clone() };
        assert!(matches!(greedy.open(b"2468"), Err(Failure::Failed(_))));
        let other = Record { version: 2, ..kept };
        assert!(matches!(other.open(b"2468"), Err(Failure::Failed(_))));
    }

    #[test]
    fn a_sealed_session_that_does_not_open_is_wiped_and_the_pin_counted_right() {
        let d = dir();
        let (record, sealed, tries) = (d.0.join("pin"), d.0.join("sealed"), d.0.join("tries"));
        set(&record, &tries, b"2468", CHEAP).unwrap();
        seal(&record, &sealed, &tries, b"session").unwrap();
        // Sealed to the record before this one.
        set(&record, &tries, b"2468", CHEAP).unwrap();
        assert_eq!(open(&record, &sealed, &tries, b"2468", 5, CHEAP), Err(Failure::Unsealable));
        assert!(!sealed.exists());
        assert_eq!(spent(&tries), 0);
    }

    #[test]
    fn no_record_and_no_sealed_session_are_said_and_spend_nothing() {
        let d = dir();
        let (record, sealed, tries) = (d.0.join("pin"), d.0.join("sealed"), d.0.join("tries"));
        assert_eq!(open(&record, &sealed, &tries, b"2468", 5, CHEAP), Err(Failure::NoRecord));
        assert_eq!(seal(&record, &sealed, &tries, b"s"), Err(Failure::NoRecord));
        set(&record, &tries, b"2468", CHEAP).unwrap();
        assert_eq!(open(&record, &sealed, &tries, b"0000", 5, CHEAP), Err(Failure::NoSealed));
        assert_eq!(spent(&tries), 0);
    }

    #[test]
    fn a_record_below_the_cost_is_made_again_at_it_under_the_same_key() {
        let d = dir();
        let (record, sealed, tries) = (d.0.join("pin"), d.0.join("sealed"), d.0.join("tries"));
        set(&record, &tries, b"2468", CHEAP).unwrap();
        seal(&record, &sealed, &tries, b"session").unwrap();
        let before = Record::load(&record).unwrap();
        let raised = Cost { memory_kib: 64, iterations: 2, parallelism: 1 };
        open(&record, &sealed, &tries, b"2468", 5, raised).unwrap();
        let after = Record::load(&record).unwrap();
        assert_eq!((after.memory_kib, after.iterations), (64, 2));
        assert_eq!(after.public_key, before.public_key);
        assert_ne!(after.salt, before.salt);
        // The session sealed before still opens, under the new record, and
        // a record at the cost is not made again.
        assert_eq!(
            open(&record, &sealed, &tries, b"2468", 5, raised).unwrap().as_slice(),
            b"session"
        );
        assert_eq!(Record::load(&record).unwrap(), after);
    }
}
