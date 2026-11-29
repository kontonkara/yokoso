//! PAM: whether a password is the user's, asked of the system on a thread
//! of its own, never the interface's. The lock screen opens on its yes and
//! on nothing else: every other answer, and every failure here, is a no.
//!
//! The few functions of libpam used are declared here, as the C headers
//! have them.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

/// The service asked for when the one configured has no file.
const FALLBACK: &str = "login";
/// After a wrong password, this long before the next is tried.
const AFTER_WRONG: Duration = Duration::from_millis(500);

const PAM_SUCCESS: c_int = 0;
const PAM_BUF_ERR: c_int = 5;
const PAM_PERM_DENIED: c_int = 6;
const PAM_AUTH_ERR: c_int = 7;
const PAM_USER_UNKNOWN: c_int = 10;
const PAM_MAXTRIES: c_int = 11;
const PAM_NEW_AUTHTOK_REQD: c_int = 12;
const PAM_CONV_ERR: c_int = 19;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;

#[repr(C)]
struct Message {
    style: c_int,
    text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    code: c_int,
}

#[repr(C)]
struct Conversation {
    converse: extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int,
    data: *mut c_void,
}

/// The start of libc's `struct passwd`: the name is its first field.
#[repr(C)]
struct Passwd {
    name: *const c_char,
}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(
        service: *const c_char,
        user: *const c_char,
        conversation: *const Conversation,
        handle: *mut *mut c_void,
    ) -> c_int;
    fn pam_start_confdir(
        service: *const c_char,
        user: *const c_char,
        conversation: *const Conversation,
        confdir: *const c_char,
        handle: *mut *mut c_void,
    ) -> c_int;
    fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_acct_mgmt(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
    fn pam_strerror(handle: *mut c_void, code: c_int) -> *const c_char;
}

unsafe extern "C" {
    fn calloc(count: usize, size: usize) -> *mut c_void;
    fn strdup(text: *const c_char) -> *mut c_char;
    fn getuid() -> u32;
    fn getpwuid(uid: u32) -> *const Passwd;
}

/// What PAM said of a password.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It is the user's.
    Ok,
    Wrong,
    /// It could not be asked, or refused for another reason: PAM's words.
    Error(String),
}

/// A password: wiped when let go of.
pub struct Secret(Vec<u8>);

