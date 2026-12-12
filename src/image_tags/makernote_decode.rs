//! The maker-note blocks that cameras scramble, read back: Nikon's ShotInfo, LensData and ColorBalance (a stream
//! cipher keyed by the camera's serial number and shutter count) and Sony's enciphered Tag9050, Tag2010 and Tag94xx
//! blocks (each byte cubed, modulo 249). Both schemes are published by ExifTool's documentation; this is our own code
//! written from that description. A wrong key only gives meaningless bytes, which is why the version at the front of a
//! Nikon block, which isn't scrambled, is shown with them.

use super::exif::{Entry, Ifd};
use super::{clip, hex};
use crate::i18n::{tf, tr};
use crate::image_meta::Table;

/// Nikon's two 256-byte tables: one picks a start from the serial number, one from the shutter count.
const NIKON_A: [u8; 256] = [
    0xc1, 0xbf, 0x6d, 0x0d, 0x59, 0xc5, 0x13, 0x9d, 0x83, 0x61, 0x6b, 0x4f, 0xc7, 0x7f, 0x3d, 0x3d,
    0x53, 0x59, 0xe3, 0xc7, 0xe9, 0x2f, 0x95, 0xa7, 0x95, 0x1f, 0xdf, 0x7f, 0x2b, 0x29, 0xc7, 0x0d,
    0xdf, 0x07, 0xef, 0x71, 0x89, 0x3d, 0x13, 0x3d, 0x3b, 0x13, 0xfb, 0x0d, 0x89, 0xc1, 0x65, 0x1f,
    0xb3, 0x0d, 0x6b, 0x29, 0xe3, 0xfb, 0xef, 0xa3, 0x6b, 0x47, 0x7f, 0x95, 0x35, 0xa7, 0x47, 0x4f,
    0xc7, 0xf1, 0x59, 0x95, 0x35, 0x11, 0x29, 0x61, 0xf1, 0x3d, 0xb3, 0x2b, 0x0d, 0x43, 0x89, 0xc1,
    0x9d, 0x9d, 0x89, 0x65, 0xf1, 0xe9, 0xdf, 0xbf, 0x3d, 0x7f, 0x53, 0x97, 0xe5, 0xe9, 0x95, 0x17,
    0x1d, 0x3d, 0x8b, 0xfb, 0xc7, 0xe3, 0x67, 0xa7, 0x07, 0xf1, 0x71, 0xa7, 0x53, 0xb5, 0x29, 0x89,
    0xe5, 0x2b, 0xa7, 0x17, 0x29, 0xe9, 0x4f, 0xc5, 0x65, 0x6d, 0x6b, 0xef, 0x0d, 0x89, 0x49, 0x2f,
    0xb3, 0x43, 0x53, 0x65, 0x1d, 0x49, 0xa3, 0x13, 0x89, 0x59, 0xef, 0x6b, 0xef, 0x65, 0x1d, 0x0b,
    0x59, 0x13, 0xe3, 0x4f, 0x9d, 0xb3, 0x29, 0x43, 0x2b, 0x07, 0x1d, 0x95, 0x59, 0x59, 0x47, 0xfb,
    0xe5, 0xe9, 0x61, 0x47, 0x2f, 0x35, 0x7f, 0x17, 0x7f, 0xef, 0x7f, 0x95, 0x95, 0x71, 0xd3, 0xa3,
    0x0b, 0x71, 0xa3, 0xad, 0x0b, 0x3b, 0xb5, 0xfb, 0xa3, 0xbf, 0x4f, 0x83, 0x1d, 0xad, 0xe9, 0x2f,
    0x71, 0x65, 0xa3, 0xe5, 0x07, 0x35, 0x3d, 0x0d, 0xb5, 0xe9, 0xe5, 0x47, 0x3b, 0x9d, 0xef, 0x35,
    0xa3, 0xbf, 0xb3, 0xdf, 0x53, 0xd3, 0x97, 0x53, 0x49, 0x71, 0x07, 0x35, 0x61, 0x71, 0x2f, 0x43,
    0x2f, 0x11, 0xdf, 0x17, 0x97, 0xfb, 0x95, 0x3b, 0x7f, 0x6b, 0xd3, 0x25, 0xbf, 0xad, 0xc7, 0xc5,
    0xc5, 0xb5, 0x8b, 0xef, 0x2f, 0xd3, 0x07, 0x6b, 0x25, 0x49, 0x95, 0x25, 0x49, 0x6d, 0x71, 0xc7,
];
const NIKON_B: [u8; 256] = [
    0xa7, 0xbc, 0xc9, 0xad, 0x91, 0xdf, 0x85, 0xe5, 0xd4, 0x78, 0xd5, 0x17, 0x46, 0x7c, 0x29, 0x4c,
    0x4d, 0x03, 0xe9, 0x25, 0x68, 0x11, 0x86, 0xb3, 0xbd, 0xf7, 0x6f, 0x61, 0x22, 0xa2, 0x26, 0x34,
    0x2a, 0xbe, 0x1e, 0x46, 0x14, 0x68, 0x9d, 0x44, 0x18, 0xc2, 0x40, 0xf4, 0x7e, 0x5f, 0x1b, 0xad,
    0x0b, 0x94, 0xb6, 0x67, 0xb4, 0x0b, 0xe1, 0xea, 0x95, 0x9c, 0x66, 0xdc, 0xe7, 0x5d, 0x6c, 0x05,
    0xda, 0xd5, 0xdf, 0x7a, 0xef, 0xf6, 0xdb, 0x1f, 0x82, 0x4c, 0xc0, 0x68, 0x47, 0xa1, 0xbd, 0xee,
    0x39, 0x50, 0x56, 0x4a, 0xdd, 0xdf, 0xa5, 0xf8, 0xc6, 0xda, 0xca, 0x90, 0xca, 0x01, 0x42, 0x9d,
    0x8b, 0x0c, 0x73, 0x43, 0x75, 0x05, 0x94, 0xde, 0x24, 0xb3, 0x80, 0x34, 0xe5, 0x2c, 0xdc, 0x9b,
    0x3f, 0xca, 0x33, 0x45, 0xd0, 0xdb, 0x5f, 0xf5, 0x52, 0xc3, 0x21, 0xda, 0xe2, 0x22, 0x72, 0x6b,
    0x3e, 0xd0, 0x5b, 0xa8, 0x87, 0x8c, 0x06, 0x5d, 0x0f, 0xdd, 0x09, 0x19, 0x93, 0xd0, 0xb9, 0xfc,
    0x8b, 0x0f, 0x84, 0x60, 0x33, 0x1c, 0x9b, 0x45, 0xf1, 0xf0, 0xa3, 0x94, 0x3a, 0x12, 0x77, 0x33,
    0x4d, 0x44, 0x78, 0x28, 0x3c, 0x9e, 0xfd, 0x65, 0x57, 0x16, 0x94, 0x6b, 0xfb, 0x59, 0xd0, 0xc8,
    0x22, 0x36, 0xdb, 0xd2, 0x63, 0x98, 0x43, 0xa1, 0x04, 0x87, 0x86, 0xf7, 0xa6, 0x26, 0xbb, 0xd6,
    0x59, 0x4d, 0xbf, 0x6a, 0x2e, 0xaa, 0x2b, 0xef, 0xe6, 0x78, 0xb6, 0x4e, 0xe0, 0x2f, 0xdc, 0x7c,
    0xbe, 0x57, 0x19, 0x32, 0x7e, 0x2a, 0xd0, 0xb8, 0xba, 0x29, 0x00, 0x3c, 0x52, 0x7d, 0xa8, 0x49,
    0x3b, 0x2d, 0xeb, 0x25, 0x49, 0xfa, 0xa3, 0xaa, 0x39, 0xa7, 0xc5, 0xa7, 0x50, 0x11, 0x36, 0xfb,
    0xc6, 0x67, 0x4a, 0xf5, 0xa5, 0x12, 0x65, 0x7e, 0xb0, 0xdf, 0xaf, 0x4e, 0xb3, 0x61, 0x7f, 0x2f,
];

