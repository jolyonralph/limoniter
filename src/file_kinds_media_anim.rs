//! File properties for animation files that aren't pictures in the picture viewer's sense (`file_kinds_media`):
//! Autodesk Animator's FLI and FLC (frames, speed, size, total time, the chunks of each frame) and the Amiga's
//! IFF ANIM (frames, each frame's delta method and time, the total). GIF, APNG and WebP are read by `image_format`.

use crate::image_format::{be16, be32, le16, le32, row, section, t, table};
use crate::image_meta::{Report, Section};
use std::io::{Read, Seek, SeekFrom};

const MOST_ROWS: usize = 3000;

fn read_at<R: Read + Seek + ?Sized>(r: &mut R, at: u64, n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    if r.seek(SeekFrom::Start(at)).is_ok() {
        let _ = r.take(n as u64).read_to_end(&mut out);
    }
    out
}

pub fn looks_like_fli(head: &[u8]) -> bool {
    head.len() >= 16 && matches!(le16(head, 4), 0xAF11 | 0xAF12) && le32(head, 0) >= 128
}

pub fn looks_like_anim(head: &[u8]) -> bool {
    head.starts_with(b"FORM") && head.get(8..12) == Some(b"ANIM")
}

fn seconds_text(ms: f64) -> String {
    format!("{:.2} s", ms / 1000.0)
}

fn chunk_name(kind: u32) -> String {
    let n = match kind {
        4 => "COLOR_256",
        7 => "DELTA_FLC (word-oriented line compression)",
        11 => "COLOR_64",
        12 => "DELTA_FLI (byte-oriented line compression)",
        13 => "BLACK (clear to colour 0)",
        15 => "BYTE_RUN (the first frame)",
        16 => "COPY (uncompressed)",
        18 => "PSTAMP (postage stamp)",
        25 => "DTA_BRUN",
        26 => "DTA_COPY",
        27 => "DTA_LC",
        31 => "LABEL",
        32 => "BMP_MASK",
        33 => "MLEV_MASK",
        34 => "SEGMENT",
        35 => "KEY_IMAGE",
        36 => "KEY_PAL",
        37 => "REGION",
        38 => "WAVE",
        39 => "USERSTRING",
        40 => "RGN_MASK",
        _ => return format!("{kind}"),
    };
    n.to_string()
}

