//! A media player for the stand, by MPRIS: a track that plays, pauses,
//! skips, seeks, shuffles and loops, saying so as players do, and writing
//! down each call to the file it is given.
//!
//!   fake_player LOG

use std::{collections::HashMap, io::Write};

use zbus::{Connection, ObjectPath, OwnedVariant, Variant, interface, object_server::SignalEmitter};

fn note(log: &str, line: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(file, "{line}");
    }
}

struct Root;

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    #[zbus(property)]
    fn identity(&self) -> &str {
        "Fake player"
    }
}

struct Player {
    log: String,
    playing: bool,
    track: usize,
    position: i64,
    shuffle: bool,
    loop_status: String,
}

const TRACKS: [(&str, &str, &str); 2] = [
    ("First song", "The band", "Debut Album"),
    ("Second song", "The band", "Debut Album"),
];

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    async fn play_pause(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        note(&self.log, "play-pause");
        self.playing = !self.playing;
        let _ = self.playback_status_changed(&emitter).await;
    }

    async fn next(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        note(&self.log, "next");
        self.track = (self.track + 1) % TRACKS.len();
        self.position = 0;
        let _ = self.metadata_changed(&emitter).await;
    }

    async fn previous(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        note(&self.log, "previous");
        self.track = (self.track + TRACKS.len() - 1) % TRACKS.len();
        self.position = 0;
        let _ = self.metadata_changed(&emitter).await;
    }

    async fn set_position(&mut self, _track_id: ObjectPath<'_>, position: i64) {
        note(&self.log, &format!("seek:{position}"));
        self.position = position;
    }

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        if self.playing { "Playing" } else { "Paused" }
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedVariant> {
        let (title, artist, album) = TRACKS[self.track];
        let owned = |value: Variant<'_>| value.try_to_owned().expect("plain values");
        let track_id = ObjectPath::try_from(format!("/org/mpris/track/{}", self.track)).expect("valid path");
        HashMap::from([
            ("mpris:trackid".to_owned(), owned(Variant::from(track_id))),
            ("mpris:length".to_owned(), owned(Variant::from(185_000_000_i64))),
            ("xesam:title".to_owned(), owned(Variant::from(title.to_owned()))),
            ("xesam:artist".to_owned(), owned(Variant::from(vec![artist.to_owned()]))),
            ("xesam:album".to_owned(), owned(Variant::from(album.to_owned()))),
        ])
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        self.position
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.shuffle
    }

    #[zbus(property)]
    async fn set_shuffle(&mut self, on: bool, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        note(&self.log, &format!("shuffle:{on}"));
        self.shuffle = on;
        let _ = self.shuffle_changed(&emitter).await;
    }

    #[zbus(property)]
    fn loop_status(&self) -> &str {
        &self.loop_status
    }

    #[zbus(property)]
    async fn set_loop_status(&mut self, status: String, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        note(&self.log, &format!("loop:{status}"));
        self.loop_status = status;
        let _ = self.loop_status_changed(&emitter).await;
    }
}

fn main() -> zbus::Result<()> {
    let log = std::env::args().nth(1).expect("usage: fake_player LOG");
    zbus::block_on(async {
        let bus = Connection::session().await?;
        bus.object_server().at("/org/mpris/MediaPlayer2", Root).await?;
        bus.object_server()
            .at(
                "/org/mpris/MediaPlayer2",
                Player {
                    log,
                    playing: true,
                    track: 0,
                    position: 42_000_000,
                    shuffle: false,
                    loop_status: "None".into(),
                },
            )
            .await?;
        bus.request_name("org.mpris.MediaPlayer2.fake").await?;
        std::future::pending::<()>().await;
        Ok(())
    })
}
