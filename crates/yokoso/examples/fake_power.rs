//! A logind for the stand, on the bus it is given as the system's: it does
//! nothing to the machine, only writes down what it is asked, a line each
//! (the method, then whether it was to ask the user), in the file named
//! first. The methods named after it are ones it says it can't do:
//!
//!   fake_power <calls> [Hibernate …]

use std::{io::Write, path::PathBuf};

use zbus::{Connection, interface};

struct Manager {
    calls: PathBuf,
    cant: Vec<String>,
}

impl Manager {
    fn note(&self, method: &str, interactive: bool) {
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&self.calls);
        if let Ok(mut file) = file {
            let _ = writeln!(file, "{method} {interactive}");
        }
    }

    fn can(&self, method: &str) -> String {
        if self.cant.iter().any(|known| known == method) {
            "no".into()
        } else {
            "yes".into()
        }
    }
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn suspend(&self, interactive: bool) {
        self.note("Suspend", interactive);
    }

    fn hibernate(&self, interactive: bool) {
        self.note("Hibernate", interactive);
    }

    fn reboot(&self, interactive: bool) {
        self.note("Reboot", interactive);
    }

    fn power_off(&self, interactive: bool) {
        self.note("PowerOff", interactive);
    }

    fn can_suspend(&self) -> String {
        self.can("Suspend")
    }

    fn can_hibernate(&self) -> String {
        self.can("Hibernate")
    }

    fn can_reboot(&self) -> String {
        self.can("Reboot")
    }

    fn can_power_off(&self) -> String {
        self.can("PowerOff")
    }
}

fn main() -> zbus::Result<()> {
    let mut args = std::env::args().skip(1);
    let calls = PathBuf::from(args.next().expect("the file its calls go to"));
    let cant: Vec<String> = args.collect();
    zbus::block_on(async {
        let bus = Connection::system().await?;
        bus.object_server()
            .at("/org/freedesktop/login1", Manager { calls, cant })
            .await?;
        bus.request_name("org.freedesktop.login1").await?;
        std::future::pending::<()>().await;
        Ok(())
    })
}
