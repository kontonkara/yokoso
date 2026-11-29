//! The polkit authentication agent's side of the buses. At start the shell
//! registers with the authority on the system bus as its session's agent;
//! the authority then calls it to have someone authenticated for an action,
//! and waits in that call until it is done or given up. Whether what was
//! typed is right is for polkit's own helper, spoken to in lines: the
//! program the system runs for whoever connects to its socket, or the
//! setuid one run here. Nothing here checks a password, or keeps one.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::Shutdown,
    os::unix::{fs::MetadataExt, net::UnixStream},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

use futures_util::StreamExt;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant, fdo::DBusProxy};

const AUTHORITY: &str = "org.freedesktop.PolicyKit1";
const AUTHORITY_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const AUTHORITY_INTERFACE: &str = "org.freedesktop.PolicyKit1.Authority";
/// Where the authority finds the agent on the shell's connection.
pub const PATH: &str = "/org/yokoso/PolicyKit1/AuthenticationAgent";
/// The socket the system's socket-activated helper listens on: where
/// there is one, no setuid program is needed.
const SOCKET: &str = "/run/polkit/agent-helper.socket";
/// Where the setuid helper is looked for, where neither the config names
/// one nor the system has the socket.
const HELPERS: [&str; 3] = [
    "/run/wrappers/bin/polkit-agent-helper-1",
    "/usr/lib/polkit-1/polkit-agent-helper-1",
    "/usr/libexec/polkit-agent-helper-1",
];

/// What the helper says, a line at a time.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// It asks for something typed: shown as typed, or as dots.
    Prompt {
        text: String,
        echo: bool,
    },
    Info(String),
    Error(String),
    Success,
    Failure,
    /// No line of its: it did not start, or left without a word, and why.
    Gone(String),
}