/// A FLI or FLC file's report.
pub fn fli_report<R: Read + Seek + ?Sized>(r: &mut R, size: u64) -> Report {
    let h = read_at(r, 0, 128);
    let flc = le16(&h, 4) == 0xAF12;
    let frames = le32(&h, 6) & 0xFFFF;
    let (w, ht, depth) = (le16(&h, 8), le16(&h, 10), le16(&h, 12));
    let speed = if flc { le32(&h, 16) } else { le16(&h, 16) };
    // FLI counts the speed in 1/70 s; FLC in milliseconds.
    let delay_ms = if flc { f64::from(speed) } else { f64::from(speed) * 1000.0 / 70.0 };
    let mut details = section("Animation header");
    row(&mut details, "Format", t(if flc { "FLC (Autodesk Animator Pro)" } else { "FLI (Autodesk Animator)" }));
    row(&mut details, "Size in header", crate::i18n::tf!("{} bytes", le32(&h, 0)));
    row(&mut details, "Frames", frames.to_string());
    row(&mut details, "Picture size", format!("{w} x {ht}"));
    row(&mut details, "Colour depth", crate::i18n::tf!("{} bits", depth));
    row(&mut details, "Flags", format!("0x{:04X}", le16(&h, 14)));
    row(&mut details, "Speed", if flc { crate::i18n::tf!("{} ms a frame", speed) } else { crate::i18n::tf!("{} jiffies (1/70 s) a frame, {:.1} ms", speed, delay_ms) });
    if flc {
        row(&mut details, "Created", format!("0x{:08X} ({})", le32(&h, 22), String::from_utf8_lossy(h.get(26..30).unwrap_or(&[])).trim_matches('\0')));
        row(&mut details, "Updated", format!("0x{:08X} ({})", le32(&h, 30), String::from_utf8_lossy(h.get(34..38).unwrap_or(&[])).trim_matches('\0')));
        row(&mut details, "Aspect ratio", format!("{}:{}", le16(&h, 38), le16(&h, 40)));
        row(&mut details, "First frame at", le32(&h, 80).to_string());
        row(&mut details, "Second frame at", le32(&h, 84).to_string());
    }

    let mut tb = table("Frames", &["Frame", "Offset", "Size", "Chunks", "Time (ms)"]);
    let mut pos = 128u64;
    let mut total_ms = 0.0;
    let mut seen = 0u32;
    let mut stopped = String::new();
    let want = frames + 1; // the last is the ring frame, which leads back to the first
    while seen < want {
        let fh = read_at(r, pos, 16);
        if fh.len() < 16 {
            stopped = crate::i18n::tf!("The file ends at byte {} before frame {} of {}.", pos, seen + 1, frames);
            break;
        }
        let (len, kind, count, delay) = (u64::from(le32(&fh, 0)), le16(&fh, 4), le16(&fh, 6) as usize, le16(&fh, 8));
        if kind == 0xF100 {
            // A prefix chunk (settings, a cel's position); not a frame.
            pos += len.max(16);
            continue;
        }
        if kind != 0xF1FA || len < 16 {
            stopped = crate::i18n::tf!("Byte {} should start a frame (0xF1FA) but holds 0x{:04X}.", pos, kind);
            break;
        }
        let ring = seen == frames;
        let mut names = Vec::new();
        let mut at = pos + 16;
        for _ in 0..count.min(64) {
            let ch = read_at(r, at, 6);
            if ch.len() < 6 {
                break;
            }
            names.push(chunk_name(le16(&ch, 4)));
            let l = u64::from(le32(&ch, 0));
            if l < 6 {
                break;
            }
            at += l + (l & 1);
        }
        let this = if flc && delay > 0 { f64::from(delay) } else { delay_ms };
        if !ring {
            total_ms += this;
        }
        if tb.rows.len() < MOST_ROWS {
            let label = if ring { format!("{} ({})", seen + 1, t("ring frame")) } else { (seen + 1).to_string() };
            tb.rows.push(vec![label, pos.to_string(), len.to_string(), names.join(", "), if ring { "-".into() } else { format!("{this:.1}") }]);
        }
        seen += 1;
        pos += len;
        if pos >= size {
            if seen < want {
                stopped = crate::i18n::tf!("The file ends after {} frames; the header says {} (and a ring frame).", seen, frames);
            }
            break;
        }
    }
    let mut summary = vec![(t("Format"), t(if flc { "FLC animation" } else { "FLI animation" })), (t("Frames"), frames.to_string()), (t("Picture size"), format!("{w} x {ht}")), (t("Total time"), seconds_text(total_ms)), (t("Loops"), t("Yes: its ring frame leads back to the first frame"))];
    if total_ms > 0.0 {
        summary.push((t("Frames a second"), format!("{:.1}", f64::from(frames) * 1000.0 / total_ms)));
    }
    if !stopped.is_empty() {
        row(&mut details, "Stopped reading", stopped.clone());
        summary.push((t("Stopped reading"), stopped));
    }
    let mut sections = vec![details];
    if !tb.rows.is_empty() {
        sections.push(Section { title: t("Frames"), rows: Vec::new(), tables: vec![tb] });
    }
    Report { summary, sections, ..Report::default() }
}

fn operation(op: u32) -> String {
    match op {
        0 => t("Direct (whole picture)"),
        1 => t("XOR"),
        2 => t("Long delta"),
        3 => t("Short delta"),
        4 => t("Short or long delta, runs"),
        5 => t("Byte vertical runs (Eric Graham)"),
        7 => t("Short or long vertical delta"),
        8 => t("Short or long vertical delta, lists"),
        74 => t("Jim Kent's"),
        n => n.to_string(),
    }
}

