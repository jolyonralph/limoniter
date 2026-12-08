//! A pretend Spotify: answers the Web API's calls from a list of canned replies, and remembers what was asked. Tests use
//! it so that no network is touched; `LIMONITER_FAKE_SPOTIFY=1` starts Limoniter with the demo one, signed in, for trying
//! the panel and for pictures of it without an account.

use crate::spotify_api::{Http, Req, Resp};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::Mutex;

struct Route {
    method: &'static str,
    prefix: String,
    /// The replies in turn; the last one stays.
    replies: VecDeque<Resp>,
}

#[derive(Default)]
pub struct FakeHttp {
    routes: Mutex<Vec<Route>>,
    pub log: Mutex<Vec<Req>>,
}

pub fn reply(status: u16, body: &Value) -> Resp {
    Resp { status, headers: Vec::new(), body: body.to_string().into_bytes() }
}

impl FakeHttp {
    /// For a request whose address starts with `prefix` (the longest such wins), this reply; several for one prefix are given in turn.
    pub fn on(&self, method: &'static str, prefix: &str, resp: Resp) -> &FakeHttp {
        let mut routes = self.routes.lock().unwrap();
        let prefix = if prefix.starts_with("http") { prefix.to_string() } else { crate::spotify_api::api(prefix) };
        match routes.iter_mut().find(|r| r.method == method && r.prefix == prefix) {
            Some(route) => route.replies.push_back(resp),
            None => routes.push(Route { method, prefix, replies: VecDeque::from([resp]) }),
        }
        self
    }

    /// From now on this reply (and no other) for the route.
    #[cfg(test)]
    pub fn replace(&self, method: &'static str, prefix: &str, resp: Resp) {
        let prefix = if prefix.starts_with("http") { prefix.to_string() } else { crate::spotify_api::api(prefix) };
        let mut routes = self.routes.lock().unwrap();
        routes.retain(|r| !(r.method == method && r.prefix == prefix));
        routes.push(Route { method, prefix, replies: VecDeque::from([resp]) });
    }

    /// The requests made so far, as "METHOD address".
    #[cfg(test)]
    pub fn asked(&self) -> Vec<String> {
        self.log.lock().unwrap().iter().map(|r| format!("{} {}", r.method, r.url)).collect()
    }

    /// How many requests started with this address.
    #[cfg(test)]
    pub fn count(&self, method: &str, prefix: &str) -> usize {
        let prefix = if prefix.starts_with("http") { prefix.to_string() } else { crate::spotify_api::api(prefix) };
        self.log.lock().unwrap().iter().filter(|r| r.method == method && r.url.starts_with(&prefix)).count()
    }

    /// The token endpoint answering every request with a token (and a refresh token).
    pub fn with_tokens(&self) -> &FakeHttp {
        self.on("POST", crate::spotify_api::TOKEN_URL, reply(200, &json!({ "access_token": "access-1", "token_type": "Bearer", "expires_in": 3600, "refresh_token": "refresh-1", "scope": crate::spotify_auth::SCOPES })))
    }

    /// The demo account, for pictures and for trying the panel.
    pub fn demo() -> FakeHttp {
        let fake = FakeHttp::default();
        fake.with_tokens();
        fake.on("GET", "/me", reply(200, &json!({ "display_name": "Lemon Grower", "id": "lemon" })));
        fake.on("GET", "/me/playlists", reply(200, &json!({ "total": 4, "next": null, "items": demo_playlists() })));
        fake.on("GET", "/me/tracks", reply(200, &json!({ "total": 3, "next": null, "items": demo_tracks(&["Citrus Sunrise", "Peel Away", "Zest Mode"]).into_iter().map(|t| json!({ "track": t })).collect::<Vec<_>>() })));
        fake.on("GET", "/playlists/", reply(200, &json!({ "total": 9, "next": null, "items": demo_tracks(&["Lemon Drops", "Squeeze the Day", "Sherbet Skies", "Pith and Vinegar", "Bitter Rind Blues", "Zest Mode", "Sour Candy", "Citrus Sunrise", "Peel Away"]).into_iter().map(|t| json!({ "track": t })).collect::<Vec<_>>() })));
        fake.on("GET", "/me/player/devices", reply(200, &json!({ "devices": [demo_device(true), { "id": "dev-2", "name": "Living room", "type": "Speaker", "is_active": false, "volume_percent": 55 }] })));
        fake.on(
            "GET",
            "/me/player",
            reply(200, &json!({ "device": demo_device(true), "repeat_state": "off", "shuffle_state": false, "context": { "uri": "spotify:playlist:pl1" }, "progress_ms": 83_000, "is_playing": true, "item": demo_tracks(&["Lemon Drops"])[0].clone() })),
        );
        for method in ["PUT", "POST"] {
            fake.on(method, "/me/player", Resp { status: 204, ..Resp::default() });
        }
        fake.on("GET", "https://i.scdn.co/", Resp { status: 200, headers: Vec::new(), body: demo_png(64) });
        fake
    }
}