/// Nikon's scrambling, which is its own inverse: the same call scrambles and unscrambles. `data` is what follows the
/// four bytes of version, and `serial` and `count` are the camera's serial number and shutter count.
pub fn nikon_crypt(data: &mut [u8], serial: u32, count: u32) {
    let key = (count ^ (count >> 8) ^ (count >> 16) ^ (count >> 24)) as u8;
    let ci = u32::from(NIKON_A[(serial & 0xFF) as usize]);
    let mut cj = u32::from(NIKON_B[key as usize]);
    let mut ck = 0x60u32;
    for byte in data {
        cj = (cj + ci * ck) & 0xFF;
        ck = (ck + 1) & 0xFF;
        *byte ^= cj as u8;
    }
}

/// What Sony's cipher turns a byte into: its cube, modulo 249. The bytes from 249 up stay as they are.
fn sony_scramble(b: u8) -> u8 {
    if b >= 249 { b } else { (u32::from(b).pow(3) % 249) as u8 }
}

/// Sony's cipher undone. Cubing modulo 249 (3 x 83) gives each value below 249 a different result, so the way back is
/// a table made by trying every byte.
pub fn sony_decipher(data: &mut [u8]) {
    let mut back = [0u8; 256];
    for b in 0..=255u8 {
        back[sony_scramble(b) as usize] = b;
    }
    for byte in data {
        *byte = back[*byte as usize];
    }
}

