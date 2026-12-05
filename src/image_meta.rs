//! Everything a picture file says about itself, for the details under the picture preview and in File properties:
//! the format's own structure (`image_format`: sizes, colour depth, bit planes, palettes, chunks, frames, the
//! format's own fields) and every piece of recorded metadata in it (`image_tags`: EXIF, GPS, maker notes, IPTC, XMP,
//! ICC profiles, Photoshop resources, content credentials).
//!
//! The format reader finds the metadata's raw blocks (`Payloads`) wherever its format keeps them (a JPEG's APP
//! segments, a PNG's chunks, a WebP's chunks, a HEIF's items, a TIFF's own IFDs), and the tag reader reads them,
//! so each metadata standard is read once whatever file it came in.
//!
//! (0.20: this is the shared start. imageformat20 fills in `image_format` and the window; imagetags20 fills in
//! `image_tags`. Both keep these types.)

/// A picture file's details, in the order they're shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// The few facts that matter most, shown first: the format, the size, the colour depth and the like.
    pub summary: Vec<(String, String)>,
    pub sections: Vec<Section>,
    /// Where it was taken, from GPS (latitude, longitude, altitude in metres if given), for "Show on a map".
    pub location: Option<(f64, f64, Option<f64>)>,
    /// EXIF's orientation (1 to 8), so the picture can be shown the right way up.
    pub orientation: Option<u16>,
    /// Pictures carried inside it (EXIF's thumbnail, a JFXX thumbnail, a Photoshop preview, an MPF second picture), as
    /// the bytes of a picture file each with a label.
    pub embedded: Vec<(String, Vec<u8>)>,
    /// Whether its metadata says AI made it or changed it, and what says so.
    pub ai: Option<Ai>,
}

/// What the metadata says about AI, for the badge beside "Edit in Limonite Paint".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ai {
    pub kind: AiKind,
    /// Each piece of evidence in words ("C2PA: digitalSourceType trainedAlgorithmicMedia", "PNG text: parameters
    /// (Stable Diffusion)"), shown when the badge is pointed at.
    pub evidence: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiKind {
    /// Made by a generative model (shown "AI Generated", on red).
    Generated,
    /// A picture changed with AI (shown "AI Edited", on orange).
    Edited,
}

/// A titled part of the report: plain rows, then any tables.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Section {
    pub title: String,
    pub rows: Vec<(String, String)>,
    pub tables: Vec<Table>,
}

/// A table of every entry of one kind (EXIF's tags in an IFD, a PNG's chunks, XMP's properties).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// The raw metadata blocks a format reader finds, for the tag reader.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Payloads {
    /// EXIF: TIFF-structured data (from "II*\0" or "MM\0*"), without JPEG's "Exif\0\0" in front.
    pub exif: Vec<Vec<u8>>,
    /// XMP packets as text (an extended XMP's parts already joined).
    pub xmp: Vec<String>,
    /// An ICC profile (a JPEG's APP2 parts joined, a PNG's iCCP inflated).
    pub icc: Option<Vec<u8>>,
    /// Photoshop's image resource blocks ("8BIM…", a JPEG's APP13 without its "Photoshop 3.0\0").
    pub photoshop: Vec<Vec<u8>>,
    /// IPTC-IIM records found on their own (outside Photoshop's resources).
    pub iptc: Vec<Vec<u8>>,
    /// JUMBF boxes (C2PA content credentials).
    pub jumbf: Vec<Vec<u8>>,
    /// Whether the file itself is a TIFF (its EXIF is the file, and its IFD0 describes the picture).
    pub tiff_file: bool,
    /// Text a format keeps outside EXIF and XMP that can tell what made it: a PNG's tEXt/zTXt/iTXt (keyword, text),
    /// a GIF's comments, a JPEG's COM, a WebP's or HEIF's own fields, as (where, key, text).
    pub texts: Vec<(String, String, String)>,
}

/// What the tag reader makes of the payloads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tags {
    pub sections: Vec<Section>,
    pub location: Option<(f64, f64, Option<f64>)>,
    pub orientation: Option<u16>,
    pub embedded: Vec<(String, Vec<u8>)>,
    /// A few facts for the summary (camera, lens, taken, exposure).
    pub summary: Vec<(String, String)>,
    /// What the metadata says about AI (generated wins over edited when both are found).
    pub ai: Option<Ai>,
}

/// Everything about a picture file. `name` is its file name (the ending helps tell formats apart).
pub fn report(name: &str, bytes: &[u8]) -> Report {
    let (mut summary, mut sections, payloads, mut embedded) = crate::image_format::structure(name, bytes);
    let tags = crate::image_tags::read(&payloads);
    summary.extend(tags.summary);
    sections.extend(tags.sections);
    embedded.extend(tags.embedded);
    Report { summary, sections, location: tags.location, orientation: tags.orientation, embedded, ai: tags.ai }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(chunks: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1A\n".to_vec();
        let all = [("IHDR", &[0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0, 0, 0][..])].into_iter().chain(chunks.iter().copied()).chain([("IEND", &[][..])]);
        for (kind, data) in all {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut body = kind.as_bytes().to_vec();
            body.extend_from_slice(data);
            out.extend_from_slice(&body);
            out.extend_from_slice(&crate::binary_tools::crc32(&body).to_be_bytes());
        }
        out
    }

    fn jpeg_with_xmp(packet: &str) -> Vec<u8> {
        let mut payload = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
        payload.extend_from_slice(packet.as_bytes());
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
        out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&payload);
        out.extend_from_slice(&[0xFF, 0xD9]);
        out
    }

    // The format reader's blocks reach the tag reader, and its verdict reaches the badge.
    #[test]
    fn a_files_own_bytes_give_the_ai_verdict() {
        let sd = png(&[("tEXt", b"parameters\0a cat\nSteps: 20, Sampler: Euler, CFG scale: 7, Seed: 1")]);
        let r = report("cat.png", &sd);
        assert_eq!(r.ai.as_ref().map(|a| a.kind), Some(AiKind::Generated), "{:?}", r.ai);
        assert!(r.summary.iter().any(|(k, _)| k == "Size"));

        let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:Iptc4xmpExt="http://iptc.org/std/Iptc4xmpExt/2008-02-29/" Iptc4xmpExt:DigitalSourceType="http://cv.iptc.org/newscodes/digitalsourcetype/compositeWithTrainedAlgorithmicMedia"/></rdf:RDF></x:xmpmeta>"#;
        let r = report("photo.jpg", &jpeg_with_xmp(xmp));
        let ai = r.ai.expect("the XMP says AI edited it");
        assert_eq!(ai.kind, AiKind::Edited);
        assert!(ai.evidence.iter().any(|e| e.contains("compositeWithTrainedAlgorithmicMedia")), "{:?}", ai.evidence);

        assert_eq!(report("plain.png", &png(&[])).ai, None);
    }
}
