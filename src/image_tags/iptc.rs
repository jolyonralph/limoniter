//! IPTC-IIM: every record and dataset named, repeated ones kept, the character set (1:90) honoured.

use super::{Out, clip, hex, latin1, table};
use crate::i18n::{tf, tr};
use crate::image_meta::{AiKind, Section};

const NAMES: &[(u8, u8, &str)] = &[
    (1, 0, "ModelVersion"), (1, 5, "Destination"), (1, 20, "FileFormat"), (1, 22, "FileFormatVersion"),
    (1, 30, "ServiceIdentifier"), (1, 40, "EnvelopeNumber"), (1, 50, "ProductID"), (1, 60, "EnvelopePriority"),
    (1, 70, "DateSent"), (1, 80, "TimeSent"), (1, 90, "CodedCharacterSet"), (1, 100, "UniqueObjectName"),
    (1, 120, "ARMIdentifier"), (1, 122, "ARMVersion"),
    (2, 0, "RecordVersion"), (2, 3, "ObjectTypeReference"), (2, 4, "ObjectAttributeReference"), (2, 5, "ObjectName"),
    (2, 7, "EditStatus"), (2, 8, "EditorialUpdate"), (2, 10, "Urgency"), (2, 12, "SubjectReference"), (2, 15, "Category"),
    (2, 20, "SupplementalCategory"), (2, 22, "FixtureIdentifier"), (2, 25, "Keywords"), (2, 26, "ContentLocationCode"),
    (2, 27, "ContentLocationName"), (2, 30, "ReleaseDate"), (2, 35, "ReleaseTime"), (2, 37, "ExpirationDate"),
    (2, 38, "ExpirationTime"), (2, 40, "SpecialInstructions"), (2, 42, "ActionAdvised"), (2, 45, "ReferenceService"),
    (2, 47, "ReferenceDate"), (2, 50, "ReferenceNumber"), (2, 55, "DateCreated"), (2, 60, "TimeCreated"),
    (2, 62, "DigitalCreationDate"), (2, 63, "DigitalCreationTime"), (2, 65, "OriginatingProgram"),
    (2, 70, "ProgramVersion"), (2, 75, "ObjectCycle"), (2, 80, "By-line"), (2, 85, "By-lineTitle"), (2, 90, "City"),
    (2, 92, "Sub-location"), (2, 95, "Province-State"), (2, 100, "Country-PrimaryLocationCode"),
    (2, 101, "Country-PrimaryLocationName"), (2, 103, "OriginalTransmissionReference"), (2, 105, "Headline"),
    (2, 110, "Credit"), (2, 115, "Source"), (2, 116, "CopyrightNotice"), (2, 118, "Contact"), (2, 120, "Caption-Abstract"),
    (2, 122, "Writer-Editor"), (2, 125, "RasterizedCaption"), (2, 130, "ImageType"), (2, 131, "ImageOrientation"),
    (2, 135, "LanguageIdentifier"), (2, 150, "AudioType"), (2, 151, "AudioSamplingRate"), (2, 152, "AudioSamplingResolution"),
    (2, 153, "AudioDuration"), (2, 154, "AudioOutcue"), (2, 184, "JobID"), (2, 185, "MasterDocumentID"),
    (2, 186, "ShortDocumentID"), (2, 187, "UniqueDocumentID"), (2, 188, "OwnerID"), (2, 200, "ObjectPreviewFileFormat"),
    (2, 201, "ObjectPreviewFileVersion"), (2, 202, "ObjectPreviewData"),
    (3, 0, "RecordVersion"), (3, 10, "PictureNumber"), (3, 20, "PixelsPerLine"), (3, 30, "NumberOfLines"),
    (3, 40, "PixelSizeInScanningDirection"), (3, 50, "PixelSizePerpendicular"), (3, 55, "SupplementalType"),
    (3, 60, "ColourRepresentation"), (3, 64, "InterchangeColourSpace"), (3, 65, "ColourSequence"),
    (3, 66, "ICC_Profile"), (3, 70, "ColourCalibrationMatrixTable"), (3, 80, "LookupTable"),
    (3, 84, "NumberOfIndexEntries"), (3, 85, "ColourPalette"), (3, 86, "NumberOfBitsPerSample"),
    (3, 90, "SamplingStructure"), (3, 100, "ScanningDirection"), (3, 102, "ImageRotation"), (3, 110, "DataCompressionMethod"),
    (3, 120, "QuantisationMethod"), (3, 125, "EndPoints"), (3, 130, "ExcursionTolerance"), (3, 135, "BitsPerComponent"),
    (3, 140, "MaximumDensityRange"), (3, 145, "GammaCompensatedValue"),
    (7, 10, "SizeMode"), (7, 20, "MaxSubfileSize"), (7, 90, "ObjectSizeAnnounced"), (7, 95, "MaximumObjectSize"),
    (8, 10, "SubFile"), (9, 10, "ConfirmedObjectSize"),
];

