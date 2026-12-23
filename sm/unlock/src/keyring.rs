//! The session key held for a face, in the kernel's user keyring: in memory,
//! never in a file, and gone when the person's last process is, at a
//! sign-out or a restart (keyrings(7)). Reached with the add_key and keyctl
//! syscalls through libc, as keyctl(1) reaches them, so that nothing more
//! than glibc is linked for it.
//!
//! The key is a `user` key named [`NAME`], in the user keyring, `@u`:
//! the one keyring every process of the person's finds the same, where a
//! session keyring is one login's and the shell's and a terminal's can
//! differ. Its permissions are view, read and search for its possessor and
//! for its user, and nothing for anyone else: read to give it back after a
//! face, view and search to find it by name, and no write or setattr, so it
//! is changed only by being replaced. Its timeout, set before the permissions
//! take setattr away, is the idle lock where the vault locks when idle, and
//! none otherwise.

use std::ffi::CString;
use std::io;

use zeroize::Zeroizing;

/// The key's name in the keyring.
pub const NAME: &str = "jayos-bitwarden:session";

/// Where the key is kept, as the face steps use it; [`UserKeyring`] is the
/// kernel's, and the tests have one of their own.
pub trait Keyring {
    /// `key` held, in place of any key held before, for `timeout` seconds,
    /// or for as long as the keyring lasts where it is 0.
    fn put(&self, key: &[u8], timeout: u32) -> io::Result<()>;
    /// The key held, or `None`.
    fn get(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>>;
    /// Whether a key is held.
    fn has(&self) -> bool;
    /// The key held, gone; nothing held is no failure.
    fn forget(&self) -> io::Result<()>;
}

const KEY_SPEC_USER_KEYRING: libc::c_long = -4;
const KEYCTL_SETPERM: libc::c_long = 5;
const KEYCTL_UNLINK: libc::c_long = 9;
const KEYCTL_SEARCH: libc::c_long = 10;
const KEYCTL_READ: libc::c_long = 11;
const KEYCTL_SET_TIMEOUT: libc::c_long = 15;
const KEYCTL_INVALIDATE: libc::c_long = 21;

const KEY_POS_VIEW: u32 = 0x0100_0000;
const KEY_POS_READ: u32 = 0x0200_0000;
const KEY_POS_SEARCH: u32 = 0x0800_0000;
const KEY_USR_VIEW: u32 = 0x0001_0000;
const KEY_USR_READ: u32 = 0x0002_0000;
const KEY_USR_SEARCH: u32 = 0x0008_0000;

/// The permissions the key is left with.
pub const PERMISSIONS: u32 =
    KEY_POS_VIEW | KEY_POS_READ | KEY_POS_SEARCH | KEY_USR_VIEW | KEY_USR_READ | KEY_USR_SEARCH;

/// The kernel's user keyring, under a name: [`NAME`] for the program, and a
/// name of its own for a test, so that a test never touches a key of the
/// person's.
pub struct UserKeyring {
    name: CString,
}

impl UserKeyring {
    pub fn new(name: &str) -> io::Result<Self> {
        Ok(Self { name: CString::new(name).map_err(io::Error::other)? })
    }

    fn find(&self) -> Option<libc::c_long> {
        // SAFETY: keyctl(KEYCTL_SEARCH) reads two NUL-terminated strings,
        // both alive for the call, and writes nothing of ours.
        let id = unsafe {
            libc::syscall(
                libc::SYS_keyctl,
                KEYCTL_SEARCH,
                KEY_SPEC_USER_KEYRING,
                c"user".as_ptr(),
                self.name.as_ptr(),
                0 as libc::c_long,
            )
        };
        (id > 0).then_some(id)
    }
}

fn keyctl(op: libc::c_long, a: libc::c_long, b: libc::c_long) -> io::Result<libc::c_long> {
    // SAFETY: the operations called through this take two integers and no
    // pointer.
    let answer = unsafe { libc::syscall(libc::SYS_keyctl, op, a, b) };
    if answer < 0 { Err(io::Error::last_os_error()) } else { Ok(answer) }
}

impl Keyring for UserKeyring {
    fn put(&self, key: &[u8], timeout: u32) -> io::Result<()> {
        // A key of this name has no write permission, so add_key could not
        // update it in place: it goes first, and the new one is added.
        self.forget()?;
        // SAFETY: add_key reads the type and the name, NUL-terminated, and
        // `key.len()` bytes of the payload, all alive for the call.
        let id = unsafe {
            libc::syscall(
                libc::SYS_add_key,
                c"user".as_ptr(),
                self.name.as_ptr(),
                key.as_ptr(),
                key.len(),
                KEY_SPEC_USER_KEYRING,
            )
        };
        if id < 0 {
            return Err(io::Error::last_os_error());
        }
        let done = (|| {
            if timeout > 0 {
                keyctl(KEYCTL_SET_TIMEOUT, id, libc::c_long::from(timeout))?;
            }
            keyctl(KEYCTL_SETPERM, id, libc::c_long::from(PERMISSIONS))
        })();
        if let Err(e) = done {
            // A key left with every permission, or with no timeout, is not
            // one to keep.
            let _ = keyctl(KEYCTL_INVALIDATE, id, 0);
            let _ = keyctl(KEYCTL_UNLINK, id, KEY_SPEC_USER_KEYRING);
            return Err(e);
        }
        Ok(())
    }

