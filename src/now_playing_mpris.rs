//! Now playing on Linux: MPRIS, the media players' own D-Bus interface on the session bus (`org.mpris.MediaPlayer2.*`).
//! Spotify, VLC, Firefox, mpv with a plugin and most others are there. Only the metadata a player gives is read; an
//! art URL is used only if it is a `file://` one (nothing is fetched).

use crate::now_playing::{Art, Backend, Command, Cover, Track, pick_player};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::OwnedValue;

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

/// What a player's `Metadata` says, as far as it's used.
#[derive(Debug, Default, PartialEq)]
pub struct Meta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: String,
    pub length: Option<Duration>,
}

/// Reads a player's `Metadata` (an `a{sv}`).
pub fn read_metadata(map: &HashMap<String, OwnedValue>) -> Meta {
    let text = |key: &str| map.get(key).and_then(|v| String::try_from(v.try_clone().ok()?).ok()).unwrap_or_default();
    // The artists are a list of names; some players give one string.
    let artist = map.get("xesam:artist").and_then(|v| {
        let v = v.try_clone().ok()?;
        Vec::<String>::try_from(v.try_clone().ok()?).ok().map(|names| names.join(", ")).or_else(|| String::try_from(v).ok())
    });
    // The length is in microseconds, an `x` or, from some players, a `t`.
    let length = map.get("mpris:length").and_then(|v| {
        let v = v.try_clone().ok()?;
        i64::try_from(v.try_clone().ok()?).ok().or_else(|| u64::try_from(v).ok().and_then(|n| i64::try_from(n).ok()))
    });
    Meta { title: text("xesam:title"), artist: artist.unwrap_or_default(), album: text("xesam:album"), art_url: text("mpris:artUrl"), length: length.filter(|us| *us > 0).map(|us| Duration::from_micros(us as u64)) }
}

/// The file an art URL names, if it is a `file://` one. `https://` art isn't fetched.
pub fn art_file(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    // `file://localhost/x` and `file:///x`.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = rest.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let path = String::from_utf8(out).ok()?;
    path.starts_with('/').then(|| PathBuf::from(path))
}

/// The players on the bus, polled one at a time. Connects when first asked, and again after the bus goes away.
#[derive(Default)]
pub struct Mpris {
    connection: Option<Connection>,
    /// The bus name of the player being shown, which the commands go to.
    chosen: Option<String>,
    /// Names given by players (their `Identity`), kept to ask once.
    names: HashMap<String, String>,
}

impl Mpris {
    fn players(&mut self, connection: &Connection) -> zbus::Result<Vec<(String, bool)>> {
        let names = zbus::blocking::fdo::DBusProxy::new(connection)?.list_names()?;
        let mut found = Vec::new();
        for name in names {
            let Some(short) = name.as_str().strip_prefix(PREFIX) else { continue };
            // Limoniter has no MPRIS name, but whatever calls itself that isn't shown to itself.
            if short.to_lowercase().starts_with("limoniter") {
                continue;
            }
            let playing = Proxy::new(connection, name.as_str().to_string(), PATH, PLAYER).and_then(|p| p.get_property::<String>("PlaybackStatus")).is_ok_and(|s| s == "Playing");
            found.push((name.as_str().to_string(), playing));
        }
        Ok(found)
    }

