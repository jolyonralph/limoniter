//! The mailbox API, JSON under `/limoniter/v1/`, with `Authorization: Bearer PASS` on every call:
//!
//! - `GET hello` → `{"version", "iroh_relay", "limits": {"envelope", "days"}, "quic_port", "name"}`
//! - `POST post/{team}/{member}` with `{"seq", "time", "text"}`: one envelope
//! - `PUT presence/{team}/{member}` and `PUT join/{team}/{member}`, the same body: only the latest presence is kept,
//!   and the join for as long as the team is
//! - `GET collect/{team}?after=CURSOR&wait=SECONDS` → `{"cursor", "items": [{"place", "text"}]}`, waiting up to 25
//!   seconds for something new. The cursor is a string of digits; with no `after`, everything kept is given.
//!
//! Errors are `{"error", "message"}`, the message ready to show: 401 for a pass that isn't working, 403 for posting
//! as another member, 413 for an envelope that's too large.

use crate::pass::NotYours;
use crate::serve::{BytesBody, Shared};
use crate::store::{Kind, Posted, valid_id};
use bytes::Bytes;
use http::{Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

pub(crate) const PREFIX: &str = "/limoniter/v1/";
/// The longest a collect waits for something new.
pub(crate) const MOST_WAIT: u64 = 25;
/// About how much one collect gives; the rest comes with the next.
const COLLECT_BYTES: u64 = 32 * 1024 * 1024;

pub(crate) fn json_response(status: StatusCode, value: serde_json::Value) -> Response<BytesBody> {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .header("cache-control", "no-store")
        .body(Box::new(Full::new(Bytes::from(value.to_string()))) as BytesBody)
        .unwrap_or_else(|_| Response::new(Box::new(Full::new(Bytes::new())) as BytesBody))
}

pub(crate) fn error(status: StatusCode, code: &str, message: impl Into<String>) -> Response<BytesBody> {
    json_response(status, json!({ "error": code, "message": message.into() }))
}

fn bearer(req: &Request<Incoming>) -> Option<String> {
    let value = req.headers().get(http::header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim().to_string())
}

fn query_value<'a>(req: &'a Request<Incoming>, key: &str) -> Option<&'a str> {
    req.uri().query()?.split('&').filter_map(|pair| pair.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| v)
}

/// A short form of an id for the log.
fn short(id: &str) -> &str {
    id.get(..6).unwrap_or(id)
}

fn size_text(bytes: u64) -> String {
    if bytes >= 1024 * 1024 { format!("{} MB", bytes / (1024 * 1024)) } else { format!("{} KB", bytes.div_ceil(1024)) }
}

pub(crate) async fn handle(shared: Arc<Shared>, req: Request<Incoming>) -> Response<BytesBody> {
    let Some(name) = bearer(&req).and_then(|pass| shared.gate.check(&pass)) else {
        return error(StatusCode::UNAUTHORIZED, "bad_pass", "This relay doesn't know that pass, or it has been revoked. Ask whoever runs the relay for a new one.");
    };
    let path = req.uri().path().strip_prefix(PREFIX).unwrap_or("").to_string();
    let parts: Vec<&str> = path.split('/').collect();
    match (req.method().clone(), parts.as_slice()) {
        (Method::GET, ["hello"]) => hello(&shared, &req, &name),
        (Method::POST, ["post", team, member]) => put(&shared, req, &name, Kind::Post, team, member).await,
        (Method::PUT, ["presence", team, member]) => put(&shared, req, &name, Kind::Presence, team, member).await,
        (Method::PUT, ["join", team, member]) => put(&shared, req, &name, Kind::Join, team, member).await,
        (Method::GET, ["collect", team]) => collect(&shared, &req, &name, team).await,
        (_, ["hello"] | ["post", _, _] | ["presence", _, _] | ["join", _, _] | ["collect", _]) => error(StatusCode::METHOD_NOT_ALLOWED, "wrong_method", "The relay doesn't take that kind of request there."),
        _ => error(StatusCode::NOT_FOUND, "not_found", "There's nothing at that address on this relay: Limoniter and the relay may be different versions."),
    }
}

/// The relay's own address for iroh: as the caller reached it (so it works from a local network and from outside
/// alike), or, with a domain, the domain its certificate is for.
fn relay_address(shared: &Shared, req: &Request<Incoming>) -> String {
    let settings = &shared.settings;
    if !settings.domain.is_empty() {
        return settings.domain_relay_url();
    }
    let host = req.headers().get(http::header::HOST).and_then(|h| h.to_str().ok()).filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b)));
    match host {
        Some(host) => format!("https://{host}"),
        None => crate::pass::PassLink { host: settings.address.clone(), port: settings.port, pass: String::new(), fp: None }.base_url(),
    }
}

fn hello(shared: &Shared, req: &Request<Incoming>, name: &str) -> Response<BytesBody> {
    let settings = &shared.settings;
    json_response(
        StatusCode::OK,
        json!({
            "version": crate::VERSION,
            "iroh_relay": relay_address(shared, req),
            "limits": { "envelope": settings.envelope_limit, "days": settings.days },
            "quic_port": shared.quic_port,
            "name": name,
        }),
    )
}

