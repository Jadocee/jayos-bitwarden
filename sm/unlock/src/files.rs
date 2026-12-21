//! The files this program keeps: written whole or not at all, private to the
//! person, and overwritten before they go.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use zeroize::Zeroizing;

/// The most of a file this reads: a PIN record is a few hundred bytes and a
/// sealed session a few hundred more, so anything past this is no file of
/// this program's.
pub const MAX_FILE: u64 = 64 * 1024;

/// `path`'s bytes, or `None` where there is no file; a file larger than
/// [`MAX_FILE`] is an error, read no further.
pub fn read(path: &Path) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut out = Zeroizing::new(Vec::new());
    file.take(MAX_FILE + 1).read_to_end(&mut out)?;
    if out.len() as u64 > MAX_FILE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "the file is too large"));
    }
    Ok(Some(out))
}

/// `bytes` written to `path` whole or not at all: into a file of mode 0600
/// beside it, made new (O_EXCL, so a file or a link somebody put at that
/// name is never written through), synced, and renamed over it, so that a
/// reader finds the old file or the new one and never half of either -- the
/// attempt count above all, which a power cut between a truncate and a write
/// would otherwise reset to nothing.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("the file has no directory"))?;
    let name = path.file_name().ok_or_else(|| io::Error::other("the path names no file"))?;
    let tag = u64::from_ne_bytes(crate::random::<8>().map_err(io::Error::other)?);
    let tmp = dir.join(format!(".{}.{:016x}", name.to_string_lossy(), tag));
    let result = (|| {
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// `path` overwritten with zeros and then removed, as jayos-bitwarden's
/// wipe_file does its session: on the runtime directory's tmpfs the overwrite
/// reaches the pages a reader could find after the unlink, and on a disk
/// that writes in place, its blocks. Nothing there is no failure.
pub fn wipe(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            if let Ok(mut file) = OpenOptions::new().write(true).open(path) {
                let zeros = vec![0u8; usize::try_from(meta.len().min(MAX_FILE)).unwrap_or(0)];
                let _ = file.write_all(&zeros);
                let _ = file.sync_all();
            }
            fs::remove_file(path)
        }
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}
