//! Media players, by MPRIS on the session bus: all active players ordered by
//! recency (playing first, else paused last), with full track metadata,
//! position, shuffle, and repeat. Read again on each player's own signals;
//! never on a timer.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use futures_util::{StreamExt, stream::select_all};
use zbus::{
    Connection, MatchRule, MessageStream, ObjectPath, OwnedObjectPath, OwnedVariant, Proxy, Variant, fdo::DBusProxy,
};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

/// MPRIS `LoopStatus`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoopStatus {
    #[default]
    None,
    Playlist,
    Track,
}

impl LoopStatus {
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "None" => Some(Self::None),
            "Playlist" => Some(Self::Playlist),
            "Track" => Some(Self::Track),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Playlist => "Playlist",
            Self::Track => "Track",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Playlist,
            Self::Playlist => Self::Track,
            Self::Track => Self::None,
        }
    }
}

/// A player with a track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playing {
    /// Its bus name.
    pub name: String,
    /// What it calls itself: "Firefox", "mpv".
    pub identity: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_id: Option<String>,
    pub art_url: String,
    pub length_us: Option<i64>,
    pub position_us: Option<i64>,
    pub position_at: Option<Instant>,
    pub rate: f64,
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_seek: bool,
    pub shuffle: Option<bool>,
    pub loop_status: Option<LoopStatus>,
}

impl Playing {
    /// Estimated playback position in microseconds at `now`, clamped to track
    /// length when known.
    pub fn position_at_time(&self, now: Instant) -> Option<i64> {
        let base = self.position_us?;
        let pos = if self.playing {
            let elapsed = self
                .position_at
                .map(|at| now.saturating_duration_since(at).as_secs_f64())
                .unwrap_or(0.0);
            let rate = if self.rate > 0.0 { self.rate } else { 1.0 };
            base + (elapsed * rate * 1_000_000.0).round() as i64
        } else {
            base
        };
        let pos = pos.max(0);
        Some(match self.length_us {
            Some(len) if len > 0 => pos.min(len),
            _ => pos,
        })
    }

    /// Equality ignoring `position_at` timestamp drift when nothing else
    /// changed (for deduping updates).
    fn same_snapshot(&self, other: &Self) -> bool {
        self.name == other.name
            && self.identity == other.identity
            && self.title == other.title
            && self.artist == other.artist
            && self.album == other.album
            && self.track_id == other.track_id
            && self.art_url == other.art_url
            && self.length_us == other.length_us
            && self.position_us == other.position_us
            && self.playing == other.playing
            && self.can_prev == other.can_prev
            && self.can_next == other.can_next
            && self.can_seek == other.can_seek
            && self.shuffle == other.shuffle
            && self.loop_status == other.loop_status
    }
}

/// What the bar or media popup asks of a player.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    PlayPause(String),
    Next(String),
    Previous(String),
    Seek {
        name: String,
        track_id: String,
        position_us: i64,
    },
    Shuffle(String, bool),
    LoopStatus(String, LoopStatus),
    RefreshPosition(String),
}

/// Players ordered with the best choice first: playing ones most-recent first,
/// then paused ones most-recent first.
pub fn ordered(players: &[Playing], order: &[String]) -> Vec<Playing> {
    let rank = |name: &str| order.iter().position(|known| known == name).unwrap_or(0);
    let mut list = players.to_vec();
    list.sort_by(|a, b| {
        b.playing
            .cmp(&a.playing)
            .then_with(|| rank(&b.name).cmp(&rank(&a.name)))
            .then_with(|| a.name.cmp(&b.name))
    });
    list
}

/// Of the players, the one to show: one playing, the last to start; else
/// the last one paused; none stopped.
#[cfg(test)]
pub fn chosen(players: &[Playing], order: &[String]) -> Option<Playing> {
    ordered(players, order).into_iter().next()
}

fn meta_string(metadata: &HashMap<String, OwnedVariant>, key: &str) -> String {
    metadata
        .get(key)
        .and_then(|v| String::try_from(v.clone()).ok())
        .unwrap_or_default()
}