/// An IFF ANIM file's report.
pub fn anim_report<R: Read + Seek + ?Sized>(r: &mut R, size: u64) -> Report {
    let mut tb = table("Frames", &["Frame", "Offset", "Method", "Interleave", "Time (jiffies)", "Area", "Delta bytes", "Flags"]);
    let (mut frames, mut jiffies, mut stopped) = (0usize, 0u64, String::new());
    let (mut dims, mut planes, mut camg, mut palette, mut first_ops) = ((0u32, 0u32), 0u32, None, 0u32, Vec::<String>::new());
    let mut pos = 12u64;
    while pos + 12 <= size {
        let h = read_at(r, pos, 12);
        if h.len() < 12 {
            stopped = crate::i18n::tf!("The file ends inside a chunk header at byte {}.", pos);
            break;
        }
        let len = u64::from(be32(&h, 4));
        let id = &h[..4];
        if id == b"FORM" && &h[8..12] == b"ILBM" {
            frames += 1;
            let (mut anhd, mut dlta) = (None, 0u64);
            let mut at = pos + 12;
            let end = (pos + 8 + len).min(size);
            while at + 8 <= end {
                let ch = read_at(r, at, 8);
                if ch.len() < 8 {
                    break;
                }
                let cl = u64::from(be32(&ch, 4));
                match &ch[..4] {
                    b"BMHD" if frames == 1 => {
                        let b = read_at(r, at + 8, 20);
                        dims = (be16(&b, 0), be16(&b, 2));
                        planes = u32::from(b.get(8).copied().unwrap_or(0));
                    }
                    b"CMAP" if frames == 1 => palette = (cl / 3) as u32,
                    b"CAMG" if frames == 1 => camg = Some(be32(&read_at(r, at + 8, 4), 0)),
                    b"ANHD" => anhd = Some(read_at(r, at + 8, 24)),
                    b"DLTA" => dlta = cl,
                    _ => {}
                }
                at += 8 + cl + (cl & 1);
            }
            if tb.rows.len() < MOST_ROWS {
                let row_ = match &anhd {
                    Some(a) => {
                        let rel = u64::from(be32(a, 14));
                        jiffies += rel;
                        let op = u32::from(a.first().copied().unwrap_or(0));
                        if first_ops.len() < 8 && !first_ops.contains(&operation(op)) {
                            first_ops.push(operation(op));
                        }
                        let (x, y) = (be16(a, 6) as u16 as i16, be16(a, 8) as u16 as i16);
                        vec![frames.to_string(), pos.to_string(), operation(op), a.get(18).copied().unwrap_or(0).to_string(), rel.to_string(), format!("{} x {} at {x},{y}", be16(a, 2), be16(a, 4)), dlta.to_string(), format!("0x{:08X}", be32(a, 20))]
                    }
                    None => vec![frames.to_string(), pos.to_string(), operation(0), "-".into(), "-".into(), format!("{} x {}", dims.0, dims.1), "-".into(), "-".into()],
                };
                tb.rows.push(row_);
            }
        }
        if pos + 8 + len > size {
            stopped = crate::i18n::tf!("The chunk at byte {} says it's {} bytes, but the file ends first.", pos, len);
            break;
        }
        pos += 8 + len + (len & 1);
    }
    let secs = jiffies as f64 / 60.0;
    let mut summary = vec![(t("Format"), t("IFF ANIM animation")), (t("Frames"), frames.to_string())];
    if dims.0 > 0 {
        summary.push((t("Picture size"), format!("{} x {}", dims.0, dims.1)));
    }
    summary.push((t("Total time"), format!("{secs:.2} s ({jiffies} jiffies at 60 a second)")));
    if secs > 0.0 && frames > 1 {
        summary.push((t("Frames a second"), format!("{:.1}", (frames - 1) as f64 / secs)));
    }
    summary.push((t("Loops"), t("Not recorded: players repeat it from the first frame")));
    if frames == 0 {
        stopped = if stopped.is_empty() { t("No FORM ILBM frame found inside the ANIM.") } else { stopped };
    }
    if !stopped.is_empty() {
        summary.push((t("Stopped reading"), stopped.clone()));
    }
    let mut details = section("First frame");
    if planes > 0 {
        row(&mut details, "Bit planes", planes.to_string());
        row(&mut details, "Colours in palette", palette.to_string());
    }
    if let Some(c) = camg {
        let mut modes = Vec::new();
        for (bit, name) in [(0x800, "HAM"), (0x80, "Extra half-brite"), (4, "Interlaced"), (0x8000, "High resolution")] {
            if c & bit != 0 {
                modes.push(t(name));
            }
        }
        row(&mut details, "Screen mode", format!("0x{c:08X} {}", modes.join(", ")));
    }
    if !first_ops.is_empty() {
        row(&mut details, "Delta methods used", first_ops.join(", "));
    }
    if !stopped.is_empty() {
        row(&mut details, "Stopped reading", stopped);
    }
    let mut sections = Vec::new();
    if !details.rows.is_empty() {
        sections.push(details);
    }
    if !tb.rows.is_empty() {
        sections.push(Section { title: t("Frames"), rows: Vec::new(), tables: vec![tb] });
    }
    Report { summary, sections, ..Report::default() }
}
