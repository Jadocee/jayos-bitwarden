//! unlock --face: the session key the keyring holds, given back only once
//! PAM has recognised the person's face.
//!
//! In this order, each step before the next: a key held, since without one
//! there is nothing to give back and no reason to turn the camera on; the
//! service, checked as src/pam.rs says; the face, asked of PAM; and only then
//! the key, read out of the keyring.

use std::path::Path;

use zeroize::Zeroizing;

use crate::keyring::Keyring;
use crate::pam::{Authenticator, Refusal};

/// Why a face did not unlock, each with the status the program exits with.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// No key is held: face unlock is off, timed out, or the keyring went
    /// with a sign-out or a restart.
    NoKey,
    /// PAM asked, and the face was not recognised.
    NotRecognised(String),
    /// There is no face service to ask.
    NoService(String),
    /// The keyring could not be read.
    Failed(String),
}

impl Failure {
    pub fn status(&self) -> u8 {
        match self {
            Failure::Failed(_) => 1,
            Failure::NoKey => 8,
            Failure::NotRecognised(_) => 9,
            Failure::NoService(_) => 10,
        }
    }

    pub fn sentence(&self) -> String {
        match self {
            Failure::NoKey => {
                "No key is held for a face, so unlock with the master password or the PIN once."
                    .into()
            }
            Failure::NotRecognised(said) if said.is_empty() => {
                "The face was not recognised.".into()
            }
            Failure::NotRecognised(said) => format!("The face was not recognised: {said}"),
            Failure::NoService(why) | Failure::Failed(why) => why.clone(),
        }
    }
}

/// The key, once `who` has been recognised by `service`'s stack in
/// `service_dir`, whose files are to be `owner`'s.
pub fn unlock(
    ring: &dyn Keyring,
    asker: &dyn Authenticator,
    service_dir: &Path,
    service: &str,
    owner: u32,
    who: &str,
) -> Result<Zeroizing<Vec<u8>>, Failure> {
    if !ring.has() {
        return Err(Failure::NoKey);
    }
    crate::pam::check_service(service_dir, service, owner).map_err(refused)?;
    asker.authenticate(service, who).map_err(refused)?;
    match ring.get() {
        Ok(Some(key)) => Ok(key),
        Ok(None) => Err(Failure::NoKey),
        Err(e) => Err(Failure::Failed(format!("The keyring could not be read: {e}"))),
    }
}