/// A line as the helper wrote it, escaped as GLib's `g_strescape` does:
/// `\n` and its kin, any other byte by its octal number, as every byte of
/// a letter outside ASCII is.
fn unescape(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        at += 1;
        if byte != b'\\' || at >= bytes.len() {
            out.push(byte);
            continue;
        }
        let next = bytes[at];
        at += 1;
        match next {
            b'0'..=b'7' => {
                let mut value = u32::from(next - b'0');
                let mut digits = 1;
                while digits < 3 && at < bytes.len() && (b'0'..=b'7').contains(&bytes[at]) {
                    value = value * 8 + u32::from(bytes[at] - b'0');
                    at += 1;
                    digits += 1;
                }
                out.push(value as u8);
            }
            b'b' => out.push(8),
            b'f' => out.push(12),
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'v' => out.push(11),
            other => out.push(other),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What a line of the helper's means; none for one it should never write,
/// which ends the try as a failure, as polkit's own agents have it.
pub fn parse(line: &str) -> Option<Line> {
    let line = unescape(line.trim_end_matches(['\n', '\r']));
    let after = |word: &str| {
        line.strip_prefix(word)
            .filter(|rest| rest.is_empty() || rest.starts_with(' '))
            .map(|rest| rest.trim().to_owned())
    };
    if let Some(text) = after("PAM_PROMPT_ECHO_OFF") {
        Some(Line::Prompt { text, echo: false })
    } else if let Some(text) = after("PAM_PROMPT_ECHO_ON") {
        Some(Line::Prompt { text, echo: true })
    } else if let Some(text) = after("PAM_ERROR_MSG") {
        Some(Line::Error(text))
    } else if let Some(text) = after("PAM_TEXT_INFO") {
        Some(Line::Info(text))
    } else if line.starts_with("SUCCESS") {
        Some(Line::Success)
    } else if line.starts_with("FAILURE") {
        Some(Line::Failure)
    } else {
        None
    }
}

/// Zeroes `text` where it lies, and leaves it empty.
pub fn wipe(text: &mut String) {
    let mut bytes = std::mem::take(text).into_bytes();
    bytes.fill(0);
    // Read once more, so that the zeroes are written though it is dropped.
    std::hint::black_box(&bytes);
}

/// Where the password is checked: the system's socket-activated helper,
/// which needs no setuid, or polkit's setuid program, run here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The system runs the helper on its socket, for whoever connects:
    /// who connects is who is authenticated.
    Socket,
    /// The program to run, given the user.
    Suid(String),
}

/// The helper to ask: the program the config names; else the system's
/// socket, where it has one; else the first setuid helper there is.
pub fn helper(configured: &str) -> Option<Source> {
    let socket = std::path::Path::new(SOCKET).exists();
    let found = HELPERS.iter().find(|path| std::path::Path::new(path).exists()).copied();
    helper_in(configured, socket, found)
}

fn helper_in(configured: &str, socket: bool, found: Option<&str>) -> Option<Source> {
    if !configured.is_empty() {
        return Some(Source::Suid(configured.to_owned()));
    }
    if socket {
        return Some(Source::Socket);
    }
    found.map(|path| Source::Suid(path.to_owned()))
}

/// What runs while a password is being checked: the helper's program, or
/// the connection the system's helper was run for.
#[derive(Default)]
enum Running {
    #[default]
    None,
    Program(Child),
    Socket(UnixStream),
}

/// Ends what ran: the program killed and waited for, the connection shut.
fn end(running: Running) {
    match running {
        Running::None => {}
        Running::Program(mut child) => {
            let _ = child.kill();
            let _ = child.wait();
        }
        Running::Socket(socket) => {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

/// One run of the helper, for one try at authenticating: on a thread of its
/// own, so nothing of it is waited for where the shell draws. Dropped, the
/// helper is stopped.
pub struct Session {
    answers: mpsc::Sender<String>,
    running: Arc<Mutex<Running>>,
    dropped: Arc<AtomicBool>,
}

impl Session {
    /// Asks `source` for `user` and the request `cookie` names; `heard`
    /// gets each of its lines, the last a success, a failure, or that it
    /// is gone.
    pub fn start(source: Source, user: String, cookie: String, heard: impl Fn(Line) -> bool + Send + 'static) -> Self {
        let (answers, asked) = mpsc::channel();
        let running = Arc::new(Mutex::new(Running::None));
        let dropped = Arc::new(AtomicBool::new(false));
        let (shared, gone) = (running.clone(), dropped.clone());
        let spawned = std::thread::Builder::new().name("polkit-helper".into()).spawn(move || {
            let last = converse(&source, &user, &cookie, &asked, &shared, &gone, &heard);
            let left = std::mem::take(&mut *shared.lock().expect("not poisoned"));
            end(left);
            if !gone.load(Ordering::SeqCst) {
                heard(last);
            }
        });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread for polkit's helper");
        }
        Self {
            answers,
            running,
            dropped,
        }
    }

    /// What was typed for the helper's last prompt; wiped once written.
    pub fn answer(&self, text: String) {
        let _ = self.answers.send(text);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
        let left = std::mem::take(&mut *self.running.lock().expect("not poisoned"));
        end(left);
    }
}

/// What is written to the helper, and what is read of it.
type Ends = (Box<dyn Write + Send>, Box<dyn Read + Send>);

/// Starts the helper `source` names: the system's, on its socket, told
/// first who is authenticating; or the program, given the user.
fn open(source: &Source, user: &str, shared: &Mutex<Running>) -> Result<Ends, Line> {
    let did_not_start = |said: &str, error: &dyn std::fmt::Display| {
        tracing::warn!(%error, "polkit's helper did not start: {said}");
        Line::Gone("The system's authentication helper did not start".into())
    };
    match source {
        Source::Socket => {
            let socket =
                UnixStream::connect(SOCKET).map_err(|error| did_not_start("the socket did not take", &error))?;
            let output = socket
                .try_clone()
                .map_err(|error| did_not_start("the socket is one way", &error))?;
            let mut input = socket
                .try_clone()
                .map_err(|error| did_not_start("the socket is one way", &error))?;
            if input.write_all(user.as_bytes()).is_err() || input.write_all(b"\n").is_err() {
                return Err(Line::Gone("The system's authentication helper stopped".into()));
            }
            *shared.lock().expect("not poisoned") = Running::Socket(socket);
            Ok((Box::new(input), Box::new(output)))
        }
        Source::Suid(helper) => {
            let run = Command::new(helper)
                .arg(user)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            let mut child = match run {
                Ok(child) => child,
                Err(error) => {
                    tracing::warn!(%error, helper, "polkit's helper did not start");
                    return Err(Line::Gone("The system's authentication helper did not start".into()));
                }
            };
            let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Line::Gone("The system's authentication helper did not start".into()));
            };
            *shared.lock().expect("not poisoned") = Running::Program(child);
            Ok((Box::new(stdin), Box::new(stdout)))
        }
    }
}

/// Speaks with the helper until it ends; what it ended with.
fn converse(
    source: &Source,
    user: &str,
    cookie: &str,
    asked: &mpsc::Receiver<String>,
    shared: &Mutex<Running>,
    gone: &AtomicBool,
    heard: &impl Fn(Line) -> bool,
) -> Line {
    let (mut input, output) = match open(source, user, shared) {
        Ok(pair) => pair,
        Err(says) => return says,
    };
    let left = || Line::Gone("The system's authentication helper stopped".into());
    // The cookie goes in first, on its input: an argument is seen by all.
    if input.write_all(cookie.as_bytes()).is_err() || input.write_all(b"\n").is_err() {
        return left();
    }
    let mut lines = BufReader::new(output);
    let mut line = Vec::new();
    loop {
        line.clear();
        if gone.load(Ordering::SeqCst) || !matches!(lines.read_until(b'\n', &mut line), Ok(1..)) {
            return left();
        }
        match parse(&String::from_utf8_lossy(&line)) {
            Some(Line::Prompt { text, echo }) => {
                if !heard(Line::Prompt { text, echo }) {
                    return left();
                }
                let Ok(mut answer) = asked.recv() else {
                    return left();
                };
                let wrote = input.write_all(answer.as_bytes()).and_then(|()| input.write_all(b"\n"));
                wipe(&mut answer);
                if wrote.is_err() {
                    return left();
                }
            }
            Some(end @ (Line::Success | Line::Failure)) => return end,
            Some(says) => {
                if !heard(says) {
                    return left();
                }
            }
            None => {
                tracing::warn!("polkit's helper wrote a line that is not its own");
                return Line::Failure;
            }
        }
    }
}

/// What the authority wants someone authenticated for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    /// The authority's name for this request: the helper is given it.
    pub cookie: String,
    pub action: String,
    pub message: String,
    pub icon: String,
    /// Who may authenticate, by name: whoever runs the shell first.
    pub users: Vec<String>,
}