async fn put(shared: &Arc<Shared>, req: Request<Incoming>, name: &str, kind: Kind, team: &str, member: &str) -> Response<BytesBody> {
    if !valid_id(team) || !valid_id(member) {
        return error(StatusCode::BAD_REQUEST, "bad_id", "Team and member ids are letters, digits, - and _, up to 64 of them.");
    }
    let limit = shared.settings.envelope_limit;
    let too_large = || error(StatusCode::PAYLOAD_TOO_LARGE, "too_large", format!("That's too large for this relay: an envelope can be up to {}.", size_text(limit)));
    // Room for the JSON around the text.
    let body_limit = limit.saturating_add(64 * 1024);
    let declared = req.headers().get(http::header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > body_limit) {
        return too_large();
    }
    let body = match Limited::new(req.into_body(), body_limit as usize).collect().await {
        Ok(body) => body.to_bytes(),
        Err(e) if e.downcast_ref::<http_body_util::LengthLimitError>().is_some() => return too_large(),
        Err(_) => return error(StatusCode::BAD_REQUEST, "bad_request", "The envelope didn't arrive whole."),
    };
    let posted: Posted = match serde_json::from_slice(&body) {
        Ok(posted) => posted,
        Err(e) => return error(StatusCode::BAD_REQUEST, "bad_request", format!("The relay couldn't read that envelope: {e}")),
    };
    if posted.text.len() as u64 > limit {
        return too_large();
    }
    let newly_bound = {
        let Ok(mut bindings) = shared.bindings.lock() else { return error(StatusCode::INTERNAL_SERVER_ERROR, "broken", "The relay has a problem: see its log.") };
        match bindings.check_or_bind(team, member, name) {
            Ok(new) => {
                if new && let Err(e) = bindings.save() {
                    shared.log.warn(e);
                }
                new
            }
            Err(not_yours) => {
                shared.log.warn(format!("{name}'s pass was refused posting as member {} in team {}: it isn't theirs.", short(member), short(team)));
                let message = match not_yours {
                    NotYours::PassIsOther(_) => format!("This pass already posts as another member of this team, so it can't post as {member} too. Each person needs a pass of their own."),
                    NotYours::MemberIsOthers => format!("Another pass posts as {member} in this team, so this one can't. Each person needs a pass of their own."),
                };
                return error(StatusCode::FORBIDDEN, "not_yours", message);
            }
        }
    };
    if newly_bound {
        shared.log.info(format!("{name}'s pass is now member {} in team {}.", short(member), short(team)));
    }
    let cursor = {
        let Ok(mut store) = shared.store.lock() else { return error(StatusCode::INTERNAL_SERVER_ERROR, "broken", "The relay has a problem: see its log.") };
        match store.put(team, member, name, kind, &posted, crate::util::now()) {
            Ok(cursor) => cursor,
            Err(e) => {
                shared.log.warn(format!("An envelope couldn't be kept: {e}"));
                return error(StatusCode::INSUFFICIENT_STORAGE, "not_kept", format!("The relay couldn't keep that: {e}"));
            }
        }
    };
    shared.notify(team, cursor);
    json_response(StatusCode::OK, json!({ "cursor": cursor.to_string() }))
}

/// Counts someone as waiting for envelopes while a collect waits.
struct Waiting<'a> {
    shared: &'a Shared,
    name: String,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if let Ok(mut online) = self.shared.gate.online.lock()
            && let Some(count) = online.waiting.get_mut(&self.name)
        {
            *count = count.saturating_sub(1);
            if *count == 0 {
                online.waiting.remove(&self.name);
            }
        }
    }
}

async fn collect(shared: &Arc<Shared>, req: &Request<Incoming>, name: &str, team: &str) -> Response<BytesBody> {
    if !valid_id(team) {
        return error(StatusCode::BAD_REQUEST, "bad_id", "Team ids are letters, digits, - and _, up to 64 of them.");
    }
    let after = match query_value(req, "after").map(|v| v.trim_matches('"')).filter(|v| !v.is_empty()) {
        None => 0,
        Some(v) => match v.parse::<u64>() {
            Ok(n) => n,
            Err(_) => return error(StatusCode::BAD_REQUEST, "bad_cursor", "That cursor isn't one this relay gave."),
        },
    };
    let wait = query_value(req, "wait").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0).min(MOST_WAIT);
    let mut changes = shared.watch(team);
    let mut stop = shared.stop.clone();
    let _waiting = (wait > 0).then(|| {
        if let Ok(mut online) = shared.gate.online.lock() {
            *online.waiting.entry(name.to_string()).or_default() += 1;
        }
        Waiting { shared, name: name.to_string() }
    });
    let deadline = tokio::time::Instant::now() + Duration::from_secs(wait);
    loop {
        changes.borrow_and_update();
        let collected = match shared.store.lock() {
            Ok(store) => store.collect(team, after, COLLECT_BYTES),
            Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "broken", "The relay has a problem: see its log."),
        };
        if !collected.items.is_empty() || tokio::time::Instant::now() >= deadline || *stop.borrow() {
            let items: Vec<serde_json::Value> = collected.items.into_iter().map(|(place, text)| json!({ "place": place, "text": text })).collect();
            return json_response(StatusCode::OK, json!({ "cursor": collected.cursor.to_string(), "items": items }));
        }
        tokio::select! {
            _ = changes.changed() => {}
            _ = stop.changed() => {}
            _ = tokio::time::sleep_until(deadline) => {}
        }
    }
}