fn meta_track_id(metadata: &HashMap<String, OwnedVariant>) -> Option<String> {
    let value = metadata.get("mpris:trackid")?;
    if let Ok(path) = OwnedObjectPath::try_from(value.clone()) {
        return Some(path.to_string());
    }
    String::try_from(value.clone()).ok()
}

fn meta_i64(metadata: &HashMap<String, OwnedVariant>, key: &str) -> Option<i64> {
    let value = metadata.get(key)?;
    i64::try_from(value.clone())
        .ok()
        .or_else(|| u64::try_from(value.clone()).ok().and_then(|v| i64::try_from(v).ok()))
        .or_else(|| i32::try_from(value.clone()).ok().map(i64::from))
        .or_else(|| u32::try_from(value.clone()).ok().map(i64::from))
}

async fn read(bus: &Connection, name: &str) -> zbus::Result<Option<Playing>> {
    let player = Proxy::new(bus, name.to_owned(), PATH, PLAYER).await?;
    let status: String = player.get_property("PlaybackStatus").await.unwrap_or_default();
    if status != "Playing" && status != "Paused" {
        return Ok(None);
    }
    let metadata: HashMap<String, OwnedVariant> = player.get_property("Metadata").await.unwrap_or_default();
    let title = meta_string(&metadata, "xesam:title");
    let artist = metadata
        .get("xesam:artist")
        .and_then(|v| Vec::<String>::try_from(v.clone()).ok())
        .map(|all| all.join(", "))
        .unwrap_or_default();
    let album = meta_string(&metadata, "xesam:album");
    let track_id = meta_track_id(&metadata);
    let art_url = meta_string(&metadata, "mpris:artUrl");
    let length_us = meta_i64(&metadata, "mpris:length").filter(|&len| len > 0);
    let position_us = player.get_property::<i64>("Position").await.ok();
    let position_at = position_us.map(|_| Instant::now());
    let rate = player.get_property::<f64>("Rate").await.unwrap_or(1.0);
    let can_prev = player.get_property("CanGoPrevious").await.unwrap_or(false);
    let can_next = player.get_property("CanGoNext").await.unwrap_or(false);
    let can_seek = player.get_property("CanSeek").await.unwrap_or(false);
    let shuffle = player.get_property::<bool>("Shuffle").await.ok();
    let loop_status = player
        .get_property::<String>("LoopStatus")
        .await
        .ok()
        .and_then(|word| LoopStatus::parse(&word));
    let root = Proxy::new(bus, name.to_owned(), PATH, "org.mpris.MediaPlayer2").await?;
    Ok(Some(Playing {
        name: name.to_owned(),
        identity: root.get_property("Identity").await.unwrap_or_default(),
        title,
        artist,
        album,
        track_id,
        art_url,
        length_us,
        position_us,
        position_at,
        rate,
        playing: status == "Playing",
        can_prev,
        can_next,
        can_seek,
        shuffle,
        loop_status,
    }))
}

enum Wake {
    /// A player's properties changed, by its unique name.
    Changed(String),
    /// A player emitted `Seeked(position_us)`, by its unique name.
    Seeked(String, i64),
    /// A name came or went.
    Names,
    Ask(Ask),
}