/// Where a request's end is told: true once authenticated, false given up.
pub type Reply = async_channel::Sender<bool>;

/// What the dialog hears.
pub enum Said {
    /// The authority asks; its call waits for the reply.
    Begin(Request, Reply),
    /// The authority takes the request with this cookie back.
    Cancel(String),
    /// A line of the helper started with this number.
    Helper(u64, Line),
}

/// The name of the user numbered `uid` in `passwd`, a file as /etc/passwd.
fn passwd_name(passwd: &str, uid: u32) -> Option<String> {
    passwd.lines().find_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        let number = fields.nth(1)?;
        (number.parse() == Ok(uid) && !name.is_empty()).then(|| name.to_owned())
    })
}

/// The name of the user numbered `uid`: from /etc/passwd, else as `id`
/// finds it, for users kept elsewhere.
fn user_name(uid: u32) -> Option<String> {
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    passwd_name(&passwd, uid).or_else(|| {
        let found = Command::new("id").args(["-nu", &uid.to_string()]).output().ok()?;
        let name = String::from_utf8_lossy(&found.stdout).trim().to_owned();
        (found.status.success() && !name.is_empty()).then_some(name)
    })
}

/// The users among the identities the authority sent, as numbers: `own`
/// first where it is one of them, the rest in the order sent, each once.
fn uids(identities: &[(String, HashMap<String, OwnedVariant>)], own: Option<u32>) -> Vec<u32> {
    let mut all: Vec<u32> = Vec::new();
    for (kind, details) in identities {
        if kind != "unix-user" {
            continue;
        }
        let Some(uid) = details.get("uid").and_then(|uid| u32::try_from(uid).ok()) else {
            continue;
        };
        if !all.contains(&uid) {
            all.push(uid);
        }
    }
    if let Some(at) = own.and_then(|own| all.iter().position(|uid| *uid == own)) {
        let own = all.remove(at);
        all.insert(0, own);
    }
    all
}

/// polkit's errors, by the names the authority knows them by.
#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.PolicyKit1.Error")]
enum Error {
    #[zbus(error)]
    ZBus(zbus::Error),
    Cancelled(String),
    Failed(String),
}

struct Agent {
    send: Box<dyn Fn(Said) -> bool + Send + Sync>,
    /// The calls that wait, by their cookies.
    waiting: Mutex<HashMap<String, Reply>>,
}