    fn read(&mut self, connection: &Connection) -> zbus::Result<Option<Track>> {
        let found = self.players(connection)?;
        let shown: Vec<(String, bool)> = found.iter().map(|(n, p)| (n.strip_prefix(PREFIX).unwrap_or(n).to_string(), *p)).collect();
        let Some(index) = pick_player(&shown) else {
            self.chosen = None;
            return Ok(None);
        };
        let bus = found[index].0.clone();
        self.chosen = Some(bus.clone());
        let player = Proxy::new(connection, bus.clone(), PATH, PLAYER)?;
        let meta = read_metadata(&player.get_property::<HashMap<String, OwnedValue>>("Metadata")?);
        let position = player.get_property::<i64>("Position").ok().filter(|us| *us >= 0).map(|us| Duration::from_micros(us as u64));
        let app = match self.names.get(&bus) {
            Some(name) => name.clone(),
            None => {
                let identity = Proxy::new(connection, bus.clone(), PATH, "org.mpris.MediaPlayer2").and_then(|p| p.get_property::<String>("Identity")).unwrap_or_else(|_| shown[index].0.clone());
                self.names.insert(bus.clone(), identity.clone());
                identity
            }
        };
        let cover = art_file(&meta.art_url).map(|path| Cover { key: path.to_string_lossy().into_owned(), art: Art::File(path) });
        Ok(Some(Track { app, title: meta.title, artist: meta.artist, album: meta.album, playing: found[index].1, position, length: meta.length, cover }))
    }
}

impl Backend for Mpris {
    fn poll(&mut self) -> Option<Track> {
        if self.connection.is_none() {
            self.connection = Connection::session().ok();
        }
        let connection = self.connection.clone()?;
        match self.read(&connection) {
            Ok(track) => track,
            Err(_) => {
                // The bus went away, or a player did mid-question: connect afresh next time.
                self.connection = None;
                None
            }
        }
    }

    fn send(&mut self, command: Command) {
        let (Some(connection), Some(bus)) = (&self.connection, &self.chosen) else { return };
        let method = match command {
            Command::Play => "Play",
            Command::Pause => "Pause",
            Command::Next => "Next",
            Command::Previous => "Previous",
        };
        if let Ok(player) = Proxy::new(connection, bus.clone(), PATH, PLAYER) {
            let _ = player.call_method(method, &());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    fn sample() -> HashMap<String, OwnedValue> {
        let mut map = HashMap::new();
        map.insert("xesam:title".to_string(), OwnedValue::try_from(Value::from("Blue Monday")).unwrap());
        map.insert("xesam:artist".to_string(), OwnedValue::try_from(Value::from(vec!["New Order", "Others"])).unwrap());
        map.insert("xesam:album".to_string(), OwnedValue::try_from(Value::from("Power, Corruption & Lies")).unwrap());
        map.insert("mpris:artUrl".to_string(), OwnedValue::try_from(Value::from("file:///tmp/My%20Art/cover.png")).unwrap());
        map.insert("mpris:length".to_string(), OwnedValue::try_from(Value::from(449_000_000_i64)).unwrap());
        map
    }

    #[test]
    fn metadata_is_read_from_an_a_sv_value() {
        let meta = read_metadata(&sample());
        assert_eq!((meta.title.as_str(), meta.artist.as_str(), meta.album.as_str()), ("Blue Monday", "New Order, Others", "Power, Corruption & Lies"));
        assert_eq!(meta.length, Some(Duration::from_secs(449)));
        assert_eq!(art_file(&meta.art_url), Some(PathBuf::from("/tmp/My Art/cover.png")));
    }

    #[test]
    fn spotify_gives_an_unsigned_length_a_single_artist_string_and_web_art() {
        let mut map = HashMap::new();
        map.insert("mpris:length".to_string(), OwnedValue::try_from(Value::from(215_000_000_u64)).unwrap());
        map.insert("xesam:artist".to_string(), OwnedValue::try_from(Value::from("Solo")).unwrap());
        map.insert("mpris:artUrl".to_string(), OwnedValue::try_from(Value::from("https://i.scdn.co/image/abc")).unwrap());
        let meta = read_metadata(&map);
        assert_eq!(meta.length, Some(Duration::from_secs(215)));
        assert_eq!(meta.artist, "Solo");
        assert_eq!(art_file(&meta.art_url), None, "only file:// art is used");
        assert_eq!(read_metadata(&HashMap::new()), Meta::default());
    }
}