    fn get(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        let Some(id) = self.find() else { return Ok(None) };
        let mut buffer = Zeroizing::new(vec![0u8; 4096]);
        // SAFETY: KEYCTL_READ writes at most `buffer.len()` bytes into the
        // buffer, which is alive and that long.
        let length = unsafe {
            libc::syscall(libc::SYS_keyctl, KEYCTL_READ, id, buffer.as_mut_ptr(), buffer.len())
        };
        if length < 0 {
            return Err(io::Error::last_os_error());
        }
        let length = usize::try_from(length).unwrap_or(usize::MAX);
        if length > buffer.len() {
            return Err(io::Error::other("the key held is longer than a session key"));
        }
        buffer.truncate(length);
        Ok(Some(buffer))
    }

    fn has(&self) -> bool {
        self.find().is_some()
    }

    fn forget(&self) -> io::Result<()> {
        // Invalidated, so its payload goes at once, and unlinked, so that
        // nothing of its name is left for add_key to find.
        while let Some(id) = self.find() {
            let invalidated = keyctl(KEYCTL_INVALIDATE, id, 0);
            let unlinked = keyctl(KEYCTL_UNLINK, id, KEY_SPEC_USER_KEYRING);
            if let (Err(e), Err(_)) = (invalidated, unlinked) {
                return Err(e);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kernel's keyring under a name of the test's own, or `None` where
    /// this kernel or its sandbox gives no keyring -- said on stderr, since a
    /// container's seccomp profile commonly refuses keyctl.
    fn keyring() -> Option<UserKeyring> {
        let tag = u64::from_ne_bytes(crate::random::<8>().unwrap());
        let ring = UserKeyring::new(&format!("jayos-bitwarden-test:{tag:016x}")).unwrap();
        match ring.put(b"probe", 30) {
            Ok(()) => {
                ring.forget().unwrap();
                Some(ring)
            }
            Err(e) => {
                eprintln!("not exercised: the kernel's keyring answered {e}");
                None
            }
        }
    }

    #[test]
    fn a_key_put_is_read_back_and_forgotten() {
        let Some(ring) = keyring() else { return };
        assert!(!ring.has());
        assert_eq!(ring.get().unwrap(), None);
        ring.put(b"session-one", 60).unwrap();
        assert!(ring.has());
        assert_eq!(ring.get().unwrap().unwrap().as_slice(), b"session-one");
        ring.put(b"session-two", 0).unwrap();
        assert_eq!(ring.get().unwrap().unwrap().as_slice(), b"session-two");
        ring.forget().unwrap();
        assert!(!ring.has());
        ring.forget().unwrap();
    }

    #[test]
    fn the_key_is_left_with_read_and_no_write() {
        let Some(ring) = keyring() else { return };
        ring.put(b"session", 60).unwrap();
        let id = ring.find().unwrap();
        // KEYCTL_DESCRIBE: "type;uid;gid;perm;description", perm in hex.
        let mut buffer = vec![0u8; 512];
        // SAFETY: as KEYCTL_READ above.
        let length = unsafe {
            libc::syscall(
                libc::SYS_keyctl,
                6 as libc::c_long,
                id,
                buffer.as_mut_ptr(),
                buffer.len(),
            )
        };
        ring.forget().unwrap();
        assert!(length > 0);
        let text =
            String::from_utf8_lossy(&buffer[..usize::try_from(length).unwrap() - 1]).to_string();
        let perm = u32::from_str_radix(text.split(';').nth(3).unwrap(), 16).unwrap();
        assert_eq!(perm, PERMISSIONS, "{text}");
    }

    #[test]
    fn a_timeout_lets_the_key_go() {
        let Some(ring) = keyring() else { return };
        ring.put(b"session", 1).unwrap();
        assert!(ring.has());
        std::thread::sleep(std::time::Duration::from_millis(2100));
        assert!(!ring.has());
        ring.forget().unwrap();
    }
}