#[zbus::interface(name = "org.freedesktop.PolicyKit1.AuthenticationAgent")]
impl Agent {
    /// Returns once the request is authenticated, or with an error once it
    /// is given up: the authority waits as long as that takes.
    async fn begin_authentication(
        &self,
        action_id: String,
        message: String,
        icon_name: String,
        _details: HashMap<String, String>,
        cookie: String,
        identities: Vec<(String, HashMap<String, OwnedVariant>)>,
    ) -> Result<(), Error> {
        let own = std::fs::metadata("/proc/self").ok().map(|own| own.uid());
        let users: Vec<String> = uids(&identities, own).into_iter().filter_map(user_name).collect();
        if users.is_empty() {
            return Err(Error::Failed("No user to authenticate as".into()));
        }
        let (reply, done) = async_channel::bounded(1);
        self.waiting
            .lock()
            .expect("not poisoned")
            .insert(cookie.clone(), reply.clone());
        let request = Request {
            cookie: cookie.clone(),
            action: action_id,
            message,
            icon: icon_name,
            users,
        };
        let authenticated = (self.send)(Said::Begin(request, reply)) && done.recv().await.unwrap_or(false);
        self.waiting.lock().expect("not poisoned").remove(&cookie);
        if authenticated {
            Ok(())
        } else {
            Err(Error::Cancelled("Authentication was given up".into()))
        }
    }

    async fn cancel_authentication(&self, cookie: String) {
        let reply = self.waiting.lock().expect("not poisoned").remove(&cookie);
        if let Some(reply) = reply {
            (self.send)(Said::Cancel(cookie));
            let _ = reply.try_send(false);
        }
    }
}

/// The session the shell runs in, as logind numbers it: from the
/// environment, else the one this process is in, else the one the user's
/// graphical session is.
async fn session_id(bus: &Connection) -> Option<String> {
    if let Some(id) = std::env::var("XDG_SESSION_ID").ok().filter(|id| !id.is_empty()) {
        return Some(id);
    }
    const LOGIND: &str = "org.freedesktop.login1";
    let by_pid = bus
        .call_method(
            Some(LOGIND),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "GetSessionByPID",
            &(std::process::id()),
        )
        .await;
    if let Ok(reply) = by_pid
        && let Ok(path) = reply.body().deserialize::<OwnedObjectPath>()
        && let Ok(session) = Proxy::new(bus, LOGIND, path, "org.freedesktop.login1.Session").await
        && let Ok(id) = session.get_property::<String>("Id").await
    {
        return Some(id);
    }
    let user = Proxy::new(
        bus,
        LOGIND,
        "/org/freedesktop/login1/user/self",
        "org.freedesktop.login1.User",
    )
    .await
    .ok()?;
    let (id, _): (String, OwnedObjectPath) = user.get_property("Display").await.ok()?;
    (!id.is_empty()).then_some(id)
}

/// Registers as the agent of `session` with the authority.
async fn register(bus: &Connection, session: &str) -> zbus::Result<()> {
    let mut details = HashMap::new();
    details.insert("session-id", Variant::from(session));
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_else(|| "C".into());
    bus.call_method(
        Some(AUTHORITY),
        AUTHORITY_PATH,
        Some(AUTHORITY_INTERFACE),
        "RegisterAuthenticationAgent",
        &(("unix-session", details), locale.as_str(), PATH),
    )
    .await
    .map(|_| ())
}

async fn run(send: impl Fn(Said) -> bool + Send + Sync + 'static) -> zbus::Result<()> {
    let bus = Connection::system().await?;
    let agent = Agent {
        send: Box::new(send),
        waiting: Mutex::new(HashMap::new()),
    };
    bus.object_server().at(PATH, agent).await?;
    let dbus = DBusProxy::new(&bus).await?;
    let mut owners = dbus.receive_name_owner_changed_with_args(&[(0, AUTHORITY)]).await?;
    // Why it is not the agent is said once; another agent there already is
    // the usual reason, and then it stays out of the way.
    let mut said = false;
    loop {
        let registered = match session_id(&bus).await {
            Some(session) => register(&bus, &session).await,
            None => Err(zbus::Error::Failure("no login session to be the agent of".into())),
        };
        match registered {
            Ok(()) => tracing::info!("polkit: the session's authentication agent"),
            Err(error) if !said => {
                tracing::warn!(%error, "not the polkit authentication agent");
                said = true;
            }
            Err(_) => {}
        }
        // The authority gone and back has forgotten its agents: again then.
        loop {
            let Some(change) = owners.next().await else {
                return Err(zbus::Error::Failure("the system bus went away".into()));
            };
            if change.args().is_ok_and(|args| args.new_owner().is_some()) {
                break;
            }
        }
    }
}

