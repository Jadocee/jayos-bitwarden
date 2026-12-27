//! A place for a secret, for as long as it is held and no longer.
//!
//! Pages of its own, locked, so that they are never written to swap; left out
//! of a core file and of any child's copy of the memory; and overwritten
//! before they are given back. The program holds a secret nowhere else: what
//! was typed goes from the shell's pipe into one of these and from it to the
//! command, and a login's password from the command's pipe into one, and from
//! it, in the one message, to the browser.

use std::io::{self, Read};

use zeroize::Zeroize;

/// Held in memory that is locked. It has one size, and what does not fit is
/// refused rather than moved, since a move would leave a copy behind.
pub struct Secret {
    at: *mut u8,
    size: usize,
    len: usize,
}

// SAFETY: the pages are this value's alone, reached through &self and &mut
// self as any other memory is.
unsafe impl Send for Secret {}

impl Secret {
    /// Room for `most` bytes, or the reason there is none. Where the pages
    /// cannot be locked there is no secret to hold: it would do without what
    /// this is for.
    pub fn with_room(most: usize) -> io::Result<Self> {
        let size = most.max(1).next_multiple_of(4096);
        // SAFETY: a new private mapping of nobody else's memory.
        let at = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if at == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let held = Self { at: at.cast(), size, len: 0 };
        // SAFETY: the mapping made above, whole, which `held` now unmaps
        // whichever way this ends.
        let locked = unsafe {
            libc::mlock(at, size) == 0
                && libc::madvise(at, size, libc::MADV_DONTDUMP) == 0
                && libc::madvise(at, size, libc::MADV_WIPEONFORK) == 0
        };
        if locked { Ok(held) } else { Err(io::Error::last_os_error()) }
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: `len` bytes from the start are inside the mapping, which
        // was zeroed as it was made.
        unsafe { std::slice::from_raw_parts(self.at, self.len) }
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn room(&mut self) -> &mut [u8] {
        // SAFETY: from `len` to the end of the mapping, borrowed as self is.
        unsafe { std::slice::from_raw_parts_mut(self.at.add(self.len), self.size - self.len) }
    }

    /// `bytes` after what is held, or false where they do not fit.
    #[must_use]
    pub fn put(&mut self, bytes: &[u8]) -> bool {
        match self.room().get_mut(..bytes.len()) {
            Some(room) => room.copy_from_slice(bytes),
            None => return false,
        }
        self.len += bytes.len();
        true
    }

    /// What `from` has now, after what is held, or 0 at its end.
    pub fn read_some(&mut self, from: &mut impl Read) -> io::Result<usize> {
        loop {
            match from.read(self.room()) {
                Ok(n) => {
                    self.len += n;
                    return Ok(n);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Everything `from` has to its end, or false where it has more than
    /// there is room for.
    pub fn read_to_end(&mut self, from: &mut impl Read) -> io::Result<bool> {
        loop {
            if self.room().is_empty() {
                // One byte more than fits says so, and is a byte and no more.
                let mut one = [0];
                let more = from.read(&mut one)? != 0;
                one.zeroize();
                return Ok(!more);
            }
            if self.read_some(from)? == 0 {
                return Ok(true);
            }
        }
    }

    pub fn wipe(&mut self) {
        // SAFETY: the whole of the mapping, and nothing else.
        unsafe { std::slice::from_raw_parts_mut(self.at, self.size) }.zeroize();
        self.len = 0;
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.wipe();
        // SAFETY: the mapping this value made, given back once. Unmapping it
        // unlocks it.
        unsafe { libc::munmap(self.at.cast(), self.size) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the kernel says of the mapping at `at`.
    fn flags(at: *const u8) -> String {
        let maps = std::fs::read_to_string("/proc/self/smaps").unwrap();
        let start = format!("{:x}-", at as usize);
        let mut lines = maps.lines().skip_while(|l| !l.starts_with(&start));
        lines.find(|l| l.starts_with("VmFlags:")).unwrap_or_default().to_string()
    }

    #[test]
    fn it_is_locked_and_in_no_dump_or_child() {
        let mut held = Secret::with_room(5000).unwrap();
        assert!(held.put(b"made up"));
        let flags = flags(held.at);
        for flag in ["lo", "dd", "wf"] {
            assert!(flags.split(' ').any(|f| f == flag), "{flag} in {flags}");
        }
    }

    #[test]
    fn what_does_not_fit_is_refused_whole() {
        let mut held = Secret::with_room(4096).unwrap();
        assert!(held.is_empty());
        assert!(held.put(&[b'a'; 4090]));
        assert!(!held.put(&[b'b'; 7]));
        assert_eq!(held.bytes(), [b'a'; 4090]);
        assert!(held.put(&[b'b'; 6]));
        assert!(!held.put(b"c"));
    }

    #[test]
    fn a_pipe_is_read_to_its_end_and_no_further_than_there_is_room() {
        let mut held = Secret::with_room(4096).unwrap();
        assert!(held.read_to_end(&mut &[b'a'; 4096][..]).unwrap());
        assert_eq!(held.bytes().len(), 4096);
        let mut held = Secret::with_room(4096).unwrap();
        assert!(!held.read_to_end(&mut &[b'a'; 4097][..]).unwrap());
    }

    #[test]
    fn a_wipe_leaves_nothing() {
        let mut held = Secret::with_room(64).unwrap();
        assert!(held.put(b"made up"));
        held.wipe();
        assert!(held.is_empty());
        // SAFETY: the mapping's own first bytes, still mapped.
        assert_eq!(unsafe { std::slice::from_raw_parts(held.at, 64) }, [0; 64]);
    }
}
