//! ICC profiles: the header, and every tag in the tag table with the common types read.

use super::{Out, clip, hex, num, table, text_of, utf16};
use crate::i18n::{tf, tr};
use crate::image_meta::Section;

fn be32(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}
fn be16(d: &[u8], o: usize) -> Option<u16> {
    d.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]))
}
fn s15f16(d: &[u8], o: usize) -> Option<f64> {
    be32(d, o).map(|v| v as i32 as f64 / 65536.0)
}
fn fourcc(d: &[u8], o: usize) -> String {
    match d.get(o..o + 4) {
        Some(b) => text_of(b).replace('\0', " ").trim_end().to_string(),
        None => String::new(),
    }
}

fn class_name(s: &str) -> String {
    match s {
        "scnr" => "Input device (scanner, camera)",
        "mntr" => "Display device",
        "prtr" => "Output device (printer)",
        "link" => "Device link",
        "spac" => "Colour space conversion",
        "abst" => "Abstract",
        "nmcl" => "Named colour",
        _ => return s.to_string(),
    }
    .to_string()
}

fn space_name(s: &str) -> String {
    match s {
        "XYZ" => "XYZ",
        "Lab" => "CIELAB",
        "Luv" => "CIELUV",
        "YCbr" => "YCbCr",
        "Yxy" => "CIE Yxy",
        "RGB" => "RGB",
        "GRAY" => "Grey",
        "HSV" => "HSV",
        "HLS" => "HLS",
        "CMYK" => "CMYK",
        "CMY" => "CMY",
        "2CLR" => "2 colour",
        "3CLR" => "3 colour",
        "4CLR" => "4 colour",
        "5CLR" => "5 colour",
        "6CLR" => "6 colour",
        _ => return s.to_string(),
    }
    .to_string()
}

fn platform_name(s: &str) -> String {
    match s {
        "APPL" => "Apple",
        "MSFT" => "Microsoft",
        "SGI" => "Silicon Graphics",
        "SUNW" => "Sun Microsystems",
        "TGNT" => "Taligent",
        "" | "\0\0\0\0" => "None",
        _ => return s.to_string(),
    }
    .to_string()
}

fn tag_name(sig: &str) -> &'static str {
    match sig {
        "A2B0" => "AToB0 (perceptual)",
        "A2B1" => "AToB1 (relative colorimetric)",
        "A2B2" => "AToB2 (saturation)",
        "B2A0" => "BToA0 (perceptual)",
        "B2A1" => "BToA1 (relative colorimetric)",
        "B2A2" => "BToA2 (saturation)",
        "D2B0" => "DToB0",
        "D2B1" => "DToB1",
        "D2B2" => "DToB2",
        "D2B3" => "DToB3",
        "B2D0" => "BToD0",
        "B2D1" => "BToD1",
        "B2D2" => "BToD2",
        "B2D3" => "BToD3",
        "bXYZ" => "BlueMatrixColumn",
        "gXYZ" => "GreenMatrixColumn",
        "rXYZ" => "RedMatrixColumn",
        "bTRC" => "BlueTRC",
        "gTRC" => "GreenTRC",
        "rTRC" => "RedTRC",
        "kTRC" => "GrayTRC",
        "bkpt" => "MediaBlackPoint",
        "wtpt" => "MediaWhitePoint",
        "calt" => "CalibrationDateTime",
        "chad" => "ChromaticAdaptation",
        "chrm" => "Chromaticity",
        "cicp" => "CodingIndependentCodePoints",
        "clro" => "ColorantOrder",
        "clrt" => "ColorantTable",
        "clot" => "ColorantTableOut",
        "cprt" => "Copyright",
        "desc" => "ProfileDescription",
        "dmdd" => "DeviceModelDescription",
        "dmnd" => "DeviceMfgDescription",
        "gamt" => "Gamut",
        "lumi" => "Luminance",
        "meas" => "Measurement",
        "meta" => "Metadata",
        "ncl2" => "NamedColor2",
        "pre0" => "Preview0",
        "pre1" => "Preview1",
        "pre2" => "Preview2",
        "pseq" => "ProfileSequenceDescription",
        "psid" => "ProfileSequenceIdentifier",
        "rig0" => "PerceptualRenderingIntentGamut",
        "rig2" => "SaturationRenderingIntentGamut",
        "targ" => "CharTarget",
        "tech" => "Technology",
        "vued" => "ViewingConditionsDescription",
        "view" => "ViewingConditions",
        "vcgt" => "VideoCardGamma (Apple)",
        "mmod" => "MakeAndModel (Apple)",
        "ciis" => "ColorimetricIntentImageState",
        "scoe" => "SceneColorimetryEstimates",
        "sape" => "SceneAppearanceEstimates",
        "fpce" => "FocalPlaneColorimetryEstimates",
        "bfd " => "UcrBgSpecification",
        "ndin" => "NativeDisplayInfo (Apple)",
        "dscm" => "ProfileDescriptionML",
        "MS00" => "WCS Profile (Microsoft)",
        "arts" => "AbsoluteToRelativeTransforms",
        "mpet" => "MultiProcessElements",
        "smap" => "SaturationMap",
        "iccb" => "Adobe Illustrator tag",
        _ => "",
    }
}