async fn run(send: &impl Fn(Vec<Playing>) -> bool, asks: async_channel::Receiver<Ask>) -> zbus::Result<()> {
    // Signals on a connection of their own: on the one that asks, a burst of
    // them filling its queue would hold back the replies, for ever.
    let listening = Connection::session().await?;
    let bus = Connection::session().await?;
    let dbus = DBusProxy::new(&bus).await?;
    let prop_rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .member("PropertiesChanged")
        .path(PATH)
        .build()?;
    let seek_rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(PLAYER)
        .member("Seeked")
        .path(PATH)
        .build()?;
    let changes = MessageStream::for_match_rule(prop_rule, &listening, None).await?;
    let seeks = MessageStream::for_match_rule(seek_rule, &listening, None).await?;
    let mut wakes = select_all([
        changes
            .map(|message| match message {
                Ok(message) => Wake::Changed(
                    message
                        .header()
                        .sender()
                        .map(|sender| sender.to_string())
                        .unwrap_or_default(),
                ),
                Err(_) => Wake::Names,
            })
            .boxed(),
        seeks
            .map(|message| match message {
                Ok(message) => {
                    let sender = message
                        .header()
                        .sender()
                        .map(|sender| sender.to_string())
                        .unwrap_or_default();
                    match message.body().deserialize::<i64>() {
                        Ok(pos) => Wake::Seeked(sender, pos),
                        Err(_) => Wake::Changed(sender),
                    }
                }
                Err(_) => Wake::Names,
            })
            .boxed(),
        DBusProxy::new(&listening)
            .await?
            .receive_name_owner_changed()
            .await?
            .map(|_| Wake::Names)
            .boxed(),
        asks.map(Wake::Ask).boxed(),
    ]);
    // Each player by name, its unique name, and in the order they last
    // started playing.
    let mut players: HashMap<String, Playing> = HashMap::new();
    let mut owners: HashMap<String, String> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut fresh = true;
    let mut last: Option<Vec<Playing>> = None;
    loop {
        if fresh {
            fresh = false;
            let names: Vec<String> = dbus
                .list_names()
                .await?
                .into_iter()
                .map(|name| name.to_string())
                .filter(|name| name.starts_with(PREFIX))
                .collect();
            players.retain(|name, _| names.contains(name));
            owners.retain(|_, name| names.contains(name));
            for name in &names {
                if !owners.values().any(|known| known == name)
                    && let Ok(bus_name) = zbus::names::BusName::try_from(name.as_str())
                    && let Ok(owner) = dbus.get_name_owner(bus_name).await
                {
                    owners.insert(owner.to_string(), name.clone());
                }
                if !players.contains_key(name)
                    && let Ok(Some(player)) = read(&bus, name).await
                {
                    if player.playing {
                        order.retain(|other| other != name);
                        order.push(name.clone());
                    }
                    players.insert(name.clone(), player);
                }
            }
        }
        let all: Vec<Playing> = players.values().cloned().collect();
        let now = ordered(&all, &order);
        let unchanged = last
            .as_ref()
            .is_some_and(|prev| prev.len() == now.len() && prev.iter().zip(&now).all(|(a, b)| a.same_snapshot(b)));
        if !unchanged {
            if !send(now.clone()) {
                return Ok(());
            }
            last = Some(now);
        }
        match wakes.next().await {
            Some(Wake::Changed(owner)) => {
                if let Some(name) = owners.get(&owner).cloned() {
                    match read(&bus, &name).await {
                        Ok(Some(player)) => {
                            let started = player.playing && !players.get(&name).is_some_and(|was| was.playing);
                            if started {
                                order.retain(|other| *other != name);
                                order.push(name.clone());
                            }
                            players.insert(name, player);
                        }
                        _ => {
                            players.remove(&name);
                        }
                    }
                } else {
                    fresh = true;
                }
            }
            Some(Wake::Seeked(owner, pos)) => {
                if let Some(name) = owners.get(&owner).cloned()
                    && let Some(player) = players.get_mut(&name)
                {
                    player.position_us = Some(pos);
                    player.position_at = Some(Instant::now());
                    last = None;
                }
            }
            Some(Wake::Names) => fresh = true,
            Some(Wake::Ask(ask)) => match ask {
                Ask::PlayPause(name) => call_unit(&bus, &name, "PlayPause").await,
                Ask::Next(name) => call_unit(&bus, &name, "Next").await,
                Ask::Previous(name) => call_unit(&bus, &name, "Previous").await,
                Ask::Seek {
                    name,
                    track_id,
                    position_us,
                } => {
                    if let Ok(path) = ObjectPath::try_from(track_id.as_str())
                        && let Ok(proxy) = Proxy::new(&bus, name.clone(), PATH, PLAYER).await
                    {
                        if let Err(error) = proxy.call_method("SetPosition", &(path, position_us)).await {
                            tracing::warn!(%error, name, "a player did not seek");
                        } else if let Some(player) = players.get_mut(&name) {
                            player.position_us = Some(position_us);
                            player.position_at = Some(Instant::now());
                            last = None;
                        }
                    }
                }
                Ask::Shuffle(name, on) => {
                    if let Ok(proxy) = Proxy::new(&bus, name.clone(), PATH, PLAYER).await {
                        if let Err(error) = proxy.set_property("Shuffle", Variant::from(on)).await {
                            tracing::warn!(%error, name, "a player did not set shuffle");
                        } else if let Some(player) = players.get_mut(&name) {
                            player.shuffle = Some(on);
                        }
                    }
                }
                Ask::LoopStatus(name, status) => {
                    if let Ok(proxy) = Proxy::new(&bus, name.clone(), PATH, PLAYER).await {
                        if let Err(error) = proxy.set_property("LoopStatus", Variant::from(status.as_str())).await {
                            tracing::warn!(%error, name, "a player did not set loop status");
                        } else if let Some(player) = players.get_mut(&name) {
                            player.loop_status = Some(status);
                        }
                    }
                }
                Ask::RefreshPosition(name) => {
                    if let Ok(proxy) = Proxy::new(&bus, name.clone(), PATH, PLAYER).await
                        && let Ok(pos) = proxy.get_property::<i64>("Position").await
                        && let Some(player) = players.get_mut(&name)
                    {
                        player.position_us = Some(pos);
                        player.position_at = Some(Instant::now());
                        last = None;
                    }
                }
            },
            None => return Ok(()),
        }
    }
}

