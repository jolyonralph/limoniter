//! File properties for DOS programs: .COM files and MZ .EXE files (`file_kinds_exe`). An MZ file's header is read
//! field by field; a program with a newer header after its DOS stub (NE, PE, LE, LX) goes on to
//! `file_kinds_exe_new`. Packers, DOS extenders and compilers are named only where their own text or marks are in
//! the file, never guessed from the code.

use crate::file_kinds_exe::{Ctx, bytes_text, find, hex_run, le16, le32, row, section, text_around};
use crate::i18n::{tf, tr};
use crate::image_meta::Report;

/// The most a DOS .COM program can be: one 64 KB segment less the 256 bytes of the program segment prefix.
const COM_MOST: u64 = 65_280;
/// What's read for signatures: the start of the file, where stubs and runtimes keep theirs.
const SCAN: usize = 64 * 1024;

pub(crate) fn read(c: &Ctx) -> Option<Report> {
    if matches!(c.head.get(..2), Some(b"MZ" | b"ZM")) {
        return mz(c);
    }
    if c.named("com") {
        return com(c);
    }
    None
}

/// Whether the bytes look like text, which a file named .COM sometimes is.
fn looks_like_text(b: &[u8]) -> bool {
    !b.is_empty() && b.iter().all(|c| matches!(c, 0x09 | 0x0A | 0x0D | 0x1A) || (0x20..0x7F).contains(c) || *c >= 0xA0)
}

/// What packs a program, named by the text or mark it leaves. `exe_header`: the file starts with an MZ header, whose
/// bytes at 0x1C are where some packers put a mark.
fn packer(scan: &[u8], exe_header: bool) -> Option<String> {
    let at = |n: usize, len: usize| scan.get(n..n + len);
    if exe_header {
        match at(0x1C, 4) {
            Some(b"LZ91") => return Some("LZEXE 0.91".into()),
            Some(b"LZ09") => return Some("LZEXE 0.90".into()),
            _ => {}
        }
    }
    if let Some(i) = find(&scan[..scan.len().min(0x400)], b"PKLITE") {
        let mut name = String::from("PKLITE");
        if exe_header && (0x1C..0x40).contains(&i) {
            let w = le16(scan, 0x1C);
            name = format!("PKLITE {}.{:02}", (w >> 8) & 0x0F, w & 0xFF);
            if w & 0x1000 != 0 {
                name.push_str(&format!(", {}", tr("extra compression")));
            }
            if w & 0x2000 != 0 {
                name.push_str(&format!(", {}", tr("large model")));
            }
        }
        return Some(name);
    }
    if let Some(i) = find(&scan[..scan.len().min(0x800)], b"UPX!") {
        // UPX writes its version in a text near its mark: "$Id: UPX 3.96 Copyright ...".
        let version = find(&scan[..scan.len().min(0x1000)], b"UPX ").map(|v| text_around(scan, v, 30)).filter(|t| t.chars().nth(4).is_some_and(|c| c.is_ascii_digit()));
        let _ = i;
        return Some(match version {
            Some(v) => format!("UPX ({})", v.split_whitespace().take(2).collect::<Vec<_>>().join(" ")),
            None => "UPX".into(),
        });
    }
    if find(&scan[..scan.len().min(0x600)], b"Packed file is corrupt").is_some() {
        return Some("EXEPACK".into());
    }
    let diet = if exe_header { scan.get(0x18..0x60) } else { scan.get(..0x60) };
    if diet.is_some_and(|d| find(d, b"dlz").is_some()) {
        return Some("DIET".into());
    }
    None
}

/// The DOS extenders and runtimes whose own text is in the start of the file.
fn extender(scan: &[u8]) -> Option<&'static str> {
    const KNOWN: [(&[u8], &str); 10] = [
        (b"DOS/4GW", "DOS/4GW"),
        (b"DOS/4G", "DOS/4G"),
        (b"DOS/32A", "DOS/32 Advanced"),
        (b"PMODE/W", "PMODE/W"),
        (b"PMODE v", "PMODE"),
        (b"CWSDPMI", "CWSDPMI (DJGPP)"),
        (b"go32-v2", "DJGPP go32 stub"),
        (b"Phar Lap", "Phar Lap"),
        (b"WDOSX", "WDOSX"),
        (b"CauseWay", "CauseWay"),
    ];
    KNOWN.iter().find(|(needle, _)| find(scan, needle).is_some()).map(|(_, name)| *name)
}

/// Compilers and runtimes whose copyright text is in the start of the file: each with the text found.
fn compilers(scan: &[u8]) -> Vec<String> {
    const KNOWN: [(&[u8], &str); 9] = [
        (b"Borland C++ - Copyright", "Borland C++"),
        (b"Turbo C++ - Copyright", "Turbo C++"),
        (b"Turbo C - Copyright", "Turbo C"),
        (b"Portions Copyright (c) 198", "Borland Pascal runtime"),
        (b"MS Run-Time Library", "Microsoft C runtime"),
        (b"WATCOM C/C++", "Watcom C/C++"),
        (b"Copyright by WATCOM", "Watcom"),
        (b"Quick C", "Microsoft QuickC"),
        (b"Free Pascal", "Free Pascal"),
    ];
    let mut out: Vec<String> = Vec::new();
    for (needle, name) in KNOWN {
        if let Some(i) = find(scan, needle) {
            let text = text_around(scan, i, 70);
            let line = if text.is_empty() { name.to_string() } else { format!("{name}: {text}") };
            if !out.iter().any(|o| o.starts_with(name)) {
                out.push(line);
            }
        }
    }
    out
}

