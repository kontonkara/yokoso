//! polkit's authority for the stand, on the bus it is given as the system's.
//! It keeps who registered as the authentication agent, and at a word from
//! the test asks that agent to authenticate, or takes a request back:
//!
//!   busctl --user call org.freedesktop.PolicyKit1 /stand stand.Polkit Registered
//!   busctl --user call org.freedesktop.PolicyKit1 /stand stand.Polkit Ask sssau COOKIE ACTION MESSAGE 1 UID
//!   busctl --user call org.freedesktop.PolicyKit1 /stand stand.Polkit Cancel s COOKIE
//!   busctl --user call org.freedesktop.PolicyKit1 /stand stand.Polkit Result s COOKIE
//!   busctl --user call org.freedesktop.PolicyKit1 /stand stand.Polkit Responded

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use zbus::{Connection, OwnedVariant, Variant, interface, message::Header};

const AGENT: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";

#[derive(Default)]
struct State {
    /// The agent: its name on the bus, its path, and the session it is for.
    agent: Option<(String, String, String)>,
    /// How each request asked ended, by its cookie: nothing yet, `done`,
    /// or the error's name.
    results: HashMap<String, String>,
    /// The cookies a helper answered for.
    responded: Vec<String>,
}

type Shared = Arc<Mutex<State>>;

struct Authority(Shared);

#[interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl Authority {
    fn register_authentication_agent(
        &self,
        subject: (String, HashMap<String, OwnedVariant>),
        _locale: String,
        object_path: String,
        #[zbus(header)] header: Header<'_>,
    ) -> zbus::fdo::Result<()> {
        let mut state = self.0.lock().unwrap();
        if state.agent.is_some() {
            return Err(zbus::fdo::Error::Failed(
                "An authentication agent already exists for the given subject".into(),
            ));
        }
        let session = subject
            .1
            .get("session-id")
            .and_then(|id| String::try_from(id.clone()).ok())
            .unwrap_or_default();
        let sender = header.sender().map(|name| name.to_string()).unwrap_or_default();
        state.agent = Some((sender, object_path, format!("{} {session}", subject.0)));
        Ok(())
    }

    /// What polkit's helper says once what was typed is right.
    #[zbus(name = "AuthenticationAgentResponse2")]
    fn authentication_agent_response2(
        &self,
        _uid: u32,
        cookie: String,
        _identity: (String, HashMap<String, OwnedVariant>),
    ) {
        self.0.lock().unwrap().responded.push(cookie);
    }
}

struct Stand(Shared);

#[interface(name = "stand.Polkit")]
impl Stand {
    /// The agent's subject and path, or nothing while there is none.
    fn registered(&self) -> String {
        let state = self.0.lock().unwrap();
        state
            .agent
            .as_ref()
            .map(|(_, path, session)| format!("{session} {path}"))
            .unwrap_or_default()
    }

    /// Asks the agent to authenticate one of the users numbered `uids`;
    /// how it ends is kept for `Result`.
    fn ask(
        &self,
        cookie: String,
        action: String,
        message: String,
        uids: Vec<u32>,
        #[zbus(connection)] bus: &Connection,
    ) -> bool {
        let Some((agent, path, _)) = self.0.lock().unwrap().agent.clone() else {
            return false;
        };
        let (bus, shared) = (bus.clone(), self.0.clone());
        std::thread::spawn(move || {
            let identities: Vec<(&str, HashMap<&str, Variant<'_>>)> = uids
                .iter()
                .map(|uid| ("unix-user", HashMap::from([("uid", Variant::from(*uid))])))
                .collect();
            let details: HashMap<&str, &str> = HashMap::new();
            let called = zbus::block_on(bus.call_method(
                Some(agent.as_str()),
                path.as_str(),
                Some(AGENT),
                "BeginAuthentication",
                &(
                    action.as_str(),
                    message.as_str(),
                    "",
                    details,
                    cookie.as_str(),
                    identities,
                ),
            ));
            let result = match called {
                Ok(_) => "done".to_owned(),
                Err(zbus::Error::MethodError(name, _, _)) => name.to_string(),
                Err(error) => error.to_string(),
            };
            shared.lock().unwrap().results.insert(cookie, result);
        });
        true
    }

    /// Takes the request `cookie` names back, as the authority does when
    /// whoever asked went away.
    async fn cancel(&self, cookie: String, #[zbus(connection)] bus: &Connection) -> bool {
        let Some((agent, path, _)) = self.0.lock().unwrap().agent.clone() else {
            return false;
        };
        bus.call_method(
            Some(agent.as_str()),
            path.as_str(),
            Some(AGENT),
            "CancelAuthentication",
            &(cookie.as_str()),
        )
        .await
        .is_ok()
    }

    fn result(&self, cookie: String) -> String {
        self.0.lock().unwrap().results.get(&cookie).cloned().unwrap_or_default()
    }

    fn responded(&self) -> String {
        self.0.lock().unwrap().responded.join(" ")
    }
}

fn main() -> zbus::Result<()> {
    zbus::block_on(async {
        let state = Shared::default();
        let bus = Connection::system().await?;
        let server = bus.object_server();
        server
            .at("/org/freedesktop/PolicyKit1/Authority", Authority(state.clone()))
            .await?;
        server.at("/stand", Stand(state)).await?;
        bus.request_name("org.freedesktop.PolicyKit1").await?;
        std::future::pending::<()>().await;
        Ok(())
    })
}
