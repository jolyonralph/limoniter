//! Photoshop image resources ("8BIM" blocks): every block listed, the known ones named and read.

use super::{Out, clip, hex, num, table, text_of, utf16};
use crate::i18n::{tf, tr};
use crate::image_meta::Section;

pub struct Found {
    pub section: Section,
    pub iptc: Vec<Vec<u8>>,
    pub xmp: Vec<String>,
    pub icc: Option<Vec<u8>>,
    pub exif: Vec<Vec<u8>>,
}

fn name(id: u16) -> &'static str {
    match id {
        0x03E8 => "Channels, rows, columns, depth, mode (obsolete)",
        0x03E9 => "Macintosh print manager info",
        0x03EA => "Macintosh page format info",
        0x03EB => "Indexed colour table (obsolete)",
        0x03ED => "ResolutionInfo",
        0x03EE => "Names of the alpha channels",
        0x03EF => "DisplayInfo (obsolete)",
        0x03F0 => "Caption",
        0x03F1 => "Border information",
        0x03F2 => "Background colour",
        0x03F3 => "Print flags",
        0x03F4 => "Grayscale and multichannel halftoning",
        0x03F5 => "Colour halftoning",
        0x03F6 => "Duotone halftoning",
        0x03F7 => "Grayscale and multichannel transfer function",
        0x03F8 => "Colour transfer functions",
        0x03F9 => "Duotone transfer functions",
        0x03FA => "Duotone image information",
        0x03FB => "Effective black and white values",
        0x03FD => "EPS options",
        0x03FE => "Quick mask information",
        0x0400 => "Layer state information",
        0x0401 => "Working path",
        0x0402 => "Layers group information",
        0x0404 => "IPTC-NAA record",
        0x0405 => "Image mode for raw format files",
        0x0406 => "JPEG quality",
        0x0408 => "Grid and guides information",
        0x0409 => "Thumbnail resource (Photoshop 4.0)",
        0x040A => "Copyright flag",
        0x040B => "URL",
        0x040C => "Thumbnail resource",
        0x040D => "Global angle",
        0x040E => "Colour samplers resource (old)",
        0x040F => "ICC profile",
        0x0410 => "Watermark",
        0x0411 => "ICC untagged profile",
        0x0412 => "Effects visible",
        0x0413 => "Spot halftone",
        0x0414 => "Document-specific IDs seed number",
        0x0415 => "Unicode alpha names",
        0x0416 => "Indexed colour table count",
        0x0417 => "Transparency index",
        0x0419 => "Global altitude",
        0x041A => "Slices",
        0x041B => "Workflow URL",
        0x041C => "Jump to XPEP",
        0x041D => "Alpha identifiers",
        0x041E => "URL list",
        0x0421 => "Version info",
        0x0422 => "EXIF data 1",
        0x0423 => "EXIF data 3",
        0x0424 => "XMP metadata",
        0x0425 => "Caption digest",
        0x0426 => "Print scale",
        0x0428 => "Pixel aspect ratio",
        0x0429 => "Layer comps",
        0x042A => "Alternate duotone colours",
        0x042B => "Alternate spot colours",
        0x042D => "Layer selection IDs",
        0x042E => "HDR toning information",
        0x042F => "Print information",
        0x0430 => "Layer groups enabled ID",
        0x0431 => "Colour samplers resource",
        0x0432 => "Measurement scale",
        0x0433 => "Timeline information",
        0x0434 => "Sheet disclosure",
        0x0435 => "DisplayInfo",
        0x0436 => "Onion skins",
        0x0438 => "Count information",
        0x043A => "Print information 2",
        0x043B => "Print style",
        0x043C => "Macintosh NSPrintInfo",
        0x043D => "Windows DEVMODE",
        0x043E => "Auto save file path",
        0x043F => "Auto save format",
        0x0440 => "Path selection state",
        0x07D0..=0x0BB6 => "Path information",
        0x0BB7 => "Name of clipping path",
        0x0BB8 => "Origin path info",
        0x1B58 => "Image Ready variables",
        0x1B59 => "Image Ready data sets",
        0x1F40 => "Lightroom workflow",
        0x2710 => "Print flags information",
        _ => "",
    }
}

fn pascal(d: &[u8]) -> String {
    let n = d.first().copied().unwrap_or(0) as usize;
    text_of(d.get(1..1 + n).unwrap_or(&[]))
}

fn unicode_string(d: &[u8], o: usize) -> Option<(String, usize)> {
    let n = u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize;
    let s = utf16(d.get(o + 4..o + 4 + n.checked_mul(2)?)?, false);
    Some((s.trim_matches('\0').to_string(), o + 4 + n * 2))
}

