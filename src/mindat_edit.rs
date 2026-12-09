//! "Edit with Limoniter" for mindat.org locality boundaries, as agreed with the mindat.org session: a member editing
//! a locality on mindat clicks the button, the browser hands Limoniter a `limoniter://mindat-edit?host=…&token=…`
//! link, Limoniter fetches the boundary with the token, the member draws, and Send to mindat posts the boundary back
//! into mindat's open form (mindat's own Save writes the locality; Limoniter never does).
//!
//! The token is the only thing that lets Limoniter in; it lasts two hours and each send replaces the last. Only the
//! servers `mindat_web::allowed` names are asked, and only after the person has said yes. No window here.

use crate::geo_formats::Feat;
use crate::geo_ops::Geom;
use crate::geojson::{Geo, Shape};
use crate::mindat_web::{decode, Answer, Server};
use serde_json::Value;

/// How links to Limoniter begin.
pub const SCHEME: &str = "limoniter";
/// The most a boundary sent may be, as mindat takes.
pub const MOST_SENT: usize = 10 << 20;
/// Decimal places sent, which is what mindat keeps.
pub const PLACES: usize = 6;

/// Whether some text is a link to Limoniter (`limoniter:` at its start, in any case).
pub fn is_link(text: &str) -> bool {
    let text = text.trim();
    text.len() > SCHEME.len() && text.is_char_boundary(SCHEME.len() + 1) && text[..=SCHEME.len()].eq_ignore_ascii_case("limoniter:")
}

/// What an Edit with Limoniter link asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The server, as the link names it (not yet checked).
    pub host: String,
    pub token: String,
}

/// Whether a token is one mindat makes: 48 hex digits, in small letters.
pub fn good_token(token: &str) -> bool {
    token.len() == 48 && token.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Reads a link as the browser hands it over, or as pasted (spaces, quotes or angle brackets round it are fine).
pub fn parse_link(text: &str) -> Result<Link, String> {
    let text = text.trim().trim_matches(|c: char| c == '<' || c == '>' || c == '"' || c == '\'' || c.is_whitespace());
    if !is_link(text) {
        return Err(crate::i18n::tr("That isn't a link for Limoniter. It should start limoniter://mindat-edit?").to_string());
    }
    let rest = &text[SCHEME.len() + 1..];
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let (what, query) = rest.split_once('?').unwrap_or((rest, ""));
    let what = what.trim_end_matches('/');
    if !what.eq_ignore_ascii_case("mindat-edit") {
        let shown: String = what.chars().filter(|c| !c.is_control()).take(40).collect();
        return Err(crate::i18n::tf!("Limoniter doesn't know what to do with a \"{shown}\" link."));
    }
    let query = query.split('#').next().unwrap_or_default();
    let (mut host, mut token) = (None, None);
    for part in query.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        let slot = match decode(key).as_str() {
            "host" => &mut host,
            "token" => &mut token,
            _ => continue,
        };
        // A link that says two things can't be trusted to mean either.
        if slot.replace(decode(value)).is_some() {
            return Err(crate::i18n::tr("The link names its server or token twice, so it was refused.").to_string());
        }
    }
    let host = host.filter(|h| !h.trim().is_empty()).ok_or_else(|| crate::i18n::tr("The link doesn't say which server it's from.").to_string())?;
    let token = token.unwrap_or_default();
    if !good_token(&token) {
        return Err(crate::i18n::tr("The link's token isn't one mindat.org makes, so it was refused. Copy the whole link from the mindat page again.").to_string());
    }
    Ok(Link { host, token })
}

pub fn get_url(server: &Server, token: &str) -> String {
    server.url(&format!("/limoniter_handoff.php?action=get&token={token}"))
}

pub fn put_url(server: &Server, token: &str) -> String {
    server.url(&format!("/limoniter_handoff.php?action=put&token={token}"))
}

/// A locality's boundary handed over for editing.
#[derive(Clone, Debug, PartialEq)]
pub struct Handoff {
    pub locality_id: Option<u64>,
    pub name: String,
    pub path: String,
    pub url: Option<String>,
    pub parent_id: Option<u64>,
    /// How many times it has been sent back already.
    pub version: u64,
    /// When the token stops working (ISO 8601, as mindat gives it).
    pub expires: String,
    /// The boundary there is so far, if any (none means the member draws one from scratch).
    pub has_boundary: bool,
    /// The map to open: a FeatureCollection holding the one Feature.
    pub text: String,
}

fn id(v: Option<&Value>) -> Option<u64> {
    v.and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))).filter(|n| *n > 0)
}

