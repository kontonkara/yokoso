//! A secret agent for the stand: registers with the manager and answers
//! each question for a secret with the next of the passphrases it was
//! started with, and refuses once they run out.
//!
//!   fake_nm agent first-try second-try

use std::sync::Mutex;

use zbus::{Connection, OwnedObjectPath, interface};

use crate::names::{AGENT_PATH, Face, Fault, NM, Object};
use crate::settings::{self, SECURITY, Settings};

struct Agent(Mutex<Vec<String>>);

#[interface(name = "org.freedesktop.NetworkManager.SecretAgent")]
impl Agent {
    fn get_secrets(
        &self,
        connection: Settings,
        connection_path: OwnedObjectPath,
        setting_name: &str,
        hints: Vec<String>,
        flags: u32,
    ) -> Result<Settings, Fault> {
        let _ = (connection, hints);
        println!("asked {connection_path} {setting_name} {flags}");
        let mut left = self.0.lock().unwrap();
        if left.is_empty() {
            return Err(Fault::new("SecretAgent.UserCanceled", "the user canceled"));
        }
        let psk = left.remove(0);
        let mut secrets = Settings::new();
        settings::put(&mut secrets, SECURITY, "psk", psk);
        Ok(secrets)
    }

    fn cancel_get_secrets(&self, connection_path: OwnedObjectPath, setting_name: &str) {
        println!("canceled {connection_path} {setting_name}");
    }
}

pub fn run(answers: Vec<String>) -> zbus::Result<()> {
    zbus::block_on(async {
        let bus = Connection::system().await?;
        bus.object_server().at(AGENT_PATH, Agent(Mutex::new(answers))).await?;
        bus.call_method(
            Some(NM),
            Object::Agents.path(),
            Some(Face::Agents.name()),
            "Register",
            &("zyxw.stand.agent",),
        )
        .await?;
        println!("registered");
        std::future::pending::<()>().await;
        Ok(())
    })
}