fn be32(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}
fn be16(d: &[u8], o: usize) -> Option<u16> {
    d.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]))
}

fn fixed(v: u32) -> f64 {
    v as f64 / 65536.0
}

fn read_one(id: u16, d: &[u8], f: &mut Found, out: &mut Out) -> String {
    match id {
        0x03ED => {
            let (Some(h), Some(hu), Some(wu), Some(v), Some(vu), Some(hu2)) =
                (be32(d, 0), be16(d, 4), be16(d, 6), be32(d, 8), be16(d, 12), be16(d, 14))
            else {
                return tr("(too short)").to_string();
            };
            let unit = |u: u16| if u == 1 { "pixels per inch" } else if u == 2 { "pixels per cm" } else { "?" };
            let _ = (wu, hu2);
            tf!("{h} x {v} {unit}", h = num(fixed(h)), v = num(fixed(v)), unit = tr(unit(hu)).to_string() + if hu == vu { "" } else { " (vertical unit differs)" })
        }
        0x03F0 => clip(&pascal(d), 400),
        0x03F3 => {
            let names = ["labels", "crop marks", "colour bars", "registration marks", "negative", "flip", "interpolate", "caption", "print flags"];
            let on: Vec<&str> = names.iter().enumerate().filter(|(i, _)| d.get(*i).copied().unwrap_or(0) != 0).map(|(_, n)| *n).collect();
            if on.is_empty() { tr("none set").to_string() } else { on.into_iter().map(|n| tr(n).to_string()).collect::<Vec<_>>().join(", ") }
        }
        0x0404 => {
            f.iptc.push(d.to_vec());
            tf!("{n} bytes of IPTC-IIM (see its section)", n = d.len())
        }
        0x0424 => {
            f.xmp.push(text_of(d).trim_matches('\0').to_string());
            tf!("{n} bytes of XMP (see its section)", n = d.len())
        }
        0x040F => {
            f.icc = Some(d.to_vec());
            tf!("{n} bytes of ICC profile (see its section)", n = d.len())
        }
        0x0422 | 0x0423 => {
            f.exif.push(if d.starts_with(b"Exif\0\0") { d[6..].to_vec() } else { d.to_vec() });
            tf!("{n} bytes of EXIF (see its section)", n = d.len())
        }
        0x0409 | 0x040C => {
            // format, width, height, widthbytes, total size, compressed size, bits, planes, then the data.
            let (Some(fmt), Some(w), Some(h), Some(csize), Some(bits), Some(planes)) = (be32(d, 0), be32(d, 4), be32(d, 8), be32(d, 20), be16(d, 24), be16(d, 26)) else {
                return tr("(too short)").to_string();
            };
            let jpeg = d.get(28..).unwrap_or(&[]);
            let kind = if fmt == 1 { "JPEG" } else { "raw RGB" };
            if fmt == 1 && jpeg.starts_with(&[0xFF, 0xD8]) {
                let end = (csize as usize).min(jpeg.len());
                let end = if end > 4 { end } else { jpeg.len() };
                out.embed(tr("Photoshop thumbnail").to_string(), jpeg[..end].to_vec());
            }
            tf!("{kind} thumbnail {w} x {h}, {bits} bits, {planes} planes, {csize} bytes")
        }
        0x040A => if d.first() == Some(&1) { tr("Copyrighted").to_string() } else { tr("Not copyrighted").to_string() },
        0x040B | 0x041B => text_of(d).trim_matches('\0').to_string(),
        0x0406 => {
            let q = be16(d, 0).map(|v| v as i16);
            let fmt = match be16(d, 2) {
                Some(0) => "standard",
                Some(1) => "optimised",
                Some(0x101) => "progressive",
                _ => "unknown format",
            };
            match q {
                Some(q) => tf!("Quality {q} ({fmt})", fmt = tr(fmt).to_string()),
                None => tr("(too short)").to_string(),
            }
        }
        0x040D | 0x0419 => be32(d, 0).map(|v| (v as i32).to_string()).unwrap_or_default(),
        0x0412 => if d.first() == Some(&1) { tr("Effects visible").to_string() } else { tr("Effects hidden").to_string() },
        0x0425 => d.iter().map(|b| format!("{b:02x}")).collect(),
        0x0421 => {
            let ver = be32(d, 0).unwrap_or(0);
            let real = d.get(4).copied().unwrap_or(0) != 0;
            let (writer, next) = unicode_string(d, 5).unwrap_or_default();
            let (reader, _) = unicode_string(d, next.max(5)).unwrap_or_default();
            tf!("Version {ver}, merged image {real}, written by {writer}, readable by {reader}", real = if real { tr("saved").to_string() } else { tr("not saved").to_string() })
        }
        0x0428 => match (be32(d, 0), d.get(4..12)) {
            (Some(v), Some(b)) => tf!("Version {v}, {x}", x = num(f64::from_be_bytes(b.try_into().unwrap_or([0; 8])))),
            _ => String::new(),
        },
        0x0414 => be32(d, 0).map(|v| v.to_string()).unwrap_or_default(),
        0x0416 => be16(d, 0).map(|v| tf!("{v} colours")).unwrap_or_default(),
        0x0417 => be16(d, 0).map(|v| tf!("Index {v}")).unwrap_or_default(),
        0x0415 => {
            let mut o = 0;
            let mut names = Vec::new();
            while let Some((s, n)) = unicode_string(d, o) {
                names.push(s);
                o = n;
            }
            names.join(", ")
        }
        0x03EE => {
            let mut o = 0;
            let mut names = Vec::new();
            while o < d.len() {
                let n = d[o] as usize;
                names.push(text_of(d.get(o + 1..o + 1 + n).unwrap_or(&[])));
                o += 1 + n;
            }
            names.join(", ")
        }
        0x03F2 => tf!("Colour space {s}, values {v}", s = be16(d, 0).unwrap_or(0), v = hex(d.get(2..10).unwrap_or(&[]), 8)),
        0x041A => {
            let ver = be32(d, 0).unwrap_or(0);
            if ver == 6 {
                // bounds (4 x i32), name, count.
                let b: Vec<i32> = (0..4).filter_map(|i| be32(d, 4 + i * 4)).map(|v| v as i32).collect();
                let (nm, next) = unicode_string(d, 20).unwrap_or_default();
                let n = be32(d, next).unwrap_or(0);
                tf!("Version 6, group \"{nm}\", {n} slices, bounds {b}", b = format!("{b:?}"))
            } else {
                tf!("Version {ver}, {n} bytes", n = d.len())
            }
        }
        0x0426 => tf!("{n} bytes", n = d.len()),
        0x043E => utf16(d, false).trim_matches('\0').to_string(),
        0x0BB7 => unicode_string(d, 0).map(|s| s.0).unwrap_or_else(|| pascal(d)),
        0x1F40 | 0x040E | 0x0431 | 0x0429 | 0x0433 => tf!("{n} bytes: {h}", n = d.len(), h = hex(d, 12)),
        _ => tf!("{n} bytes: {h}", n = d.len(), h = hex(d, 16)),
    }
}

