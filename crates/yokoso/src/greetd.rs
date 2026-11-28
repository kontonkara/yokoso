//! greetd's IPC: a Unix socket at `$GREETD_SOCK`, each message the length
//! of its JSON in four bytes of the machine's own order, then the JSON. The
//! greeter asks, greetd answers each once; a thread does the waiting.

use std::{
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    sync::mpsc,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// What a greeter asks of greetd.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// A login begun for `username`: questions follow, or success at once.
    CreateSession { username: String },
    /// The answer to a question; none for one that only told something.
    PostAuthMessageResponse { response: Option<String> },
    /// The session to start once the greeter is gone: its command, and
    /// what is added to its environment, as `NAME=value`.
    StartSession {
        cmd: Vec<String>,
        #[serde(default)]
        env: Vec<String>,
    },
    /// The login begun is given up, as after a wrong password.
    CancelSession,
}

/// What greetd answers.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Success,
    Error {
        error_type: Failure,
        description: String,
    },
    AuthMessage {
        auth_message_type: Ask,
        auth_message: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    /// The answers were not taken: a wrong password.
    AuthError,
    /// Anything else.
    Error,
}

/// What a question wants: an answer typed in the open or in secret, or
/// nothing, as it only tells something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    Visible,
    Secret,
    Info,
    Error,
}

/// The longest message taken: greetd's are a few lines at most.
const LONGEST: u32 = 1 << 20;

/// Writes `message` framed.
pub fn write(to: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let json = serde_json::to_vec(message)?;
    let length = u32::try_from(json.len()).map_err(|_| io::Error::other("a message too long"))?;
    to.write_all(&length.to_ne_bytes())?;
    to.write_all(&json)?;
    to.flush()
}

/// Reads one framed message.
pub fn read<T: DeserializeOwned>(from: &mut impl Read) -> io::Result<T> {
    let mut length = [0u8; 4];
    from.read_exact(&mut length)?;
    let length = u32::from_ne_bytes(length);
    if length > LONGEST {
        return Err(io::Error::other(format!("a message of {length} bytes")));
    }
    let mut json = vec![0u8; length as usize];
    from.read_exact(&mut json)?;
    Ok(serde_json::from_slice(&json)?)
}

/// Connects to greetd and serves it on a thread: each request sent to what
/// is given back is written, and its answer given to `answer`; an error
/// ends it. `answer` saying false ends it too.
pub fn connect(
    answer: impl Fn(Result<Response, String>) -> bool + Send + 'static,
) -> Result<mpsc::Sender<Request>, String> {
    let path = std::env::var_os("GREETD_SOCK").ok_or("GREETD_SOCK is not set: greetd runs the greeter")?;
    let mut stream = UnixStream::connect(&path).map_err(|error| format!("{}: {error}", path.to_string_lossy()))?;
    let (requests, asked) = mpsc::channel::<Request>();
    std::thread::Builder::new()
        .name("greetd".into())
        .spawn(move || {
            for request in asked {
                let answered = write(&mut stream, &request).and_then(|()| read::<Response>(&mut stream));
                let failed = answered.is_err();
                if !answer(answered.map_err(|error| error.to_string())) || failed {
                    return;
                }
            }
        })
        .map_err(|error| error.to_string())?;
    Ok(requests)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn value(message: &impl Serialize) -> Value {
        serde_json::to_value(message).unwrap()
    }

    #[test]
    fn requests_are_the_json_greetd_reads() {
        assert_eq!(
            value(&Request::CreateSession { username: "ann".into() }),
            json!({ "type": "create_session", "username": "ann" })
        );
        assert_eq!(
            value(&Request::PostAuthMessageResponse {
                response: Some("secret".into())
            }),
            json!({ "type": "post_auth_message_response", "response": "secret" })
        );
        assert_eq!(
            value(&Request::PostAuthMessageResponse { response: None }),
            json!({ "type": "post_auth_message_response", "response": null })
        );
        assert_eq!(
            value(&Request::StartSession {
                cmd: vec!["niri".into(), "--session".into()],
                env: vec!["XDG_SESSION_TYPE=wayland".into()],
            }),
            json!({ "type": "start_session", "cmd": ["niri", "--session"], "env": ["XDG_SESSION_TYPE=wayland"] })
        );
        assert_eq!(value(&Request::CancelSession), json!({ "type": "cancel_session" }));
    }

    #[test]
    fn answers_are_read_from_the_json_greetd_writes() {
        let read = |text: &str| serde_json::from_str::<Response>(text).unwrap();
        assert_eq!(read(r#"{"type":"success"}"#), Response::Success);
        assert_eq!(
            read(r#"{"type":"error","error_type":"auth_error","description":"no"}"#),
            Response::Error {
                error_type: Failure::AuthError,
                description: "no".into()
            }
        );
        assert_eq!(
            read(r#"{"type":"auth_message","auth_message_type":"secret","auth_message":"Password:"}"#),
            Response::AuthMessage {
                auth_message_type: Ask::Secret,
                auth_message: "Password:".into()
            }
        );
        for (word, ask) in [("visible", Ask::Visible), ("info", Ask::Info), ("error", Ask::Error)] {
            let text = format!(r#"{{"type":"auth_message","auth_message_type":"{word}","auth_message":""}}"#);
            assert!(matches!(read(&text), Response::AuthMessage { auth_message_type, .. } if auth_message_type == ask));
        }
        assert!(serde_json::from_str::<Response>(r#"{"type":"else"}"#).is_err());
    }

    #[test]
    fn a_message_is_its_length_then_its_json() {
        let mut wire = Vec::new();
        write(&mut wire, &Request::CancelSession).unwrap();
        let json = br#"{"type":"cancel_session"}"#;
        assert_eq!(wire[..4], (json.len() as u32).to_ne_bytes());
        assert_eq!(&wire[4..], json);
        // Two in a row are read one by one, and what is cut short is an error.
        write(&mut wire, &Request::CreateSession { username: "ann".into() }).unwrap();
        let mut from = wire.as_slice();
        assert_eq!(read::<Request>(&mut from).unwrap(), Request::CancelSession);
        assert_eq!(
            read::<Request>(&mut from).unwrap(),
            Request::CreateSession { username: "ann".into() }
        );
        assert!(read::<Request>(&mut from).is_err());
        assert!(read::<Request>(&mut &wire[..7]).is_err());
    }

    #[test]
    fn a_length_past_reason_is_refused() {
        let wire = u32::MAX.to_ne_bytes();
        assert!(read::<Response>(&mut wire.as_slice()).is_err());
    }
}
