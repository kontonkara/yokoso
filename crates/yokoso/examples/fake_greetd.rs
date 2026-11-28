//! A stand-in for greetd, for the stand: it listens where it is told,
//! takes one user with one password, and writes down the session it is
//! asked to start. Nothing is logged in to and nothing is started.
//!
//!   fake_greetd SOCKET RECORD [--notes]
//!
//! The user is `zyxwuser`, the password `zyxwpass`. With `--notes` each
//! login first tells something and warns of something, as PAM modules do,
//! before it asks for the password. As greetd, it takes no second login
//! until the one begun is cancelled. RECORD gets the command and the
//! environment of `start_session`, as JSON.

#[allow(dead_code)]
#[path = "../src/greetd.rs"]
mod greetd;

use std::os::unix::net::{UnixListener, UnixStream};

use greetd::{Ask, Failure, Request, Response};

const USER: &str = "zyxwuser";
const PASSWORD: &str = "zyxwpass";

/// What a login is asked at `step`.
fn question(notes: bool, step: usize) -> Response {
    let (ask, text) = match (notes, step) {
        (true, 0) => (Ask::Info, "The stand-in greetd says hello"),
        (true, 1) => (Ask::Error, "The stand-in greetd warns of nothing"),
        _ => (Ask::Secret, "Password:"),
    };
    Response::AuthMessage {
        auth_message_type: ask,
        auth_message: text.into(),
    }
}

fn error(description: &str) -> Response {
    Response::Error {
        error_type: Failure::Error,
        description: description.into(),
    }
}

/// One greeter served until it goes.
fn serve(mut stream: UnixStream, record: &str, notes: bool) -> std::io::Result<()> {
    // The login begun: who for, and how many of its questions are answered.
    let mut login: Option<(String, usize)> = None;
    let mut let_in = false;
    let questions = if notes { 3 } else { 1 };
    loop {
        let request: Request = greetd::read(&mut stream)?;
        eprintln!(
            "{}",
            serde_json::to_string(&request)
                .unwrap_or_default()
                .replace(PASSWORD, "(the password)")
        );
        let answer = match request {
            Request::CreateSession { .. } if login.is_some() => error("a session is already being configured"),
            Request::CreateSession { username } => {
                login = Some((username, 0));
                question(notes, 0)
            }
            Request::PostAuthMessageResponse { response } => match &mut login {
                None => error("no session under configuration"),
                Some((user, step)) => {
                    *step += 1;
                    if *step < questions {
                        question(notes, *step)
                    } else if *step == questions && user == USER && response.as_deref() == Some(PASSWORD) {
                        let_in = true;
                        Response::Success
                    } else {
                        Response::Error {
                            error_type: Failure::AuthError,
                            description: "pam_authenticate: AUTH_ERR".into(),
                        }
                    }
                }
            },
            Request::CancelSession => {
                login = None;
                let_in = false;
                Response::Success
            }
            Request::StartSession { cmd, env } if let_in => {
                std::fs::write(record, serde_json::json!({ "cmd": cmd, "env": env }).to_string())?;
                Response::Success
            }
            Request::StartSession { .. } => error("session is not ready"),
        };
        greetd::write(&mut stream, &answer)?;
    }
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(socket), Some(record)) = (args.first(), args.get(1)) else {
        eprintln!("usage: fake_greetd SOCKET RECORD [--notes]");
        std::process::exit(2);
    };
    let notes = args.iter().any(|arg| arg == "--notes");
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket)?;
    for stream in listener.incoming() {
        // A greeter gone is the end of its login, and the next one is taken.
        if let Err(error) = serve(stream?, record, notes) {
            eprintln!("greeter gone: {error}");
        }
    }
    Ok(())
}