fn refused(refusal: Refusal) -> Failure {
    match refusal {
        Refusal::NoService(why) => Failure::NoService(why),
        Refusal::NotRecognised(why) => Failure::NotRecognised(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::fs;
    use std::io;
    use std::os::unix::fs::PermissionsExt;

    #[derive(Default)]
    struct Ring(RefCell<Option<Vec<u8>>>);
    impl Keyring for Ring {
        fn put(&self, key: &[u8], _timeout: u32) -> io::Result<()> {
            *self.0.borrow_mut() = Some(key.to_vec());
            Ok(())
        }
        fn get(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
            Ok(self.0.borrow().clone().map(Zeroizing::new))
        }
        fn has(&self) -> bool {
            self.0.borrow().is_some()
        }
        fn forget(&self) -> io::Result<()> {
            *self.0.borrow_mut() = None;
            Ok(())
        }
    }

    /// A face that is, or is not, recognised, counting the times it is asked.
    struct Face {
        yes: bool,
        asked: Cell<u32>,
        who: RefCell<String>,
    }
    impl Face {
        fn new(yes: bool) -> Self {
            Face { yes, asked: Cell::new(0), who: RefCell::new(String::new()) }
        }
    }
    impl Authenticator for Face {
        fn authenticate(&self, service: &str, user: &str) -> Result<(), Refusal> {
            self.asked.set(self.asked.get() + 1);
            *self.who.borrow_mut() = format!("{service} {user}");
            if self.yes { Ok(()) } else { Err(Refusal::NotRecognised("no face found".into())) }
        }
    }

    struct Dir(std::path::PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    /// A pam.d of the test's own, with the face service in it, as root's
    /// would be but owned by whoever runs the test.
    fn pam_d(service: &str) -> (Dir, u32) {
        let tag = u64::from_ne_bytes(crate::random::<8>().unwrap());
        let path = std::env::temp_dir().join(format!("jayos-bitwarden-pam-{tag:016x}"));
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(path.join("quickshell-lock-howdy"), service).unwrap();
        fs::set_permissions(path.join("quickshell-lock-howdy"), fs::Permissions::from_mode(0o644))
            .unwrap();
        // SAFETY: getuid cannot fail.
        let me = unsafe { libc::getuid() };
        (Dir(path), me)
    }
    const HOWDY: &str =
        "#%PAM-1.0\nauth       required   pam_howdy.so\naccount include system-local-login\n";

    #[test]
    fn a_recognised_face_gives_the_key_back() {
        let ring = Ring::default();
        ring.put(b"session", 0).unwrap();
        let face = Face::new(true);
        let (dir, me) = pam_d(HOWDY);
        let key = unlock(&ring, &face, &dir.0, "quickshell-lock-howdy", me, "ada").unwrap();
        assert_eq!(key.as_slice(), b"session");
        assert_eq!(face.who.borrow().as_str(), "quickshell-lock-howdy ada");
    }

    #[test]
    fn a_face_not_recognised_gives_nothing() {
        let ring = Ring::default();
        ring.put(b"session", 0).unwrap();
        let face = Face::new(false);
        let (dir, me) = pam_d(HOWDY);
        let refused = unlock(&ring, &face, &dir.0, "quickshell-lock-howdy", me, "ada");
        assert_eq!(refused, Err(Failure::NotRecognised("no face found".into())));
        assert_eq!(refused.unwrap_err().status(), 9);
    }

    #[test]
    fn with_no_key_held_the_camera_is_not_asked() {
        let face = Face::new(true);
        let (dir, me) = pam_d(HOWDY);
        let refused = unlock(&Ring::default(), &face, &dir.0, "quickshell-lock-howdy", me, "ada");
        assert_eq!(refused, Err(Failure::NoKey));
        assert_eq!(face.asked.get(), 0);
    }

    #[test]
    fn a_service_that_is_no_face_s_is_not_asked() {
        let ring = Ring::default();
        ring.put(b"session", 0).unwrap();
        let face = Face::new(true);
        for (text, name) in [
            ("auth required pam_permit.so\n", "quickshell-lock-howdy"),
            (
                "# auth required pam_howdy.so\nauth required pam_permit.so\n",
                "quickshell-lock-howdy",
            ),
            ("account required pam_howdy.so\n", "quickshell-lock-howdy"),
            (HOWDY, "no-such-service"),
            (HOWDY, "../quickshell-lock-howdy"),
            (HOWDY, ""),
        ] {
            let (dir, me) = pam_d(text);
            let refused = unlock(&ring, &face, &dir.0, name, me, "ada");
            assert!(matches!(refused, Err(Failure::NoService(_))), "{name} {text:?}: {refused:?}");
        }
        assert_eq!(face.asked.get(), 0);
    }

    #[test]
    fn a_service_anybody_else_may_write_or_owns_is_not_asked() {
        let ring = Ring::default();
        ring.put(b"session", 0).unwrap();
        let face = Face::new(true);
        let (dir, me) = pam_d(HOWDY);
        let file = dir.0.join("quickshell-lock-howdy");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o664)).unwrap();
        assert!(matches!(
            unlock(&ring, &face, &dir.0, "quickshell-lock-howdy", me, "a"),
            Err(Failure::NoService(_))
        ));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(matches!(
            unlock(&ring, &face, &dir.0, "quickshell-lock-howdy", me, "a"),
            Err(Failure::NoService(_))
        ));
        fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(
            unlock(&ring, &face, &dir.0, "quickshell-lock-howdy", me.wrapping_add(1), "a"),
            Err(Failure::NoService(_))
        ));
        assert_eq!(face.asked.get(), 0);
        assert!(unlock(&ring, &face, &dir.0, "quickshell-lock-howdy", me, "a").is_ok());
    }
}
