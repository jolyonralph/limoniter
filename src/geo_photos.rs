//! Photo locations: the GPS position in a picture's EXIF (or XMP) as a point named after the file, with the time it
//! was taken and the direction it faced. The metadata is read by `image_meta::report`.

use crate::geo_formats::{Feat, G, Imported, P};
use crate::i18n::{tf, tr};
use serde_json::Value;

/// Points for the pictures that have a location. The notes say how many had none.
pub fn read(files: &[(String, Vec<u8>)]) -> Result<Imported, String> {
    let mut out = Imported::default();
    let mut without = 0;
    for (name, bytes) in files {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name).to_string();
        let report = crate::image_meta::report(&base, bytes);
        let Some((lat, lon, alt)) = report.location else {
            without += 1;
            continue;
        };
        let mut f = Feat::new(G::Point(P::xyz(lon, lat, alt))).with("name", base);
        let taken = tr("Taken");
        if let Some((_, t)) = report.summary.iter().find(|(k, _)| *k == taken) {
            f.props.insert("time".into(), Value::String(t.clone()));
        }
        let facing = tr("Image direction");
        let degrees = report.sections.iter().flat_map(|s| s.rows.iter().chain(s.tables.iter().flat_map(|_| [].iter()))).find(|(k, _)| *k == facing).and_then(|(_, v)| v.split('\u{B0}').next().and_then(|n| n.trim().parse::<f64>().ok()));
        if let Some(d) = degrees {
            f.props.insert("direction".into(), crate::geo_formats::num(d));
        }
        out.feats.push(f);
    }
    if without > 0 {
        out.notes.push(tf!("{without} pictures have no location in them and were skipped."));
    }
    if out.feats.is_empty() {
        return Err(tr("None of those pictures has a location in it.").to_string());
    }
    Ok(out)
}
