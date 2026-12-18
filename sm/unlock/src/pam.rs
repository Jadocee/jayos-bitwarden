//! A face, asked of PAM: a conversation for the person against the
//! face-only service jayos-hello installs, `quickshell-lock-howdy`, whose one
//! auth line is `auth required pam_howdy.so` (jayos-hello's
//! pam/quickshell-lock-howdy, read), and whose account phase is the system's.
//!
//! WHICH SERVICE IS ASKED, AND WHEN IT IS NOT. A service name that is not a
//! plain file name is refused, and so is a service file that is not root's,
//! or that anybody but root may write, or whose auth lines name no
//! pam_howdy.so -- the checks JayOS's lock screen makes before it opens this
//! service, with the last added, since a vault would otherwise open for any
//! stack that says yes with no face at all. Linux-PAM reads a service it
//! cannot find as `other`, which would turn "no face service" into "not
//! recognised"; looking first says which.
//!
//! THE CONVERSATION ANSWERS NO QUESTION. pam_howdy sends what it is doing as
//! information, and the face-only stack asks nothing; a stack that asks for
//! a password is not one this was pointed at, so a prompt is refused
//! (PAM_CONV_ERR), and the module fails rather than being given anything.
//! The last thing a module said is kept, as the reason a face was refused.
//!
//! Linux-PAM is declared here and linked by its soname, libpam.so.0, rather
//! than through a crate: pam-client and pam-sys build their bindings with
//! bindgen at every build, and five functions and two structures do not need
//! it. The soname, with rustc's +verbatim, because a machine without PAM's
//! development link, libpam.so, still has libpam.so.0.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Why a face did not unlock.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The service is not one to ask: missing, not root's, or no face's.
    NoService(String),
    /// PAM asked and the answer was no.
    NotRecognised(String),
}

/// What asks for a face. [`LinuxPam`] is PAM; the tests have their own, so
/// that no test needs a camera.
pub trait Authenticator {
    fn authenticate(&self, service: &str, user: &str) -> Result<(), Refusal>;
}

/// `service` checked in `dir` (`/etc/pam.d`) before PAM is asked: a plain
/// name, a regular file owned by `owner` (root, 0, outside the tests) in a
/// directory of `owner`'s, neither writable by group or others, with an
/// uncommented auth line naming pam_howdy.so.
pub fn check_service(dir: &Path, service: &str, owner: u32) -> Result<(), Refusal> {
    let plain = !service.is_empty()
        && service.len() <= 64
        && service.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && !service.starts_with('.');
    if !plain {
        return Err(Refusal::NoService(format!("{service:?} is not the name of a PAM service.")));
    }
    let path = dir.join(service);
    let safe = |meta: &fs::Metadata| meta.uid() == owner && meta.mode() & 0o022 == 0;
    let no = |why: &str| Refusal::NoService(format!("{} {why}", path.display()));
    let dir_meta = fs::metadata(dir).map_err(|_| no("cannot be found."))?;
    if !safe(&dir_meta) {
        return Err(no("is in a directory that is not root's alone."));
    }
    let meta = fs::symlink_metadata(&path).map_err(|_| {
        no("is not there, so face unlock is not set up (jayos-hello's setup writes it).")
    })?;
    if !meta.is_file() || !safe(&meta) {
        return Err(no("is not root's alone, so it is not asked."));
    }
    let text = fs::read_to_string(&path).map_err(|_| no("cannot be read."))?;
    let howdy = text.lines().any(|line| {
        let line = line.split('#').next().unwrap_or_default();
        let mut words = line.split_whitespace();
        words.next() == Some("auth") && words.any(|w| w.ends_with("pam_howdy.so"))
    });
    if !howdy {
        return Err(no("names no pam_howdy.so, so it is no face's."));
    }
    Ok(())
}

/// The account name of the user running this program, from the password
/// database rather than $USER, which the environment could name otherwise.
pub fn user_name() -> Result<String, String> {
    // SAFETY: getpwuid_r writes into the structure and the buffer given,
    // both alive and of the lengths passed, and sets `found` to the one or
    // to null.
    unsafe {
        let mut entry: libc::passwd = std::mem::zeroed();
        let mut buffer = vec![0 as c_char; 16 * 1024];
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        let status = libc::getpwuid_r(
            libc::getuid(),
            &mut entry,
            buffer.as_mut_ptr(),
            buffer.len(),
            &mut found,
        );
        if status != 0 || found.is_null() || entry.pw_name.is_null() {
            return Err("This account is not in the password database.".into());
        }
        Ok(CStr::from_ptr(entry.pw_name).to_string_lossy().into_owned())
    }
}

