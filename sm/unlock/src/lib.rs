//! jayos-bitwarden-unlock: a Bitwarden vault's session opened with a PIN or
//! a face, for jayos-bitwarden.
//!
//! WHY NOT THE SESSION KEY, WRAPPED ONCE UNDER THE PIN. `bw unlock` makes a
//! new session key every time, and the one before it stops working
//! (`unlock [password]`'s help in apps/cli/src/program.ts of
//! bitwarden/clients, read: "After unlocking, any previous session keys will
//! no longer be valid"), so a key wrapped under the PIN at pin-set would be
//! useless after the next master-password unlock, and wrapping the new one
//! would need the PIN, which a master-password unlock does not ask for. So
//! the PIN wraps a key pair instead (src/pin.rs): pin-set makes an X25519 key
//! pair and keeps its private half encrypted under a key Argon2id makes of
//! the PIN, and every unlock, whichever way it came, seals the session key to
//! the public half (src/seal.rs), which needs no PIN. `open` is the one
//! step that needs it: the PIN opens the private half, and the private half
//! the sealed session.
//!
//! A FACE NEEDS NO CRYPTOGRAPHY HERE, ONLY A PLACE THE KEY IS NOT A FILE. With
//! face unlock on, every unlock also puts the session key in the kernel's
//! user keyring (src/keyring.rs), and `face-get` reads it back only after a
//! PAM conversation against the face-only service has said yes
//! (src/pam.rs).
//!
//! WHAT THIS GUARDS, AND WHAT IT DOES NOT. Both guard the vault against
//! somebody at the keyboard of a locked session: five wrong PINs and the
//! sealed session is gone, and a face is howdy's to recognise. Neither
//! guards it against code already running as the person, which can read the
//! PIN record and the sealed session and guess a short PIN offline, or read
//! the keyring's key, exactly as it can read the session file while the vault
//! is unlocked. docs/BITWARDEN.md, *A PIN or a face*, says so to the person.
//!
//! FROM 1.5.0, AN SSH KEY MADE OFFLINE, HELD UNTIL IT CAN BE UPLOADED
//! (src/offline.rs): sealed to an offline key pair whose private half is an
//! item in the vault, so that it opens only where the vault is unlocked.
//!
//! Secrets -- a PIN, a session key, the offline key's private half, a held
//! SSH key -- reach this program on stdin and leave
//! it on stdout, never in an argument or the environment; every buffer that
//! holds one is zeroed when it goes (zeroize), and the program makes itself
//! undumpable at its start, so that neither a core file nor another process
//! of the person's attaching with ptrace reads one out of it.

pub mod face;
pub mod files;
pub mod keyring;
pub mod offline;
pub mod pam;
pub mod pin;
pub mod seal;

/// Bytes from the kernel's random source, or the reason there were none.
pub fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(|e| format!("The kernel gave no random bytes: {e}"))?;
    Ok(out)
}