impl Secret {
    /// Takes `typed`, leaving it empty and wiped.
    pub fn take(typed: &mut String) -> Self {
        let mut bytes = std::mem::take(typed).into_bytes();
        // A NUL would end it early for PAM: nothing typed has one.
        bytes.retain(|byte| *byte != 0);
        bytes.push(0);
        Self(bytes)
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// Zeroes `bytes` where they lie, in a way the compiler keeps.
pub fn wipe(bytes: &mut [u8]) {
    for byte in bytes.iter_mut() {
        // SAFETY: a valid, aligned byte of the slice.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// Zeroes what `text` held and empties it.
pub fn wipe_text(text: &mut String) {
    let mut bytes = std::mem::take(text).into_bytes();
    wipe(&mut bytes);
}

/// Answers PAM's questions: the password where it asks for one unseen,
/// nothing where it asks for anything else.
extern "C" fn converse(
    count: c_int,
    messages: *mut *const Message,
    responses: *mut *mut Response,
    data: *mut c_void,
) -> c_int {
    if count <= 0 || messages.is_null() || responses.is_null() || data.is_null() {
        return PAM_CONV_ERR;
    }
    let count = count as usize;
    // SAFETY: PAM frees the answers with free(), so they come from calloc
    // and strdup; `messages` holds `count` pointers, as PAM promises, and
    // `data` is the NUL-ended password given to pam_start, alive until
    // pam_end.
    unsafe {
        let answers = calloc(count, std::mem::size_of::<Response>()).cast::<Response>();
        if answers.is_null() {
            return PAM_BUF_ERR;
        }
        for at in 0..count {
            let message = *messages.add(at);
            if message.is_null() {
                continue;
            }
            let answer = match (*message).style {
                PAM_PROMPT_ECHO_OFF => strdup(data.cast::<c_char>()),
                PAM_PROMPT_ECHO_ON => strdup(c"".as_ptr()),
                _ => std::ptr::null_mut(),
            };
            (*answers.add(at)).text = answer;
        }
        *responses = answers;
    }
    PAM_SUCCESS
}

/// The directory PAM's service files are read from instead of the
/// system's, for the test stand: YOKOSO_PAM_CONFDIR. It chooses which PAM
/// configuration is asked, as an administrator does by writing one; it is
/// still PAM that says yes or no, and nothing here unlocks without it.
fn confdir() -> Option<PathBuf> {
    std::env::var_os("YOKOSO_PAM_CONFDIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

/// The service to ask: `wanted` where it has a file, else `login`.
pub fn service(wanted: &str) -> String {
    let dirs: Vec<PathBuf> = match confdir() {
        Some(dir) => vec![dir],
        None => ["/etc/pam.d", "/usr/lib/pam.d", "/usr/etc/pam.d"]
            .iter()
            .map(PathBuf::from)
            .collect(),
    };
    service_in(wanted, &dirs)
}

fn service_in(wanted: &str, dirs: &[PathBuf]) -> String {
    // A name, never a path: PAM would read a file anywhere for one.
    let plain = !wanted.is_empty() && !wanted.contains(['/', '\0']) && !wanted.starts_with('.');
    if plain && dirs.iter().any(|dir| dir.join(wanted).is_file()) {
        return wanted.to_owned();
    }
    tracing::warn!(
        wanted,
        using = FALLBACK,
        "no PAM service of that name: the fallback is asked"
    );
    FALLBACK.to_owned()
}

/// The name of the user this runs as.
pub fn user() -> Result<String, String> {
    // SAFETY: getpwuid gives a record of its own, or null; its name is a
    // NUL-ended string, copied before anything else is asked of libc here.
    let name = unsafe {
        let record = getpwuid(getuid());
        if record.is_null() || (*record).name.is_null() {
            None
        } else {
            Some(CStr::from_ptr((*record).name).to_string_lossy().into_owned())
        }
    };
    name.filter(|name| !name.is_empty())
        .ok_or_else(|| "the user has no name in the system's list".to_owned())
}

/// Asks PAM's `service` whether `password` is `user`'s. It blocks for as
/// long as PAM takes: on a thread of its own only.
pub fn authenticate(service: &str, user: &str, password: &Secret) -> Outcome {
    let confdir = confdir();
    match ask(service, user, password, confdir.as_deref()) {
        Ok(outcome) => outcome,
        Err(error) => Outcome::Error(error),
    }
}

fn ask(service: &str, user: &str, password: &Secret, confdir: Option<&Path>) -> Result<Outcome, String> {
    let bad = |what: &str| format!("{what} has a NUL in it");
    let service = CString::new(service).map_err(|_| bad("the PAM service"))?;
    let user = CString::new(user).map_err(|_| bad("the user's name"))?;
    let confdir = confdir
        .map(|dir| CString::new(dir.as_os_str().as_encoded_bytes()).map_err(|_| bad("the PAM directory")))
        .transpose()?;
    let conversation = Conversation {
        converse,
        data: password.0.as_ptr().cast_mut().cast::<c_void>(),
    };
    let mut handle: *mut c_void = std::ptr::null_mut();
    // SAFETY: every pointer given lives until pam_end below; the handle is
    // used only where pam_start said it made one, and ended once.
    unsafe {
        let started = match &confdir {
            Some(dir) => pam_start_confdir(
                service.as_ptr(),
                user.as_ptr(),
                &conversation,
                dir.as_ptr(),
                &mut handle,
            ),
            None => pam_start(service.as_ptr(), user.as_ptr(), &conversation, &mut handle),
        };
        if started != PAM_SUCCESS || handle.is_null() {
            return Err(format!("PAM did not start ({started})"));
        }
        let mut code = pam_authenticate(handle, 0);
        if code == PAM_SUCCESS {
            code = pam_acct_mgmt(handle, 0);
            // A password due to be changed was still the right one.
            if code == PAM_NEW_AUTHTOK_REQD {
                code = PAM_SUCCESS;
            }
        }
        let said = pam_strerror(handle, code);
        let said = if said.is_null() {
            format!("PAM error {code}")
        } else {
            CStr::from_ptr(said).to_string_lossy().into_owned()
        };
        pam_end(handle, code);
        Ok(outcome(code, said))
    }
}

/// What a code of PAM's comes to: only its success is a yes.
fn outcome(code: c_int, said: String) -> Outcome {
    match code {
        PAM_SUCCESS => Outcome::Ok,
        PAM_AUTH_ERR | PAM_USER_UNKNOWN | PAM_MAXTRIES | PAM_PERM_DENIED => Outcome::Wrong,
        _ => Outcome::Error(said),
    }
}

/// Starts the thread that asks PAM: passwords go in by what it gives back,
/// each one's outcome comes out by `send`. It ends when the sender is
/// dropped, or `send` says to.
pub fn checker(wanted: &str, send: impl Fn(Outcome) -> bool + Send + 'static) -> Result<mpsc::Sender<Secret>, String> {
    let service = service(wanted);
    let user = user()?;
    tracing::info!(service, user, "PAM");
    let (passwords, asked) = mpsc::channel::<Secret>();
    std::thread::Builder::new()
        .name("pam".into())
        .spawn(move || {
            let mut not_before = Instant::now();
            for password in asked {
                std::thread::sleep(not_before.saturating_duration_since(Instant::now()));
                let outcome = authenticate(&service, &user, &password);
                drop(password);
                if outcome != Outcome::Ok {
                    not_before = Instant::now() + AFTER_WRONG;
                }
                if !send(outcome) {
                    return;
                }
            }
        })
        .map_err(|error| format!("no thread for PAM: {error}"))?;
    Ok(passwords)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_success_is_a_yes() {
        assert_eq!(outcome(PAM_SUCCESS, String::new()), Outcome::Ok);
        assert_eq!(outcome(PAM_AUTH_ERR, String::new()), Outcome::Wrong);
        assert_eq!(outcome(PAM_MAXTRIES, String::new()), Outcome::Wrong);
        for code in [1, 2, 3, 4, 5, 8, 9, 13, 14, 19, 28, 31, -1, 9999] {
            assert_eq!(outcome(code, "said".into()), Outcome::Error("said".into()), "{code}");
        }
    }

    #[test]
    fn a_password_is_taken_whole_and_wiped() {
        let mut typed = String::from("zyxw secret");
        let secret = Secret::take(&mut typed);
        assert!(typed.is_empty());
        assert_eq!(secret.0, b"zyxw secret\0");
        let mut bytes = b"zyxw".to_vec();
        wipe(&mut bytes);
        assert_eq!(bytes, [0, 0, 0, 0]);
        let mut text = String::from("zyxw");
        wipe_text(&mut text);
        assert!(text.is_empty());
    }

    #[test]
    fn a_service_without_a_file_falls_back() {
        let dir = std::env::temp_dir().join(format!("zyxw-pam-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("zyxwlock"), "auth required pam_deny.so\n").unwrap();
        let dirs = [dir.clone()];
        assert_eq!(service_in("zyxwlock", &dirs), "zyxwlock");
        assert_eq!(service_in("zyxwnone", &dirs), FALLBACK);
        // Never a path out of the directory.
        assert_eq!(service_in("../zyxwlock", &dirs), FALLBACK);
        assert_eq!(service_in("", &dirs), FALLBACK);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_user_has_a_name() {
        assert!(!user().unwrap().is_empty());
    }
}