/// What mindat answered to fetching the boundary.
pub fn parse_get(answer: &Answer) -> Result<Handoff, String> {
    if answer.status != 200 {
        return Err(answer.problem());
    }
    let unreadable = || crate::i18n::tr("mindat.org's answer wasn't a locality to edit.").to_string();
    let value: Value = serde_json::from_slice(&answer.body).map_err(|_| unreadable())?;
    let feature = match value.get("type").and_then(Value::as_str) {
        Some("FeatureCollection") => value.get("features").and_then(Value::as_array).and_then(|f| f.first()).cloned().ok_or_else(unreadable)?,
        Some("Feature") => value.clone(),
        _ => return Err(unreadable()),
    };
    let props = feature.get("properties").cloned().unwrap_or(Value::Null);
    if props.get("handoff").and_then(Value::as_bool) != Some(true) {
        return Err(unreadable());
    }
    let text = |key: &str| props.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let locality_id = id(props.get("locality_id"));
    let path = text("path");
    let name = [text("name"), path.split(',').next().unwrap_or_default().trim().to_string()].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| match locality_id {
        Some(n) => crate::i18n::tf!("Locality {n}"),
        None => crate::i18n::tr("New locality").to_string(),
    });
    let feat = crate::geo_formats::feat_from_value(&feature).ok_or_else(unreadable)?;
    let has_boundary = feat.geom.is_some();
    Ok(Handoff {
        locality_id,
        name,
        path,
        url: Some(text("url")).filter(|u| u.starts_with("https://www.mindat.org/")),
        parent_id: id(props.get("parent_id")),
        version: props.get("version").and_then(Value::as_u64).unwrap_or(0),
        expires: text("expires"),
        has_boundary,
        text: crate::geo_formats::collection_text(&[feat]),
    })
}

/// Where the parent's outline is.
pub fn parent_url(server: &Server, parent_id: u64) -> String {
    crate::mindat::outline_url(server, parent_id)
}

/// The parent's outline, for reference: None if mindat has none (404).
pub fn parse_parent(answer: &Answer, parent_id: u64) -> Result<Option<Vec<Feat>>, String> {
    match crate::mindat::parse_outline(answer, &crate::mindat::Locality::numbered(parent_id))? {
        crate::mindat::Fetched::Outline(outline) => Ok(Some(outline.feats)),
        crate::mindat::Fetched::NoOutline(_) => Ok(None),
    }
}

/// When a time mindat gives (ISO 8601) is, in seconds since 1970.
pub fn seconds_of(when: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(when.trim()).ok().map(|t| t.timestamp())
}

/// A time mindat gives, as this computer's clock shows it: "14:32".
pub fn local_time(when: &str) -> Option<String> {
    chrono::DateTime::parse_from_rfc3339(when.trim()).ok().map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
}

/// How long is left before `expires`, in words; None once it has gone.
pub fn time_left(expires: i64, now: i64) -> Option<String> {
    let left = expires - now;
    if left <= 0 {
        return None;
    }
    let minutes = (left + 59) / 60;
    Some(if minutes >= 60 {
        let (hours, minutes) = (minutes / 60, minutes % 60);
        crate::i18n::tf!("{hours} h {minutes} min")
    } else {
        crate::i18n::tf!("{minutes} min")
    })
}