async fn call_unit(bus: &Connection, name: &str, method: &str) {
    if let Ok(player) = Proxy::new(bus, name.to_owned(), PATH, PLAYER).await
        && let Err(error) = player.call_method(method, &()).await
    {
        tracing::warn!(%error, name, method, "a player did not answer");
    }
}

/// The players on a thread of their own: `send` hears all active players
/// ordered by recency (empty for none); what is sent on the returned channel
/// goes to the named player.
pub fn listen(send: impl Fn(Vec<Playing>) -> bool + Send + 'static) -> async_channel::Sender<Ask> {
    let (asks, heard) = async_channel::unbounded();
    let spawned = std::thread::Builder::new().name("mpris".into()).spawn(move || {
        loop {
            match zbus::block_on(run(&send, heard.clone())) {
                Ok(()) => return,
                Err(error) => tracing::warn!(%error, "no media players"),
            }
            if !send(Vec::new()) {
                return;
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread for media players");
    }
    asks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(name: &str, playing: bool) -> Playing {
        Playing {
            name: name.into(),
            playing,
            ..Playing::default()
        }
    }

    #[test]
    fn the_one_playing_last_is_shown_else_the_last_paused() {
        let order = vec!["a".to_owned(), "b".to_owned()];
        let both = [player("a", true), player("b", true)];
        assert_eq!(chosen(&both, &order).unwrap().name, "b");
        let one = [player("a", true), player("b", false)];
        assert_eq!(chosen(&one, &order).unwrap().name, "a");
        let none = [player("a", false), player("b", false)];
        assert_eq!(chosen(&none, &order).unwrap().name, "b");
        assert_eq!(chosen(&[], &order), None);
    }

    #[test]
    fn loop_status_cycles_none_playlist_track() {
        assert_eq!(LoopStatus::None.next(), LoopStatus::Playlist);
        assert_eq!(LoopStatus::Playlist.next(), LoopStatus::Track);
        assert_eq!(LoopStatus::Track.next(), LoopStatus::None);
        assert_eq!(LoopStatus::parse("Playlist"), Some(LoopStatus::Playlist));
        assert_eq!(LoopStatus::parse("Unknown"), None);
    }

    #[test]
    fn position_advances_only_while_playing_and_clamps_to_length() {
        let base = Instant::now();
        let mut p = Playing {
            playing: true,
            position_us: Some(10_000_000),
            position_at: Some(base),
            length_us: Some(15_000_000),
            rate: 1.0,
            ..Playing::default()
        };
        assert_eq!(p.position_at_time(base + Duration::from_secs(3)), Some(13_000_000));
        assert_eq!(p.position_at_time(base + Duration::from_secs(10)), Some(15_000_000));
        p.playing = false;
        assert_eq!(p.position_at_time(base + Duration::from_secs(10)), Some(10_000_000));
    }
}