const PAM_SUCCESS: c_int = 0;
const PAM_BUF_ERR: c_int = 5;
const PAM_CONV_ERR: c_int = 19;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

#[repr(C)]
struct PamConv {
    conv: extern "C" fn(c_int, *mut *const PamMessage, *mut *mut PamResponse, *mut c_void) -> c_int,
    appdata_ptr: *mut c_void,
}

#[link(name = "libpam.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn pam_start(
        service: *const c_char,
        user: *const c_char,
        conv: *const PamConv,
        handle: *mut *mut c_void,
    ) -> c_int;
    fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_acct_mgmt(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
    fn pam_strerror(handle: *mut c_void, status: c_int) -> *const c_char;
}

/// The conversation: information kept, a question refused.
extern "C" fn converse(
    count: c_int,
    messages: *mut *const PamMessage,
    responses: *mut *mut PamResponse,
    said: *mut c_void,
) -> c_int {
    let Ok(n) = usize::try_from(count) else { return PAM_CONV_ERR };
    if n == 0 || messages.is_null() || responses.is_null() || said.is_null() {
        return PAM_CONV_ERR;
    }
    // SAFETY: Linux-PAM passes `count` pointers to messages, each to a
    // message whose text is NUL-terminated or null, and `said` is the
    // String this module handed pam_start, alive for the conversation.
    unsafe {
        let said = &mut *said.cast::<String>();
        for i in 0..n {
            let message = *messages.add(i);
            if message.is_null() {
                return PAM_CONV_ERR;
            }
            match (*message).msg_style {
                PAM_PROMPT_ECHO_OFF | PAM_PROMPT_ECHO_ON => return PAM_CONV_ERR,
                PAM_ERROR_MSG | PAM_TEXT_INFO if !(*message).msg.is_null() => {
                    let text = CStr::from_ptr((*message).msg).to_string_lossy();
                    if !text.trim().is_empty() {
                        *said = text.trim().to_string();
                    }
                }
                _ => {}
            }
        }
        // Linux-PAM frees what the conversation answers, each response and
        // the array, with free(), so they are calloc'd: none carries text.
        let array = libc::calloc(n, std::mem::size_of::<PamResponse>()).cast::<PamResponse>();
        if array.is_null() {
            return PAM_BUF_ERR;
        }
        *responses = array;
    }
    PAM_SUCCESS
}

/// Linux-PAM, asked for real.
pub struct LinuxPam;

impl Authenticator for LinuxPam {
    fn authenticate(&self, service: &str, user: &str) -> Result<(), Refusal> {
        let service_c = CString::new(service).map_err(|_| Refusal::NoService(service.into()))?;
        let user_c = CString::new(user).map_err(|_| Refusal::NotRecognised(user.into()))?;
        let mut said = String::new();
        let conversation =
            PamConv { conv: converse, appdata_ptr: std::ptr::from_mut(&mut said).cast::<c_void>() };
        let mut handle: *mut c_void = std::ptr::null_mut();
        // SAFETY: every pointer handed PAM is alive until pam_end, and the
        // handle is used only between pam_start's success and pam_end.
        unsafe {
            let started =
                pam_start(service_c.as_ptr(), user_c.as_ptr(), &conversation, &mut handle);
            if started != PAM_SUCCESS || handle.is_null() {
                return Err(Refusal::NoService(format!("PAM would not start {service}.")));
            }
            let mut status = pam_authenticate(handle, 0);
            if status == PAM_SUCCESS {
                status = pam_acct_mgmt(handle, 0);
            }
            let why = if status == PAM_SUCCESS {
                String::new()
            } else {
                let text = pam_strerror(handle, status);
                if said.is_empty() && !text.is_null() {
                    CStr::from_ptr(text).to_string_lossy().into_owned()
                } else {
                    said.as_str().to_owned()
                }
            };
            pam_end(handle, status);
            if status == PAM_SUCCESS { Ok(()) } else { Err(Refusal::NotRecognised(why)) }
        }
    }
}