/// The boundary a map makes: every polygon in it as one Polygon or MultiPolygon, those that overlap unioned into
/// one. Lines and points can't be part of a boundary, so a map with any is refused, in words.
pub fn boundary(geo: &Geo) -> Result<Geom, String> {
    let (mut lines, mut points) = (0, 0);
    let mut polygons: Vec<Vec<Vec<[f64; 2]>>> = Vec::new();
    for feature in &geo.features {
        for shape in &feature.shapes {
            match shape {
                Shape::Polygon(rings) => polygons.push(rings.clone()),
                Shape::Line(_) => lines += 1,
                Shape::Point(_) => points += 1,
            }
        }
    }
    if lines + points > 0 {
        let what = match (lines, points) {
            (0, 1) => crate::i18n::tr("a point").to_string(),
            (0, p) => crate::i18n::tf!("{p} points"),
            (1, 0) => crate::i18n::tr("a line").to_string(),
            (l, 0) => crate::i18n::tf!("{l} lines"),
            (l, p) => crate::i18n::tf!("{l} lines and {p} points"),
        };
        return Err(crate::i18n::tf!("A boundary can only be made of polygons, and this map also has {what}. Delete them (Save as keeps a copy with them first) and send again."));
    }
    if polygons.is_empty() {
        return Err(crate::i18n::tr("There's no boundary to send yet: draw a polygon first.").to_string());
    }
    // Polygons whose boxes don't touch can't overlap, so only groups that might are unioned. A county of islands
    // goes as it is, without the work of a union.
    let boxes: Vec<[f64; 4]> = polygons.iter().map(|rings| Geom::Polygon(rings.clone()).bbox().unwrap_or([0.0; 4])).collect();
    let mut group: Vec<usize> = (0..polygons.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for a in 0..boxes.len() {
        for b in a + 1..boxes.len() {
            let (p, q) = (boxes[a], boxes[b]);
            if p[0] <= q[2] && q[0] <= p[2] && p[1] <= q[3] && q[1] <= p[3] {
                let (ra, rb) = (root(&mut group, a), root(&mut group, b));
                group[ra.max(rb)] = ra.min(rb);
            }
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut seen: Vec<Option<usize>> = vec![None; polygons.len()];
    for i in 0..polygons.len() {
        let r = root(&mut group, i);
        match seen[r] {
            Some(g) => groups[g].push(i),
            None => {
                seen[r] = Some(groups.len());
                groups.push(vec![i]);
            }
        }
    }
    let mut out: Vec<Vec<Vec<[f64; 2]>>> = Vec::new();
    for members in groups {
        if members.len() == 1 {
            out.push(polygons[members[0]].clone());
            continue;
        }
        let parts: Vec<Geom> = members.iter().map(|i| Geom::Polygon(polygons[*i].clone())).collect();
        if let Some(joined) = crate::geo_ops::boolean(crate::geo_ops::Boolean::Union, &parts)? {
            out.extend(joined.parts().into_iter().filter_map(|g| if let Geom::Polygon(r) = g { Some(r) } else { None }));
        }
    }
    match out.len() {
        0 => Err(crate::i18n::tr("The polygons came to nothing when joined together, so there's no boundary to send.").to_string()),
        1 => Ok(Geom::Polygon(out.remove(0))),
        _ => Ok(Geom::MultiPolygon(out)),
    }
}

/// What's sent back: a FeatureCollection with the one Feature, as mindat asks.
pub fn put_body(boundary: &Geom, handoff: &Handoff) -> String {
    let mut props = serde_json::Map::new();
    if let Some(id) = handoff.locality_id {
        props.insert("locality_id".into(), Value::from(id));
    }
    props.insert("name".into(), Value::from(handoff.name.clone()));
    format!("{{\"type\": \"FeatureCollection\", \"features\": [{{\"type\": \"Feature\", \"properties\": {}, \"geometry\": {}}}]}}", Value::Object(props), boundary.to_json(PLACES))
}

/// What mindat said to a boundary sent back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    /// Taken into the form: the version it now is, and anything mindat noticed about it.
    Taken { version: u64, warnings: Vec<String> },
    /// Not taken: mindat's message, and whether it's because the link has run out.
    Refused { message: String, expired: bool },
}

pub fn parse_put(answer: &Answer) -> Sent {
    let value: Option<Value> = serde_json::from_slice(&answer.body).ok();
    if answer.status == 200
        && let Some(v) = &value
        && v.get("ok").and_then(Value::as_bool) == Some(true)
    {
        let warnings = v.get("warnings").and_then(Value::as_array).map(|w| w.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        return Sent::Taken { version: v.get("version").and_then(Value::as_u64).unwrap_or(0), warnings };
    }
    let expired = answer.status == 410 || answer.error().is_some_and(|(code, _)| code == "expired");
    let message = match answer.status {
        410 if answer.error().is_none_or(|(_, m)| m.is_empty()) => crate::i18n::tr("This link has expired. Start again from the mindat edit page.").to_string(),
        413 if answer.error().is_none_or(|(_, m)| m.is_empty()) => crate::i18n::tr("The boundary is larger than mindat.org takes (10 MB).").to_string(),
        200 => crate::i18n::tr("mindat.org didn't say the boundary was taken.").to_string(),
        _ => answer.problem(),
    };
    Sent::Refused { message, expired }
}

/// Makes the boundary from a map's text and sends it; what mindat said, or why it wasn't sent.
pub fn send(web: &dyn crate::mindat_web::Web, server: &Server, token: &str, handoff: &Handoff, text: &str) -> Result<Sent, String> {
    let geo = crate::geojson::parse(text);
    let shape = boundary(&geo)?;
    let body = put_body(&shape, handoff);
    if body.len() > MOST_SENT {
        return Err(crate::i18n::tf!("The boundary is {} MB, more than the 10 MB mindat.org takes. Simplify it (Operations, Simplify) and send again.", body.len() >> 20));
    }
    let answer = web.post(&put_url(server, token), "application/geo+json", body.as_bytes())?;
    Ok(parse_put(&answer))
}

#[cfg(test)]
#[path = "mindat_edit_tests.rs"]
mod tests;
