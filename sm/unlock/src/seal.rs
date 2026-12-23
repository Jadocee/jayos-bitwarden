//! A message sealed to an X25519 public key, so that it can be sealed with
//! no secret and opened only with the private half: a session key sealed to
//! the PIN's key pair, and from 1.5.0 an SSH key made offline sealed to the
//! offline key pair (src/offline.rs).
//!
//! An ECIES of RustCrypto's parts: a key pair made for this one sealing, its
//! Diffie-Hellman with the recipient's public half, HKDF-SHA256 over that to
//! a key under a fixed context string, and XChaCha20-Poly1305 under it.
//! libsodium's sealed box is the same idea, and crypto_box's is not taken for
//! the reason unlock/Cargo.toml gives. The file is
//!
//!   MAGIC (4) | the sealing's public half (32) | nonce (24) | ciphertext
//!
//! and the magic and that public half are the cipher's associated data, so a
//! file with either changed does not open. The HKDF's salt is both public
//! halves, the sealing's and the recipient's, so the key binds the one
//! recipient it was made for. Each use has a [`Context`] of its own, a magic
//! and an HKDF context string, so that a file sealed for one use never opens
//! as the other's: a held SSH key handed where a sealed session is read is
//! malformed by its magic, and were the magic changed to match, its key
//! would be derived under the other string and the tag would not verify.
//!
//! XChaCha20-Poly1305 rather than ChaCha20-Poly1305 with a 12-byte nonce:
//! the key is new at every sealing, so either nonce is safe, and the sealed
//! session's format, 1.4.0's, already carries the 24-byte one; one routine
//! and one set of tests serve both.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

/// What a sealing is for: the first bytes of its file, which say its format
/// and version, and the HKDF context string its key is derived under.
#[derive(Debug)]
pub struct Context {
    pub magic: &'static [u8; 4],
    pub info: &'static [u8],
}

/// A session key sealed to the PIN's key pair, 1.4.0's.
pub const SESSION: Context = Context { magic: b"JBS1", info: b"jayos-bitwarden sealed session 1" };

const HEADER: usize = 4 + 32 + 24;

/// Why a sealed session did not open.
#[derive(Debug, PartialEq, Eq)]
pub enum Unsealed {
    /// Not a sealed session of this format at all.
    Malformed,
    /// Sealed to another key, or changed since it was sealed.
    Refused,
}

fn key_for(
    context: &Context,
    shared: &[u8],
    ours: &PublicKey,
    theirs: &PublicKey,
) -> Zeroizing<[u8; 32]> {
    let mut salt = [0u8; 64];
    salt[..32].copy_from_slice(ours.as_bytes());
    salt[32..].copy_from_slice(theirs.as_bytes());
    let mut key = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(Some(&salt), shared)
        .expand(context.info, key.as_mut())
        .expect("32 bytes is a length HKDF-SHA256 can make");
    key
}

/// `message` sealed to `to` as a session is, 1.4.0's [`SESSION`].
pub fn seal(to: &PublicKey, message: &[u8]) -> Result<Vec<u8>, String> {
    seal_for(&SESSION, to, message)
}

/// What `sealed` holds, opened as a session is.
pub fn open(with: &StaticSecret, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Unsealed> {
    open_for(&SESSION, with, sealed)
}

/// `message` sealed to `to` for `context`. A public half whose
/// Diffie-Hellman is all zeros, one of the curve's few small-order points, is
/// refused rather than used: every sealing to it would be under one key
/// anybody can work out.
pub fn seal_for(context: &Context, to: &PublicKey, message: &[u8]) -> Result<Vec<u8>, String> {
    let ours = StaticSecret::from(crate::random::<32>()?);
    let ours_public = PublicKey::from(&ours);
    let shared = ours.diffie_hellman(to);
    if !shared.was_contributory() {
        return Err("That public key is not one anything can be sealed to.".into());
    }
    let key = key_for(context, shared.as_bytes(), &ours_public, to);
    let nonce = crate::random::<24>()?;
    let mut aad = [0u8; 36];
    aad[..4].copy_from_slice(context.magic);
    aad[4..].copy_from_slice(ours_public.as_bytes());
    let cipher = XChaCha20Poly1305::new(&(*key).into());
    let sealed = cipher
        .encrypt(&XNonce::from(nonce), Payload { msg: message, aad: &aad })
        .map_err(|_| "It could not be sealed.".to_string())?;
    let mut out = Vec::with_capacity(HEADER + sealed.len());
    out.extend_from_slice(context.magic);
    out.extend_from_slice(ours_public.as_bytes());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// What `sealed` holds, opened with the private half it was sealed to, for
/// `context`: a file of another context's magic is malformed.
pub fn open_for(
    context: &Context,
    with: &StaticSecret,
    sealed: &[u8],
) -> Result<Zeroizing<Vec<u8>>, Unsealed> {
    if sealed.len() < HEADER + 16 || &sealed[..4] != context.magic {
        return Err(Unsealed::Malformed);
    }
    let mut theirs = [0u8; 32];
    theirs.copy_from_slice(&sealed[4..36]);
    let theirs = PublicKey::from(theirs);
    let mut nonce = [0u8; 24];
    nonce.copy_from_slice(&sealed[36..HEADER]);
    let shared = with.diffie_hellman(&theirs);
    if !shared.was_contributory() {
        return Err(Unsealed::Refused);
    }
    let key = key_for(context, shared.as_bytes(), &theirs, &PublicKey::from(with));
    let cipher = XChaCha20Poly1305::new(&(*key).into());
    cipher
        .decrypt(&XNonce::from(nonce), Payload { msg: &sealed[HEADER..], aad: &sealed[..36] })
        .map(Zeroizing::new)
        .map_err(|_| Unsealed::Refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (StaticSecret, PublicKey) {
        let secret = StaticSecret::from(crate::random::<32>().unwrap());
        let public = PublicKey::from(&secret);
        (secret, public)
    }

    #[test]
    fn a_session_sealed_opens_with_its_private_half_alone() {
        let (secret, public) = pair();
        let sealed = seal(&public, b"session-key").unwrap();
        assert_eq!(open(&secret, &sealed).unwrap().as_slice(), b"session-key");
        let (other, _) = pair();
        assert_eq!(open(&other, &sealed), Err(Unsealed::Refused));
    }

    #[test]
    fn the_message_is_not_in_the_file() {
        let (_, public) = pair();
        let sealed = seal(&public, b"session-key-in-the-clear").unwrap();
        assert!(!sealed.windows(24).any(|w| w == b"session-key-in-the-clear"));
    }

    #[test]
    fn two_sealings_of_one_key_differ() {
        let (_, public) = pair();
        assert_ne!(seal(&public, b"k").unwrap(), seal(&public, b"k").unwrap());
    }

    #[test]
    fn a_byte_changed_anywhere_and_it_does_not_open() {
        let (secret, public) = pair();
        let sealed = seal(&public, b"session-key").unwrap();
        for at in 0..sealed.len() {
            let mut changed = sealed.clone();
            changed[at] ^= 0x01;
            assert!(open(&secret, &changed).is_err(), "byte {at} changed and it still opened");
        }
        assert_eq!(open(&secret, &sealed[..20]), Err(Unsealed::Malformed));
    }

    #[test]
    fn a_small_order_public_key_is_refused() {
        // The identity, u = 0, whose shared secret is all zeros.
        assert!(seal(&PublicKey::from([0u8; 32]), b"k").is_err());
    }
}