/// The agent on a thread of its own: `send` hears what the authority asks.
/// It waits for nothing but the bus: no timer runs.
pub fn listen(send: impl Fn(Said) -> bool + Send + Sync + 'static) {
    let spawned = std::thread::Builder::new().name("polkit".into()).spawn(move || {
        if let Err(error) = zbus::block_on(run(send)) {
            tracing::warn!(%error, "no polkit authentication agent");
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for polkit");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helpers_lines_are_read_as_polkit_writes_them() {
        assert_eq!(
            parse("PAM_PROMPT_ECHO_OFF Password: \n"),
            Some(Line::Prompt {
                text: "Password:".into(),
                echo: false
            })
        );
        assert_eq!(
            parse("PAM_PROMPT_ECHO_ON login:"),
            Some(Line::Prompt {
                text: "login:".into(),
                echo: true
            })
        );
        assert_eq!(
            parse("PAM_PROMPT_ECHO_OFF"),
            Some(Line::Prompt {
                text: String::new(),
                echo: false
            })
        );
        assert_eq!(
            parse("PAM_ERROR_MSG Too many tries\n"),
            Some(Line::Error("Too many tries".into()))
        );
        assert_eq!(
            parse("PAM_TEXT_INFO Touch the reader"),
            Some(Line::Info("Touch the reader".into()))
        );
        assert_eq!(parse("SUCCESS\n"), Some(Line::Success));
        assert_eq!(parse("FAILURE\n"), Some(Line::Failure));
        assert_eq!(parse("PAM_PROMPT_ECHO_OFFER x"), None);
        assert_eq!(parse("hello"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn escapes_come_back_as_what_they_stood_for() {
        assert_eq!(unescape(r"a\tb\\c\042d"), "a\tb\\c\"d");
        // Bytes outside ASCII come as octal, a letter's bytes one by one.
        assert_eq!(
            unescape(r"\320\237\320\260\321\200\320\276\320\273\321\214:"),
            "\u{41f}\u{430}\u{440}\u{43e}\u{43b}\u{44c}:"
        );
        assert_eq!(
            parse(r"PAM_TEXT_INFO two\nlines"),
            Some(Line::Info("two\nlines".into()))
        );
        assert_eq!(unescape("ends with \\"), "ends with \\");
    }

    #[test]
    fn the_helper_is_the_one_named_else_the_socket_else_the_program() {
        let program = "/run/wrappers/bin/polkit-agent-helper-1";
        assert_eq!(
            helper_in("/zyxw/helper", true, Some(program)),
            Some(Source::Suid("/zyxw/helper".into()))
        );
        assert_eq!(helper_in("", true, None), Some(Source::Socket));
        // The system's, where there is one: it needs no setuid.
        assert_eq!(helper_in("", true, Some(program)), Some(Source::Socket));
        assert_eq!(helper_in("", false, Some(program)), Some(Source::Suid(program.into())));
        assert_eq!(helper_in("", false, None), None);
    }

    #[test]
    fn a_wiped_password_is_empty() {
        let mut secret = String::from("zyxw-secret");
        wipe(&mut secret);
        assert!(secret.is_empty());
    }

    #[test]
    fn users_are_named_from_passwd_the_own_one_first() {
        let passwd = "root:x:0:0:System administrator:/root:/bin/sh\nzyxw:x:1000:100::/home/zyxw:/bin/sh\n";
        assert_eq!(passwd_name(passwd, 1000).as_deref(), Some("zyxw"));
        assert_eq!(passwd_name(passwd, 0).as_deref(), Some("root"));
        assert_eq!(passwd_name(passwd, 7), None);
        let identity = |kind: &str, key: &str, uid: u32| {
            let mut details = HashMap::new();
            details.insert(key.to_owned(), OwnedVariant::from(uid));
            (kind.to_owned(), details)
        };
        let sent = vec![
            identity("unix-user", "uid", 0),
            identity("unix-group", "gid", 1),
            identity("unix-user", "uid", 1000),
            identity("unix-user", "uid", 0),
        ];
        assert_eq!(uids(&sent, Some(1000)), vec![1000, 0]);
        assert_eq!(uids(&sent, Some(5)), vec![0, 1000]);
        assert_eq!(uids(&sent, None), vec![0, 1000]);
    }
}