/// The cipher itself, to make test data with.
#[cfg(test)]
pub fn sony_encipher(data: &mut [u8]) {
    for byte in data {
        *byte = sony_scramble(*byte);
    }
}

/// The camera's serial number as Nikon's key wants it: the digits of the serial, or a fixed number for the cameras that
/// have none a program can read.
fn nikon_serial(ifd: &Ifd, model: &str) -> u32 {
    let text = [0x1Du16, 0xA0].iter().find_map(|t| ifd.entry(*t)).map(Entry::text).unwrap_or_default();
    match text.trim().parse::<u32>() {
        Ok(n) => n,
        Err(_) if model.trim_end().ends_with("D50") => 0x22,
        Err(_) => 0x60,
    }
}

/// The hex of a block, 16 bytes a row, with the letters they would be.
fn dump(title: String, data: &[u8], start: usize) -> Table {
    const MOST_ROWS: usize = 64;
    let mut t = Table { title, columns: vec![tr("Offset").to_string(), tr("Bytes").to_string(), tr("Text").to_string()], rows: Vec::new() };
    for (i, row) in data.chunks(16).enumerate().take(MOST_ROWS) {
        let letters: String = row.iter().map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { '.' }).collect();
        t.rows.push(vec![format!("0x{:04X}", start + i * 16), hex(row, 16), letters]);
    }
    if data.len() > MOST_ROWS * 16 {
        t.rows.push(vec![String::new(), tf!("{n} more bytes not shown", n = data.len() - MOST_ROWS * 16), String::new()]);
    }
    t
}

fn version_of(data: &[u8]) -> String {
    data.get(..4).map(|v| String::from_utf8_lossy(v).chars().map(|c| if c.is_ascii_graphic() { c } else { '?' }).collect()).unwrap_or_default()
}

/// 2 to the power of a byte over 24, the way Nikon stores apertures and focal lengths.
fn stops(v: u8) -> f64 {
    2f64.powf(f64::from(v) / 24.0)
}

fn trim(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map_or(s.clone(), str::to_string)
}

/// Nikon's LensData (versions 0201 to 0204), named. 0204 has a byte more before the focus distance, so from there on
/// each field is a byte later. The numbers are how the camera wrote them: apertures and focal lengths are powers of
/// two, distance a power of ten. Checked on a D90's NEF (0204), whose lens data says 50 mm at f/1.8 as its EXIF does.
fn nikon_lens(data: &[u8], version: &str) -> Table {
    let mut t = Table { title: tr("Nikon lens data (decrypted)").to_string(), columns: vec![tr("Offset").to_string(), tr("Name").to_string(), tr("Value").to_string()], rows: Vec::new() };
    let mut add = |at: usize, name: &str, value: String| t.rows.push(vec![format!("0x{at:02X}"), name.to_string(), value]);
    add(0, "LensDataVersion", version_of(data));
    let at = |i: usize| data.get(i).copied();
    if let Some(v) = at(4).filter(|v| *v > 0) {
        add(4, "ExitPupilPosition", format!("{} mm", trim(2048.0 / f64::from(v))));
    }
    if let Some(v) = at(5) {
        add(5, "AFAperture", trim(stops(v)));
    }
    if let Some(v) = at(8) {
        add(8, "FocusPosition", format!("0x{v:02X}"));
    }
    let later = usize::from(version == "0204");
    let i = 9 + later;
    if let Some(v) = at(i) {
        add(i, "FocusDistance", if v == 0 { tr("Unknown").to_string() } else { format!("{:.2} m", 0.01 * 10f64.powf(f64::from(v) / 40.0)) });
    }
    let fields: [(&str, fn(u8) -> String); 9] = [
        ("FocalLength", |v| format!("{} mm", trim(5.0 * stops(v)))),
        ("LensIDNumber", |v| v.to_string()),
        ("LensFStops", |v| trim(f64::from(v) / 12.0)),
        ("MinFocalLength", |v| format!("{} mm", trim(5.0 * stops(v)))),
        ("MaxFocalLength", |v| format!("{} mm", trim(5.0 * stops(v)))),
        ("MaxApertureAtMinFocal", |v| trim(stops(v))),
        ("MaxApertureAtMaxFocal", |v| trim(stops(v))),
        ("MCUVersion", |v| v.to_string()),
        ("EffectiveMaxAperture", |v| trim(stops(v))),
    ];
    for (n, (name, show)) in fields.iter().enumerate() {
        let i = 0x0A + later + n;
        if let Some(v) = at(i) {
            add(i, name, show(v));
        }
    }
    t
}

