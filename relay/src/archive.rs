//! .tar.gz files, written for `backup` and read for `update` (a release's download), without needing `tar` on the
//! server or in the container: the tar format's plain "ustar" headers, and gzip through miniz_oxide (already part of
//! Limoniter). Also the smallest of PNG files, for the QR code encoder Limoniter shares with the relay.

use std::path::Path;

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

pub fn gzip(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    out.extend(miniz_oxide::deflate::compress_to_vec(data, 6));
    out.extend(crc32(data).to_le_bytes());
    out.extend((data.len() as u32).to_le_bytes());
    out
}

pub fn gunzip(data: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "That isn't a gzip file.".to_string();
    if data.len() < 18 || data[0..3] != [0x1f, 0x8b, 8] {
        return Err(bad());
    }
    let flags = data[3];
    let mut at = 10;
    if flags & 4 != 0 {
        let extra = usize::from(u16::from_le_bytes([*data.get(at).ok_or_else(bad)?, *data.get(at + 1).ok_or_else(bad)?]));
        at += 2 + extra;
    }
    for flag in [8u8, 16] {
        if flags & flag != 0 {
            at += data.get(at..).ok_or_else(bad)?.iter().position(|&b| b == 0).ok_or_else(bad)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let body = data.get(at..data.len() - 8).ok_or_else(bad)?;
    let out = miniz_oxide::inflate::decompress_to_vec(body).map_err(|_| "The gzip file is damaged.".to_string())?;
    let crc = u32::from_le_bytes(data[data.len() - 8..data.len() - 4].try_into().unwrap_or([0; 4]));
    if crc != crc32(&out) {
        return Err("The gzip file is damaged (its check doesn't match).".into());
    }
    Ok(out)
}

/// One file or folder in a tar archive.
pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
    pub mode: u32,
    pub folder: bool,
}

fn octal(field: &mut [u8], value: u64) {
    let width = field.len() - 1;
    let text = format!("{value:0width$o}");
    field[..width].copy_from_slice(&text.as_bytes()[text.len() - width..]);
    field[width] = 0;
}

pub fn tar(entries: &[Entry], mtime: u64) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for entry in entries {
        let mut header = [0u8; 512];
        let name = if entry.folder && !entry.name.ends_with('/') { format!("{}/", entry.name) } else { entry.name.clone() };
        // Long names go in the prefix field, split at a slash.
        let (prefix, name) = if name.len() <= 100 {
            ("", name.as_str())
        } else {
            let split = name[..name.len().min(156)].rfind('/').filter(|&i| name.len() - i - 1 <= 100).ok_or_else(|| format!("{name} is too long a name for the archive."))?;
            (&name[..split], &name[split + 1..])
        };
        header[..name.len()].copy_from_slice(name.as_bytes());
        octal(&mut header[100..108], u64::from(entry.mode));
        octal(&mut header[108..116], 0);
        octal(&mut header[116..124], 0);
        octal(&mut header[124..136], if entry.folder { 0 } else { entry.data.len() as u64 });
        octal(&mut header[136..148], mtime);
        header[148..156].copy_from_slice(b"        ");
        header[156] = if entry.folder { b'5' } else { b'0' };
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
        let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
        let text = format!("{sum:06o}\0 ");
        header[148..156].copy_from_slice(text.as_bytes());
        out.extend_from_slice(&header);
        if !entry.folder {
            out.extend_from_slice(&entry.data);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
    }
    out.resize(out.len() + 1024, 0);
    Ok(out)
}

/// The files in a tar archive (folders and links left out), as (name, mode, contents).
pub fn untar(data: &[u8]) -> Result<Vec<(String, u32, Vec<u8>)>, String> {
    let field = |bytes: &[u8]| String::from_utf8_lossy(bytes.split(|&b| b == 0).next().unwrap_or(&[])).trim().to_string();
    let number = |bytes: &[u8]| u64::from_str_radix(&field(bytes), 8).unwrap_or(0);
    let mut files = Vec::new();
    let mut at = 0;
    while at + 512 <= data.len() {
        let header = &data[at..at + 512];
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let name = field(&header[..100]);
        let prefix = field(&header[345..500]);
        let name = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let size = number(&header[124..136]) as usize;
        let mode = number(&header[100..108]) as u32;
        let start = at + 512;
        let body = data.get(start..start + size).ok_or("The archive is cut short.")?;
        if matches!(header[156], b'0' | 0) {
            files.push((name, mode, body.to_vec()));
        }
        at = start + size.div_ceil(512) * 512;
    }
    Ok(files)
}

/// The files under a folder, for an archive, named from `name` on.
pub fn entries_of(folder: &Path, name: &str, out: &mut Vec<Entry>) -> std::io::Result<()> {
    out.push(Entry { name: name.to_string(), data: Vec::new(), mode: 0o700, folder: true });
    let mut children: Vec<_> = std::fs::read_dir(folder)?.flatten().collect();
    children.sort_by_key(|e| e.file_name());
    for child in children {
        let child_name = format!("{name}/{}", child.file_name().to_string_lossy());
        let kind = child.file_type()?;
        if kind.is_dir() {
            entries_of(&child.path(), &child_name, out)?;
        } else if kind.is_file() {
            out.push(Entry { name: child_name, data: std::fs::read(child.path())?, mode: 0o600, folder: false });
        }
    }
    Ok(())
}

/// A PNG of RGBA pixels, uncompressed inside (deflate's "stored" blocks): small enough for a QR code.
pub fn png_rgba(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if rgba.len() != width * height * 4 {
        return Err("The picture's size doesn't match its pixels.".into());
    }
    let mut raw = Vec::with_capacity(height * (width * 4 + 1));
    for row in rgba.chunks(width * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let chunk = |png: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]| {
        png.extend((body.len() as u32).to_be_bytes());
        let mut checked = kind.to_vec();
        checked.extend_from_slice(body);
        png.extend_from_slice(&checked);
        png.extend(crc32(&checked).to_be_bytes());
    };
    let mut header = Vec::new();
    header.extend((width as u32).to_be_bytes());
    header.extend((height as u32).to_be_bytes());
    header.extend([8, 6, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 1));
    chunk(&mut png, b"IEND", &[]);
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tar_gz_reads_back_what_was_written() {
        let long = format!("{}/{}", "folder".repeat(20), "file.txt");
        let entries = vec![
            Entry { name: "a".into(), data: vec![], mode: 0o755, folder: true },
            Entry { name: "a/one.txt".into(), data: b"hello".to_vec(), mode: 0o644, folder: false },
            Entry { name: long.clone(), data: vec![7; 1000], mode: 0o600, folder: false },
        ];
        let packed = gzip(&tar(&entries, 1_796_824_923).unwrap());
        let files = untar(&gunzip(&packed).unwrap()).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0], ("a/one.txt".to_string(), 0o644, b"hello".to_vec()));
        assert_eq!((files[1].0.as_str(), files[1].2.len()), (long.as_str(), 1000));
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert!(gunzip(b"not a gzip file at all").is_err());
    }
}