fn mluc(d: &[u8]) -> Option<String> {
    let n = be32(d, 8)? as usize;
    let rec = be32(d, 12)? as usize;
    if rec < 12 || n > 256 {
        return None;
    }
    let mut parts = Vec::new();
    for i in 0..n {
        let r = 16 + i * rec;
        let lang = text_of(d.get(r..r + 2)?);
        let country = text_of(d.get(r + 2..r + 4)?);
        let len = be32(d, r + 4)? as usize;
        let off = be32(d, r + 8)? as usize;
        let s = utf16(d.get(off..off.checked_add(len)?)?, false);
        parts.push(if n > 1 { format!("{s} [{lang}-{country}]") } else { s });
    }
    Some(parts.join("; "))
}

fn describe(d: &[u8]) -> String {
    let ty = fourcc(d, 0);
    let text = |s: String| clip(s.trim_matches('\0').trim(), 400);
    match ty.as_str() {
        "desc" => {
            let len = be32(d, 8).unwrap_or(0) as usize;
            text(text_of(d.get(12..12 + len.min(d.len().saturating_sub(12))).unwrap_or(&[])))
        }
        "mluc" => mluc(d).map(text).unwrap_or_else(|| tr("(damaged text)").to_string()),
        "text" => text(text_of(d.get(8..).unwrap_or(&[]))),
        "XYZ" => {
            let mut v = Vec::new();
            let mut o = 8;
            while let Some(x) = s15f16(d, o) {
                v.push(format!("{:.4}", x));
                o += 4;
                if v.len() >= 12 {
                    break;
                }
            }
            if v.len() >= 3 { format!("X {}, Y {}, Z {}{}", v[0], v[1], v[2], if v.len() > 3 { format!(" (+{} more)", (v.len() - 3) / 3) } else { String::new() }) } else { v.join(", ") }
        }
        "curv" => {
            let n = be32(d, 8).unwrap_or(0) as usize;
            match n {
                0 => tr("Identity (linear)").to_string(),
                1 => match be16(d, 12) {
                    Some(g) => tf!("Gamma {g}", g = num(g as f64 / 256.0)),
                    None => String::new(),
                },
                _ => {
                    let pts: Vec<u16> = (0..n.min(1 << 16)).filter_map(|i| be16(d, 12 + i * 2)).collect();
                    let at = |f: f64| pts.get(((pts.len() - 1) as f64 * f) as usize).map(|v| format!("{:.3}", *v as f64 / 65535.0)).unwrap_or_default();
                    if pts.is_empty() {
                        String::new()
                    } else {
                        tf!("Curve of {n} points (0%: {a}, 25%: {b}, 50%: {c}, 75%: {e}, 100%: {f})", a = at(0.0), b = at(0.25), c = at(0.5), e = at(0.75), f = at(1.0))
                    }
                }
            }
        }
        "para" => {
            let f = be16(d, 8).unwrap_or(99);
            let counts = [1, 3, 4, 5, 7];
            let n = counts.get(f as usize).copied().unwrap_or(0);
            let p: Vec<String> = (0..n).filter_map(|i| s15f16(d, 12 + i * 4)).map(|v| format!("{:.4}", v)).collect();
            let kind = ["Y = X^g", "CIE 122-1966", "IEC 61966-3", "IEC 61966-2.1 (sRGB)", "IEC 61966-2.1 with offset"].get(f as usize).copied().unwrap_or("unknown");
            tf!("Parametric curve, {kind}: {p}", p = p.join(", "))
        }
        "sf32" => {
            let v: Vec<String> = (0..9).filter_map(|i| s15f16(d, 8 + i * 4)).map(|v| format!("{:.4}", v)).collect();
            v.join(", ")
        }
        "dtim" => {
            let v: Vec<u16> = (0..6).filter_map(|i| be16(d, 8 + i * 2)).collect();
            if v.len() == 6 { format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", v[0], v[1], v[2], v[3], v[4], v[5]) } else { String::new() }
        }
        "sig " => fourcc(d, 8),
        "mft1" | "mft2" | "mAB " | "mBA " | "mpet" => {
            let (i, o) = (d.get(8).copied().unwrap_or(0), d.get(9).copied().unwrap_or(0));
            tf!("Colour lookup table, {i} in, {o} out ({ty})")
        }
        "meas" => {
            let obs = ["Unknown", "CIE 1931", "CIE 1964"].get(be32(d, 8).unwrap_or(9) as usize).copied().unwrap_or("?");
            let geo = ["Unknown", "0/45 or 45/0", "0/d or d/0"].get(be32(d, 20).unwrap_or(9) as usize).copied().unwrap_or("?");
            tf!("Observer {obs}, geometry {geo}")
        }
        "view" => tr("Viewing conditions (illuminant, surround)").to_string(),
        "ncl2" => tf!("{n} named colours", n = be32(d, 12).unwrap_or(0)),
        "vcgt" => tf!("{n} bytes of video card gamma", n = d.len()),
        "cicp" => format!("{} {} {} {}", d.get(8).copied().unwrap_or(0), d.get(9).copied().unwrap_or(0), d.get(10).copied().unwrap_or(0), d.get(11).copied().unwrap_or(0)),
        "dict" => tf!("Dictionary of {n} entries", n = be32(d, 8).unwrap_or(0)),
        "chrm" => {
            let n = be16(d, 8).unwrap_or(0);
            let v: Vec<String> = (0..n as usize * 2).filter_map(|i| s15f16(d, 12 + i * 4)).map(|v| format!("{:.4}", v)).collect();
            v.join(", ")
        }
        _ => tf!("{n} bytes: {h}", n = d.len(), h = hex(d, 12)),
    }
}

pub fn read(d: &[u8], label: &str, out: &mut Out) {
    let title = if label.is_empty() { tr("ICC profile").to_string() } else { format!("{} ({label})", tr("ICC profile")) };
    if d.len() < 132 {
        out.section(Section { title, rows: vec![(tr("Problem").to_string(), tf!("Too short to be an ICC profile ({n} bytes)", n = d.len()))], tables: Vec::new() });
        return;
    }
    let mut rows: Vec<(String, String)> = Vec::new();
    let size = be32(d, 0).unwrap_or(0) as usize;
    let mut sz = tf!("{n} bytes", n = size);
    if size != d.len() {
        sz = tf!("{n} bytes (the data is {m} bytes)", n = size, m = d.len());
    }
    rows.push((tr("Profile size").to_string(), sz));
    rows.push((tr("Preferred CMM").to_string(), fourcc(d, 4)));
    let ver = format!("{}.{}.{}", d[8], d[9] >> 4, d[9] & 0xF);
    rows.push((tr("Version").to_string(), ver));
    rows.push((tr("Profile class").to_string(), format!("{} ({})", class_name(&fourcc(d, 12)), fourcc(d, 12))));
    rows.push((tr("Colour space").to_string(), space_name(fourcc(d, 16).trim())));
    rows.push((tr("Profile connection space").to_string(), space_name(fourcc(d, 20).trim())));
    let dt: Vec<u16> = (0..6).filter_map(|i| be16(d, 24 + i * 2)).collect();
    if dt.len() == 6 {
        rows.push((tr("Created").to_string(), format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", dt[0], dt[1], dt[2], dt[3], dt[4], dt[5])));
    }
    if &d[36..40] != b"acsp" {
        rows.push((tr("Problem").to_string(), tr("The 'acsp' signature is missing at offset 36; this may not be an ICC profile").to_string()));
    }
    rows.push((tr("Primary platform").to_string(), platform_name(&fourcc(d, 40))));
    let flags = be32(d, 44).unwrap_or(0);
    rows.push((
        tr("Flags").to_string(),
        format!(
            "0x{flags:08X} ({}, {})",
            if flags & 1 != 0 { tr("embedded") } else { tr("not embedded") },
            if flags & 2 != 0 { tr("cannot be used independently") } else { tr("can be used independently") }
        ),
    ));
    rows.push((tr("Device manufacturer").to_string(), fourcc(d, 48)));
    rows.push((tr("Device model").to_string(), fourcc(d, 52)));
    let attr = be32(d, 60).unwrap_or(0);
    rows.push((
        tr("Device attributes").to_string(),
        format!(
            "{}, {}, {}, {}",
            if attr & 1 != 0 { tr("transparency") } else { tr("reflective") },
            if attr & 2 != 0 { tr("matte") } else { tr("glossy") },
            if attr & 4 != 0 { tr("negative") } else { tr("positive") },
            if attr & 8 != 0 { tr("black and white") } else { tr("colour") }
        ),
    ));
    let intent = match be32(d, 64).unwrap_or(9) {
        0 => "Perceptual",
        1 => "Media-relative colorimetric",
        2 => "Saturation",
        3 => "ICC-absolute colorimetric",
        _ => "Unknown",
    };
    rows.push((tr("Rendering intent").to_string(), tr(intent).to_string()));
    if let (Some(x), Some(y), Some(z)) = (s15f16(d, 68), s15f16(d, 72), s15f16(d, 76)) {
        rows.push((tr("Illuminant (PCS)").to_string(), format!("X {x:.4}, Y {y:.4}, Z {z:.4}")));
    }
    rows.push((tr("Profile creator").to_string(), fourcc(d, 80)));
    let id = &d[84..100];
    rows.push((tr("Profile ID").to_string(), if id.iter().all(|&b| b == 0) { tr("not set").to_string() } else { id.iter().map(|b| format!("{b:02x}")).collect() }));

    let count = be32(d, 128).unwrap_or(0) as usize;
    let mut t = table("ICC tags", &["Signature", "Name", "Type", "Offset", "Size", "Value"]);
    let mut summary_name = String::new();
    let mut copyright = String::new();
    let max = (d.len().saturating_sub(132)) / 12;
    if count > max {
        rows.push((tr("Problem").to_string(), tf!("The tag count {count} is more than fits ({max}); read what is there")));
    }
    for i in 0..count.min(max).min(2000) {
        let r = 132 + i * 12;
        let sig = fourcc(d, r);
        let (off, len) = (be32(d, r + 4).unwrap_or(0) as usize, be32(d, r + 8).unwrap_or(0) as usize);
        let data = off.checked_add(len).and_then(|e| d.get(off..e));
        let (ty, val) = match data {
            Some(b) if b.len() >= 8 => (fourcc(b, 0), describe(b)),
            Some(_) => (String::new(), tr("(too short)").to_string()),
            None => (String::new(), tr("(offset or size outside the profile)").to_string()),
        };
        if sig == "desc" {
            summary_name = val.clone();
        }
        if sig == "cprt" {
            copyright = val.clone();
        }
        let name = match tag_name(&sig) {
            "" => tr("Unknown").to_string(),
            n => n.to_string(),
        };
        t.rows.push(vec![sig, name, ty, off.to_string(), len.to_string(), val]);
    }
    if !summary_name.is_empty() {
        rows.insert(0, (tr("Description").to_string(), summary_name));
    }
    if !copyright.is_empty() {
        rows.push((tr("Copyright").to_string(), copyright));
    }
    rows.push((tr("Tags").to_string(), count.to_string()));
    out.section(Section { title, rows, tables: vec![t] });
}