/// The decoded blocks of one maker IFD, as tables, and a note saying what was done.
pub fn tables(maker: &str, ifd: &Ifd, model: &str) -> (Vec<Table>, Vec<String>) {
    let (mut tables, mut notes) = (Vec::new(), Vec::new());
    match maker {
        "Nikon" => {
            let Some(count) = ifd.entry(0xA7).and_then(Entry::first_u32) else { return (tables, notes) };
            let serial = nikon_serial(ifd, model);
            for (tag, title) in [(0x91u16, "Nikon shot info (decrypted)"), (0x98, "Nikon lens data (decrypted)"), (0x97, "Nikon colour balance (decrypted)")] {
                let Some(e) = ifd.entry(tag).filter(|e| e.data.len() > 4) else { continue };
                let version = version_of(&e.data);
                // Versions that start 01 aren't scrambled; the lens data's 0100 and 0101 are plain too.
                let plain = version.starts_with("01");
                let mut body = e.data[4..].to_vec();
                // Later colour balance blocks (a D90's 0211) keep bytes 4 to 283 plain, all zeros, and are scrambled
                // from byte 284: one that starts so is taken that way (its white balance levels then match the
                // maker note's own).
                let from = if tag == 0x97 && e.data.len() > 284 && e.data[4..284].iter().all(|b| *b == 0) { 284 } else { 4 };
                if !plain {
                    nikon_crypt(&mut body[from - 4..], serial, count);
                }
                let mut whole = e.data[..4].to_vec();
                whole.extend(&body);
                if tag == 0x98 && matches!(version.as_str(), "0201" | "0202" | "0203" | "0204") {
                    tables.push(nikon_lens(&whole, &version));
                } else {
                    tables.push(dump(tf!("{title} version {version}", title = tr(title)), &whole, 0));
                }
                notes.push(if plain {
                    tf!("Nikon block 0x{tag:04X} (version {version}) isn't scrambled; shown as it is")
                } else if from > 4 {
                    tf!("Nikon block 0x{tag:04X} (version {version}) decrypted from byte {from} with the serial number and shutter count {count}")
                } else {
                    tf!("Nikon block 0x{tag:04X} (version {version}) decrypted with the serial number and shutter count {count}")
                });
            }
        }
        "Sony" => {
            for (tag, name) in [(0x9050u16, "Tag9050"), (0x2010, "Tag2010"), (0x9400, "Tag9400"), (0x9402, "Tag9402"), (0x9403, "Tag9403"), (0x9404, "Tag9404"), (0x9405, "Tag9405"), (0x9406, "Tag9406"), (0x940A, "Tag940a"), (0x940C, "Tag940c"), (0x940E, "Tag940e")] {
                let Some(e) = ifd.entry(tag).filter(|e| e.data.len() > 8) else { continue };
                let mut data = e.data.clone();
                sony_decipher(&mut data);
                tables.push(dump(tf!("Sony {name} (deciphered)"), &data, 0));
                notes.push(tf!("Sony block {name} deciphered (every byte was cubed, modulo 249); its fields aren't named here"));
            }
        }
        _ => {}
    }
    for t in &mut tables {
        for row in &mut t.rows {
            for cell in row.iter_mut() {
                *cell = clip(cell, 700);
            }
        }
    }
    (tables, notes)
}