/// A copyright or version line of plain text in the first bytes, which many small programs begin with.
fn banner(b: &[u8]) -> Option<String> {
    let mut start = 0;
    while start < b.len() {
        let run = b[start..].iter().take_while(|c| (0x20..0x7F).contains(*c)).count();
        if run >= 8 {
            let text = String::from_utf8_lossy(&b[start..start + run]).trim().to_string();
            let low = text.to_lowercase();
            if low.contains("(c)") || low.contains("copyright") || low.contains("version") {
                return Some(text);
            }
        }
        start += run.max(1);
    }
    None
}

fn com(c: &Ctx) -> Option<Report> {
    let b = c.read(0, SCAN.min(c.len as usize));
    if looks_like_text(&b[..b.len().min(512)]) {
        return None;
    }
    let mut summary = vec![(tr("Format").to_string(), tr("DOS .COM program (no header: it is loaded as it is at offset 0x100 and started there)").to_string())];
    row(&mut summary, tr("File size"), bytes_text(c.len));
    let fits = if c.len <= COM_MOST {
        tf!("Yes: a .COM program is at most {} bytes", crate::file_kinds_disks::grouped(COM_MOST as usize))
    } else {
        tf!("No: DOS loads at most {} bytes of a .COM program, so this one can't run as it is", crate::file_kinds_disks::grouped(COM_MOST as usize))
    };
    row(&mut summary, tr("Fits in a segment"), fits);
    row(&mut summary, tr("Starts with"), starts_with(&b));
    if let Some(p) = packer(&b, false) {
        row(&mut summary, tr("Packed with"), p);
    }
    row(&mut summary, tr("Text near the start"), banner(&b[..b.len().min(256)]).unwrap_or_default());
    // A message printed by DOS function 9 as the first thing: MOV AH,9 / MOV DX,msg / INT 21h.
    if b.starts_with(&[0xB4, 0x09, 0xBA]) && b.get(5..7) == Some(&[0xCD, 0x21]) {
        row(&mut summary, tr("It begins by"), tr("printing a message through DOS (function 9)"));
    }
    for hint in extender(&b).into_iter().map(String::from).chain(compilers(&b)) {
        row(&mut summary, tr("Made with"), hint);
    }
    Some(Report { summary, ..Report::default() })
}

/// The first bytes, and what a jump among them says.
fn starts_with(b: &[u8]) -> String {
    let bytes = hex_run(&b[..b.len().min(8)]);
    match b.first() {
        Some(0xE9) if b.len() >= 3 => {
            let to = (0x103u32 + u32::from(le16(b, 1))) & 0xFFFF;
            tf!("{} (a jump to 0x{:04X}, offset {} in the file{})", bytes, to, to.saturating_sub(0x100), if to > 0x103 { tr(", over what's between") } else { "" })
        }
        Some(0xEB) if b.len() >= 2 => {
            let to = (0x102i32 + i32::from(b[1] as i8)) as u32 & 0xFFFF;
            tf!("{} (a short jump to 0x{:04X}, offset {} in the file{})", bytes, to, to.saturating_sub(0x100), if to > 0x102 { tr(", over what's between") } else { "" })
        }
        _ => bytes,
    }
}