impl Http for FakeHttp {
    fn request(&self, req: &Req) -> Result<Resp, String> {
        self.log.lock().unwrap().push(req.clone());
        let mut routes = self.routes.lock().unwrap();
        let best = routes.iter_mut().filter(|r| r.method == req.method && req.url.starts_with(&r.prefix)).max_by_key(|r| r.prefix.len());
        match best {
            Some(route) => Ok(if route.replies.len() > 1 { route.replies.pop_front().unwrap_or_default() } else { route.replies.front().cloned().unwrap_or_default() }),
            None => Err("the fake has no reply for this".to_string()),
        }
    }
}

fn demo_device(active: bool) -> Value {
    json!({ "id": "dev-1", "name": "Kitchen speaker", "type": "Speaker", "is_active": active, "volume_percent": 40 })
}

fn demo_playlists() -> Vec<Value> {
    ["Lemon Drops", "Late night chiptunes", "Amiga modules", "Focus"]
        .iter()
        .enumerate()
        .map(|(i, name)| json!({ "id": format!("pl{}", i + 1), "uri": format!("spotify:playlist:pl{}", i + 1), "name": name, "owner": { "display_name": "Lemon Grower" }, "tracks": { "total": 9 - i * 2 }, "external_urls": { "spotify": format!("https://open.spotify.com/playlist/pl{}", i + 1) } }))
        .collect()
}

pub fn demo_tracks(names: &[&str]) -> Vec<Value> {
    names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let artists: Vec<Value> = [json!({ "name": "The Zesters" }), json!({ "name": "Pith" })].into_iter().take(1 + i % 2).collect();
            json!({
                "uri": format!("spotify:track:t{}", name.to_lowercase().replace(' ', "")),
                "name": name,
                "duration_ms": 150_000 + i * 17_000,
                "artists": artists,
                "album": { "name": "Citrus Hours", "images": [{ "url": "https://i.scdn.co/image/big", "width": 640 }, { "url": "https://i.scdn.co/image/small", "width": 64 }] },
                "external_urls": { "spotify": format!("https://open.spotify.com/track/t{i}") }
            })
        })
        .collect()
}

/// A small picture, as a PNG (stored, not compressed): a lemon-yellow to green slope with a lighter disc.
pub fn demo_png(side: usize) -> Vec<u8> {
    let mut raw = Vec::with_capacity((side * 3 + 1) * side);
    for y in 0..side {
        raw.push(0);
        for x in 0..side {
            let (dx, dy) = (x as f32 - side as f32 / 2.0, y as f32 - side as f32 / 2.0);
            let disc = dx * dx + dy * dy < (side as f32 * 0.3).powi(2);
            let t = (x + y) as f32 / (2.0 * side as f32);
            let (r, g, b) = if disc { (255.0, 244.0, 150.0) } else { (240.0 - 140.0 * t, 220.0 - 40.0 * t, 40.0 + 30.0 * t) };
            raw.extend_from_slice(&[r as u8, g as u8, b as u8]);
        }
    }
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65_535).peekable();
    while let Some(chunk) = chunks.next() {
        z.push(u8::from(chunks.peek().is_none()));
        z.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(chunk.len() as u16)).to_le_bytes());
        z.extend_from_slice(chunk);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend_from_slice(&(b << 16 | a).to_be_bytes());
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut header = Vec::new();
    header.extend_from_slice(&(side as u32).to_be_bytes());
    header.extend_from_slice(&(side as u32).to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    for (kind, data) in [(b"IHDR", header.as_slice()), (b"IDAT", z.as_slice()), (b"IEND", &[][..])] {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        png.extend_from_slice(&body);
        png.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    png
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { 0xEDB8_8320 ^ (crc >> 1) } else { crc >> 1 };
        }
    }
    !crc
}