pub fn read(d: &[u8], label: &str, out: &mut Out) -> Found {
    let title = if label.is_empty() { tr("Photoshop image resources").to_string() } else { format!("{} ({label})", tr("Photoshop image resources")) };
    let mut f = Found { section: Section::default(), iptc: Vec::new(), xmp: Vec::new(), icc: None, exif: Vec::new() };
    let mut t = table("Resource blocks", &["ID", "Name", "Resource name", "Size", "Value"]);
    let mut rows = Vec::new();
    let mut o = 0;
    let mut n = 0;
    while o + 12 <= d.len() {
        if !matches!(&d[o..o + 4], b"8BIM" | b"MeSa" | b"PHUT" | b"AgHg" | b"DCSR") {
            rows.push((tr("Problem").to_string(), tf!("Offset {o}: no 8BIM signature; the rest ({r} bytes) isn't read", r = d.len() - o)));
            break;
        }
        let id = u16::from_be_bytes([d[o + 4], d[o + 5]]);
        let nlen = d[o + 6] as usize;
        let name_end = o + 6 + 1 + nlen;
        let name_end = name_end + (name_end - (o + 6)) % 2; // pad the name (with its length byte) to even
        let rname = text_of(&d[o + 7..(o + 7 + nlen).min(d.len())]);
        let Some(size) = be32(d, name_end) else {
            rows.push((tr("Problem").to_string(), tf!("Offset {o}: the block header is cut short")));
            break;
        };
        let data_start = name_end + 4;
        let size = size as usize;
        let avail = d.len().saturating_sub(data_start);
        let (data, cut) = if size > avail { (&d[data_start.min(d.len())..], true) } else { (&d[data_start..data_start + size], false) };
        let mut value = read_one(id, data, &mut f, out);
        if cut {
            value = format!("{value} ({})", tf!("cut short: {size} bytes declared, {avail} present"));
        }
        let nm = match name(id) {
            "" => tr("Unknown").to_string(),
            s => tr(s).to_string(),
        };
        t.rows.push(vec![format!("0x{id:04X}"), nm, rname, size.to_string(), clip(&value, 600)]);
        n += 1;
        o = data_start + size + (size % 2);
    }
    rows.insert(0, (tr("Blocks").to_string(), n.to_string()));
    f.section = Section { title, rows, tables: vec![t] };
    f
}