fn mz(c: &Ctx) -> Option<Report> {
    let h = &c.head;
    if h.len() < 28 {
        return None;
    }
    let (last, pages, relocs, header_paras) = (u32::from(le16(h, 2)), u32::from(le16(h, 4)), le16(h, 6), u32::from(le16(h, 8)));
    let (min_extra, max_extra) = (u32::from(le16(h, 10)), u32::from(le16(h, 12)));
    let (ss, sp, checksum, ip, cs) = (le16(h, 14), le16(h, 16), le16(h, 18), le16(h, 20), le16(h, 22));
    let (reloc_at, overlay_number) = (le16(h, 24), le16(h, 26));
    let header_bytes = u64::from(header_paras) * 16;
    // The program ends where the last page does; the last page holds `last` bytes (0 means all 512).
    let end = if pages == 0 { 0 } else { u64::from(pages) * 512 - if last == 0 { 0 } else { 512 - u64::from(last) } };
    let image = end.saturating_sub(header_bytes);

    let scan = c.read(0, SCAN.min(c.len as usize));
    let new_at = (reloc_at >= 0x40 && c.len >= 0x40).then(|| u64::from(le32(h, 0x3C))).filter(|at| *at >= 0x40 && *at + 4 <= c.len);
    let new = new_at.and_then(|at| crate::file_kinds_exe_new::read(c, at, &scan));

    let mut summary: Vec<(String, String)> = Vec::new();
    let mut sections = Vec::new();
    if let Some(new) = new {
        summary = new.summary;
        sections = new.sections;
    } else {
        let plain = if c.named("com") { tr("A DOS .EXE program with the wrong ending (.COM): DOS goes by the MZ header, so it runs as an .EXE") } else { tr("DOS .EXE program (MZ)") };
        summary.push((tr("Format").to_string(), plain.to_string()));
        row(&mut summary, tr("File size"), bytes_text(c.len));
        row(&mut summary, tr("Code starts at"), format!("{cs:04X}:{ip:04X} (offset {} in the file)", header_bytes + u64::from(cs) * 16 + u64::from(ip)));
        row(&mut summary, tr("Stack"), format!("{ss:04X}:{sp:04X}"));
        if let Some(p) = packer(&scan, true) {
            row(&mut summary, tr("Packed with"), p);
        }
        if let Some(e) = extender(&scan) {
            row(&mut summary, tr("DOS extender"), e);
        }
        for hint in compilers(&scan) {
            row(&mut summary, tr("Made with"), hint);
        }
    }
    // Extenders and packers of a program with a new header are named in its own rows; here too if its stub says.
    if !summary.iter().any(|(l, _)| l == tr("DOS extender"))
        && let Some(e) = extender(&scan)
        && new_at.is_some()
    {
        row(&mut summary, tr("DOS extender"), e);
    }

    let mut rows = Vec::new();
    row(&mut rows, tr("Signature"), String::from_utf8_lossy(&h[..2]).to_string());
    row(&mut rows, tr("Bytes in the last page"), format!("{last} ({})", if last == 0 { tr("the whole page") } else { tr("part of a page") }));
    row(&mut rows, tr("Pages of 512 bytes"), pages.to_string());
    row(&mut rows, tr("Relocations"), format!("{relocs} (table at offset {reloc_at})"));
    row(&mut rows, tr("Header size"), tf!("{} paragraphs ({} bytes)", header_paras, header_bytes));
    row(&mut rows, tr("Memory above the program"), tf!("at least {} paragraphs ({} bytes), at most {} paragraphs", min_extra, min_extra * 16, max_extra));
    row(&mut rows, tr("Stack SS:SP"), format!("{ss:04X}:{sp:04X}"));
    row(&mut rows, tr("Code start CS:IP"), format!("{cs:04X}:{ip:04X}"));
    row(&mut rows, tr("Checksum"), format!("0x{checksum:04X}"));
    row(&mut rows, tr("Overlay number"), format!("{overlay_number}{}", if overlay_number == 0 { format!(" ({})", tr("the main program")) } else { String::new() }));
    row(&mut rows, tr("Load image"), bytes_text(image));
    if end > c.len {
        row(&mut rows, tr("Problem"), tf!("The header says the program is {} bytes, but the file is {}: it is cut short.", end, c.len));
    } else if end < c.len && end > 0 && !new_at.is_some_and(|at| matches!(c.read(at, 2).as_slice(), b"PE" | b"NE" | b"LE" | b"LX")) {
        // (With a new header after the stub, the rest of the file is that program, not DOS overlay data.)
        let extra = c.len - end;
        // What starts the data, if it's a known thing.
        let start = c.read(end, 8);
        let what = match start.get(..4) {
            Some(b"PK\x03\x04") => format!(" ({})", tr("starts like a ZIP archive")),
            Some(b"Rar!") => format!(" ({})", tr("starts like a RAR archive")),
            Some(b"MSCF") => format!(" ({})", tr("starts like a cabinet archive")),
            _ if start.starts_with(b"BW") => format!(" ({})", tr("a DOS/4G bound program")),
            _ if start.starts_with(b"LE") || start.starts_with(b"LX") || start.starts_with(b"P3") || start.starts_with(b"MP") => format!(" ({})", tr("a program for a DOS extender")),
            _ => String::new(),
        };
        row(&mut rows, tr("Overlay data after the load image"), format!("{}{what}", bytes_text(extra)));
    }
    if let Some(at) = new_at {
        row(&mut rows, tr("New header at"), format!("0x{at:X}"));
        let stub = c.read(0x40, (at.min(0x400) as usize).saturating_sub(0x40));
        if let Some(message) = stub_message(&stub) {
            row(&mut rows, tr("DOS stub says"), message);
        }
    }
    sections.insert(0, section(tr("DOS header"), rows, Vec::new()));
    Some(Report { summary, sections, ..Report::default() })
}

/// The message a DOS stub prints ("This program cannot be run in DOS mode."): text ending in a dollar sign.
fn stub_message(stub: &[u8]) -> Option<String> {
    let end = stub.iter().position(|c| *c == b'$')?;
    let text = text_around(stub, end, 120);
    let text = text.split('$').next().unwrap_or_default().trim();
    // The "!" is the end of the INT 21h before it (CD 21), which is printable too.
    let text = if text.starts_with('!') && text[1..].starts_with(|c: char| c.is_ascii_uppercase()) { &text[1..] } else { text }.to_string();
    (text.len() >= 8).then_some(text)
}