fn record_name(r: u8) -> &'static str {
    match r {
        1 => "Envelope",
        2 => "Application",
        3 => "News photo",
        7 => "Pre-object data",
        8 => "Object data",
        9 => "Post-object data",
        _ => "Other",
    }
}

fn date(s: &str) -> String {
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) { format!("{}-{}-{}", &s[0..4], &s[4..6], &s[6..8]) } else { s.to_string() }
}

fn time(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 6 && t.bytes().take(6).all(|b| b.is_ascii_digit()) {
        let rest = &t[6..];
        format!("{}:{}:{}{}{}", &t[0..2], &t[2..4], &t[4..6], if rest.is_empty() { "" } else { " " }, rest)
    } else {
        t.to_string()
    }
}

pub fn read(data: &[u8], label: &str, out: &mut Out) {
    // Datasets: 0x1C, record, dataset, length (2 bytes; top bit set: that many length bytes follow).
    let mut sets: Vec<(u8, u8, &[u8])> = Vec::new();
    let mut i = 0;
    let mut notes = Vec::new();
    while i + 5 <= data.len() {
        if data[i] != 0x1C {
            // Photoshop pads; skip stray bytes until the next marker.
            i += 1;
            continue;
        }
        let (rec, ds) = (data[i + 1], data[i + 2]);
        let mut len = u16::from_be_bytes([data[i + 3], data[i + 4]]) as usize;
        let mut p = i + 5;
        if len & 0x8000 != 0 {
            let n = len & 0x7FFF;
            if n > 4 || p + n > data.len() {
                notes.push(tf!("Dataset {rec}:{ds} has a damaged length; the rest isn't read"));
                break;
            }
            len = data[p..p + n].iter().fold(0usize, |a, &b| (a << 8) | b as usize);
            p += n;
        }
        if p + len > data.len() {
            notes.push(tf!("Dataset {rec}:{ds} runs past the end ({len} bytes wanted, {n} left); the rest isn't read", n = data.len() - p));
            break;
        }
        sets.push((rec, ds, &data[p..p + len]));
        i = p + len;
    }
    // Character set: ESC % G is UTF-8.
    let utf8 = sets.iter().any(|(r, d, v)| *r == 1 && *d == 90 && v.starts_with(&[0x1B, 0x25, 0x47]));
    let decode = |b: &[u8]| -> String {
        if utf8 {
            String::from_utf8_lossy(b).to_string()
        } else if let Ok(s) = std::str::from_utf8(b) {
            // Plenty of writers use UTF-8 without saying so.
            s.to_string()
        } else {
            latin1(b)
        }
    };
    let title = if label.is_empty() { tr("IPTC-IIM").to_string() } else { format!("{} ({label})", tr("IPTC-IIM")) };
    let mut t = table("IPTC-IIM datasets", &["Dataset", "Name", "Length", "Value"]);
    let mut facts = (None::<String>, None::<String>, None::<String>);
    for (rec, ds, v) in &sets {
        let name = NAMES.iter().find(|(r, d, _)| r == rec && d == ds).map(|n| n.2.to_string()).unwrap_or_else(|| tr("Unknown").to_string());
        let value = match (*rec, *ds) {
            (1, 90) => {
                if v.starts_with(&[0x1B, 0x25, 0x47]) { "UTF-8 (ESC % G)".to_string() } else { hex(v, 8) }
            }
            (2, 202) | (2, 125) | (3, 66) | (3, 70) | (3, 80) | (3, 85) => tf!("{n} bytes of binary data", n = v.len()),
            (1, 0) | (2, 0) | (3, 0) | (1, 22) | (2, 7) | (2, 10) | (2, 75) | (1, 20) | (2, 200) | (2, 201) | (1, 60) | (1, 122) | (2, 8) if v.len() == 2 => {
                u16::from_be_bytes([v[0], v[1]]).to_string()
            }
            (1, 70) | (2, 30) | (2, 37) | (2, 47) | (2, 55) | (2, 62) => date(&decode(v)),
            (1, 80) | (2, 35) | (2, 38) | (2, 60) | (2, 63) => time(&decode(v)),
            _ => {
                let s = decode(v);
                if s.chars().any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t') { hex(v, 32) } else { s }
            }
        };
        let _ = record_name(*rec);
        match (*rec, *ds) {
            (2, 80) => super::Facts::fill(&mut facts.0, value.clone()),
            (2, 116) => super::Facts::fill(&mut facts.1, value.clone()),
            (2, 65) => super::Facts::fill(&mut facts.2, value.clone()),
            _ => {}
        }
        // Evidence for AI: a digital source type, a generator, a Midjourney description.
        if matches!((*rec, *ds), (2, 120) | (2, 105) | (2, 65) | (2, 110) | (2, 115) | (2, 40) | (2, 5)) || value.contains("digitalsourcetype") {
            iptc_evidence(&name, &value, &mut out.evidence);
        }
        t.rows.push(vec![format!("{rec}:{ds}"), name, v.len().to_string(), clip(&value, 1500)]);
    }
    super::Facts::fill(&mut out.facts.author, facts.0.unwrap_or_default());
    super::Facts::fill(&mut out.facts.copyright, facts.1.unwrap_or_default());
    super::Facts::fill(&mut out.facts.software, facts.2.unwrap_or_default());
    let mut rows = vec![
        (tr("Datasets").to_string(), sets.len().to_string()),
        (tr("Character set").to_string(), if utf8 { "UTF-8".to_string() } else { tr("not declared (read as UTF-8 if it is, else Latin-1)").to_string() }),
    ];
    for n in notes {
        rows.push((tr("Problem").to_string(), n));
    }
    if sets.is_empty() {
        rows.push((tr("Problem").to_string(), tr("No IPTC datasets found in the block").to_string()));
    }
    out.section(Section { title, rows, tables: if sets.is_empty() { Vec::new() } else { vec![t] } });
}

fn iptc_evidence(name: &str, value: &str, ev: &mut super::ai::Evidence) {
    let place = "IPTC";
    if let Some((kind, word)) = super::ai::source_type(value.rsplit(['/', ' ']).next().unwrap_or(value)) {
        ev.add(kind, tf!("{place}: {name} says digitalSourceType {word}"));
    } else if let Some(i) = value.to_lowercase().find("digitalsourcetype/") {
        let tail = &value[i + "digitalsourcetype/".len()..];
        let word: String = tail.chars().take_while(|c| c.is_alphanumeric()).collect();
        if let Some((kind, w)) = super::ai::source_type(&word) {
            ev.add(kind, tf!("{place}: {name} says digitalSourceType {w}"));
        }
    }
    if name == "Caption-Abstract" && super::ai::midjourney_job(value) {
        ev.add(AiKind::Generated, tf!("{place}: {name} has a Midjourney Job ID"));
    } else if matches!(name, "OriginatingProgram" | "Credit" | "Source")
        && let Some(g) = super::ai::generator_name(value)
    {
        ev.add(AiKind::Generated, tf!("{place}: {name} names {g}"));
    }
}
