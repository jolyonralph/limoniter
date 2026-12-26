//! File properties for Amiga programs: AmigaDOS hunk files (`file_kinds_exe`). An executable, an object file or a
//! library of object files is told by its first long; the hunks are walked as LoadSeg walks them, counting what
//! each holds (relocations, symbols, debug information) without keeping it. What a cruncher made of it comes from
//! `amiga_crunch`, which also knows what it decrunches to.

use crate::file_kinds_exe::{Ctx, be32, bytes_text, listed, row, section, table};
use crate::i18n::{tf, tr};
use crate::image_meta::Report;

const UNIT: u32 = 0x3E7;
const NAME: u32 = 0x3E8;
const CODE: u32 = 0x3E9;
const DATA: u32 = 0x3EA;
const BSS: u32 = 0x3EB;
const RELOC32: u32 = 0x3EC;
const RELOC16: u32 = 0x3ED;
const RELOC8: u32 = 0x3EE;
const EXT: u32 = 0x3EF;
const SYMBOL: u32 = 0x3F0;
const DEBUG: u32 = 0x3F1;
const END: u32 = 0x3F2;
const HEADER: u32 = 0x3F3;
const OVERLAY: u32 = 0x3F5;
const DREL32: u32 = 0x3F7;
const DREL16: u32 = 0x3F8;
const DREL8: u32 = 0x3F9;
const LIB: u32 = 0x3FA;
const INDEX: u32 = 0x3FB;
const RELOC32SHORT: u32 = 0x3FC;
const RELRELOC32: u32 = 0x3FD;
const ABSRELOC16: u32 = 0x3FE;

/// The most of a file read to walk it.
const MOST_READ: usize = 16 << 20;

#[derive(Default)]
struct Hunk {
    kind: &'static str,
    /// Memory the hunk takes when loaded, in bytes, from the header (or the hunk, in an object file).
    size: u64,
    memory: &'static str,
    in_file: u64,
    /// Where its bytes are in the file (code and data hunks).
    data_at: usize,
    relocations: u64,
    symbols: u64,
}

pub(crate) fn read(c: &Ctx) -> Option<Report> {
    let first = be32(c.head, 0);
    if !matches!(first, HEADER | UNIT | LIB) || c.head.len() < 12 {
        return None;
    }
    let bytes = c.read(0, MOST_READ);
    let cut = (bytes.len() as u64) < c.len;
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut at = if first == HEADER { 4usize } else { 0 };
    if first == HEADER {
        // Resident library names (none in executables made now), then the table of sizes.
        loop {
            let n = be32(&bytes, at) as usize;
            at += 4;
            if n == 0 || at > bytes.len() {
                break;
            }
            at += n * 4;
        }
        let (count, low, high) = (be32(&bytes, at), be32(&bytes, at + 4), be32(&bytes, at + 8));
        at += 12;
        if count > 0xFFFF || high < low || high - low + 1 != count || at + count as usize * 4 > bytes.len() {
            return Some(Report { summary: vec![(tr("Format").into(), tr("Amiga executable (its header doesn't add up: damaged or cut short)").into())], ..Report::default() });
        }
        for _ in 0..count {
            let long = be32(&bytes, at);
            at += 4;
            let memory = match long >> 30 {
                0 => tr("any"),
                1 => tr("chip"),
                2 => tr("fast"),
                _ => {
                    at += 4;
                    tr("other")
                }
            };
            hunks.push(Hunk { size: u64::from(long & 0x3FFF_FFFF) * 4, memory, ..Hunk::default() });
        }
    }
    let from_header = !hunks.is_empty();
    let walk = walk(&bytes, at, &mut hunks, from_header);

    let kind = match first {
        HEADER if walk.overlay.is_some() => tr("Amiga executable with overlays"),
        HEADER => tr("Amiga executable"),
        UNIT => tr("Amiga object file"),
        _ => tr("Amiga object library"),
    };
    let resident = if first == HEADER { find_resident(&bytes, &hunks) } else { None };
    let kind = match resident.as_ref().map(|r| r.kind) {
        Some(Resident::Library) => tr("Amiga library"),
        Some(Resident::Device) => tr("Amiga device"),
        Some(Resident::Resource) => tr("Amiga resource"),
        _ => kind,
    };
    let mut summary = vec![(tr("Format").to_string(), format!("{kind} ({})", tr("AmigaDOS hunk file")))];
    let total: u64 = hunks.iter().map(|h| h.size).sum();
    if first == HEADER {
        row(&mut summary, tr("Hunks"), hunks.len().to_string());
        let mut memory = bytes_text(total);
        for (name, label) in [("chip", tr("chip")), ("fast", tr("fast"))] {
            let part: u64 = hunks.iter().filter(|h| h.memory == label || h.memory == name).map(|h| h.size).sum();
            if part > 0 {
                memory.push_str(&format!(", {label} {}", bytes_text(part)));
            }
        }
        row(&mut summary, tr("Memory needed"), memory);
    } else {
        row(&mut summary, tr("Units"), walk.units.to_string());
        row(&mut summary, tr("Hunks"), hunks.len().to_string());
        row(&mut summary, tr("Unit names"), listed(&walk.unit_names, 6));
        if first == UNIT || first == LIB {
            row(&mut summary, tr("External symbols"), tf!("{} defined, {} referred to", walk.defs, walk.refs));
        }
    }
    let relocations: u64 = hunks.iter().map(|h| h.relocations).sum();
    let symbols: u64 = hunks.iter().map(|h| h.symbols).sum();
    row(&mut summary, tr("Relocations"), relocations.to_string());
    row(&mut summary, tr("Symbols"), if symbols > 0 { symbols.to_string() } else { tr("none").to_string() });
    row(
        &mut summary,
        tr("Debug information"),
        if walk.debug.is_empty() { tr("none").to_string() } else { tf!("present ({})", walk.debug.join(", ")) },
    );
    if let Some(at) = walk.overlay {
        row(&mut summary, tr("Overlay"), tf!("Starts at offset {at}: {} of overlaid code the program loads as it runs", bytes_text(c.len - at as u64)));
    }
    if walk.needs_30 {
        row(&mut summary, tr("Needs"), tr("Kickstart 3.0 or later: it uses 16-bit relocations (HUNK_RELOC32SHORT)"));
    } else if walk.needs_20 {
        row(&mut summary, tr("Needs"), tr("Kickstart 2.0 or later: it uses 16-bit relocations (HUNK_DREL32)"));
    }
    if let Some(note) = &walk.problem {
        row(&mut summary, tr("Problem"), note.clone());
    } else if cut {
        row(&mut summary, tr("Read"), tr("Only the first 16 MB was read."));
    }
    if let Some(version) = version_string(&bytes) {
        row(&mut summary, tr("Version"), version);
    }
    if let Some(r) = &resident {
        row(&mut summary, tr("Module name"), r.name.clone());
        row(&mut summary, tr("Module version"), tf!("{} (priority {})", r.version, r.priority));
        row(&mut summary, tr("Module ID string"), r.id.clone());
        row(&mut summary, tr("Loaded"), r.how.clone());
        if let Some(n) = r.functions {
            row(&mut summary, tr("Functions"), tf!("{} ({} standard and {} of its own)", n, 4, n.saturating_sub(4)));
        }
    }
    let libraries = names_ending(&bytes, &[".library", ".device", ".resource"]);
    row(&mut summary, tr("Libraries and devices"), listed(&libraries, 12));

    let mut sections = Vec::new();
    // A program an Amiga cruncher made: what it was crunched with and what it unpacks to.
    if first == HEADER && bytes.len() <= crate::amiga_crunch::MOST && let Some(found) = crate::amiga_crunch::recognise(&bytes) {
        row(&mut summary, tr("Crunched with"), found.name.clone());
        if let Some(size) = found.size {
            row(&mut summary, tr("Unpacks to"), bytes_text(size as u64));
        }
        for info in crate::amiga_crunch::sections(&bytes) {
            sections.push(section(&info.title, info.rows, Vec::new()));
        }
    }
    if !hunks.is_empty() {
        let rows = hunks
            .iter()
            .enumerate()
            .map(|(i, h)| vec![i.to_string(), h.kind.to_string(), h.memory.to_string(), h.size.to_string(), h.in_file.to_string(), h.relocations.to_string(), h.symbols.to_string()])
            .collect();
        let columns = [tr("Hunk"), tr("Kind"), tr("Memory"), tr("Size in memory"), tr("Size in file"), tr("Relocations"), tr("Symbols")];
        sections.insert(0, section(tr("Hunks"), Vec::new(), vec![table(tr("Hunks"), &columns, rows)]));
    }
    Some(Report { summary, sections, ..Report::default() })
}

#[derive(Default)]
struct Walk {
    units: usize,
    unit_names: Vec<String>,
    defs: u64,
    refs: u64,
    debug: Vec<String>,
    overlay: Option<usize>,
    needs_20: bool,
    needs_30: bool,
    problem: Option<String>,
}

/// Walks the hunks from `at`, filling in what each holds. `fixed`: the header gave the hunks, so they're filled
/// in order; otherwise (an object file) each one found is added.
fn walk(b: &[u8], mut at: usize, hunks: &mut Vec<Hunk>, fixed: bool) -> Walk {
    let mut w = Walk::default();
    let mut next = 0usize;
    let mut current: Option<usize> = None;
    let mut seen = 0usize;
    while at + 4 <= b.len() {
        let id = be32(b, at) & 0x3FFF_FFFF;
        let here = at;
        at += 4;
        seen += 1;
        match id {
            CODE | DATA | BSS => {
                let n = u64::from(be32(b, at) & 0x3FFF_FFFF) * 4;
                at += 4;
                let kind = match id {
                    CODE => tr("code"),
                    DATA => tr("data"),
                    _ => tr("BSS"),
                };
                if !fixed {
                    hunks.push(Hunk { size: n, memory: tr("any"), ..Hunk::default() });
                }
                let Some(h) = hunks.get_mut(next) else {
                    w.problem = Some(tr("It has more hunks than its header says.").to_string());
                    return w;
                };
                h.kind = kind;
                if fixed {
                    h.size = h.size.max(n);
                }
                if id != BSS {
                    h.in_file = n;
                    h.data_at = at;
                    at += n as usize;
                }
                current = Some(next);
                next += 1;
            }
            RELOC32 | RELOC16 | RELOC8 | DREL16 | DREL8 | RELRELOC32 | ABSRELOC16 => loop {
                let n = be32(b, at) as usize;
                at += 4;
                if n == 0 || at > b.len() {
                    break;
                }
                at += 4 + n * 4;
                if let Some(h) = current.and_then(|i| hunks.get_mut(i)) {
                    h.relocations += n as u64;
                }
            },
            DREL32 | RELOC32SHORT => {
                if id == DREL32 {
                    w.needs_20 = true;
                } else {
                    w.needs_30 = true;
                }
                let begun = at;
                loop {
                    let n = crate::file_kinds_exe::be16(b, at) as usize;
                    at += 2;
                    if n == 0 || at > b.len() {
                        break;
                    }
                    at += 2 + n * 2;
                    if let Some(h) = current.and_then(|i| hunks.get_mut(i)) {
                        h.relocations += n as u64;
                    }
                }
                if !(at - begun).is_multiple_of(4) {
                    at += 2;
                }
            }
            SYMBOL => loop {
                let n = be32(b, at) & 0x00FF_FFFF;
                at += 4;
                if n == 0 || at > b.len() {
                    break;
                }
                at += n as usize * 4 + 4;
                if let Some(h) = current.and_then(|i| hunks.get_mut(i)) {
                    h.symbols += 1;
                }
            },
            DEBUG => {
                let n = be32(b, at) as usize;
                let tag = b.get(at + 8..at + 12).filter(|t| t.iter().all(|c| c.is_ascii_graphic())).map(|t| String::from_utf8_lossy(t).to_string());
                let tag = tag.unwrap_or_else(|| tr("unknown").to_string());
                if !w.debug.contains(&tag) {
                    w.debug.push(tag);
                }
                at += 4 + n * 4;
            }
            NAME | UNIT => {
                let n = (be32(b, at) & 0x00FF_FFFF) as usize;
                if id == UNIT {
                    w.units += 1;
                    if let Some(name) = b.get(at + 4..at + 4 + n * 4) {
                        w.unit_names.push(String::from_utf8_lossy(name).trim_end_matches('\0').to_string());
                    }
                }
                at += 4 + n * 4;
            }
            EXT => loop {
                let long = be32(b, at);
                at += 4;
                if long == 0 || at > b.len() {
                    break;
                }
                let (ty, n) = (long >> 24, (long & 0x00FF_FFFF) as usize);
                at += n * 4;
                if ty < 0x80 {
                    at += 4;
                    w.defs += 1;
                } else {
                    if ty == 0x82 {
                        at += 4;
                    }
                    let refs = be32(b, at) as usize;
                    at += 4 + refs * 4;
                    w.refs += 1;
                }
            },
            END => current = None,
            LIB => at += 4,
            INDEX => at += 4 + be32(b, at) as usize * 4,
            OVERLAY => {
                w.overlay = Some(here);
                return w;
            }
            _ => {
                if seen == 1 || b.len() - here > 8 {
                    w.problem = Some(tf!("A hunk of an unknown kind ({}) at offset {}.", format!("0x{id:X}"), here));
                }
                return w;
            }
        }
    }
    w
}

/// The `$VER:` string a program keeps for the Version command: "Name 1.2 (3.4.93)".
fn version_string(b: &[u8]) -> Option<String> {
    let at = crate::file_kinds_exe::find(b, b"$VER:")?;
    let text: String = b[at + 5..].iter().take(120).take_while(|c| **c != 0 && **c != b'\n' && **c != b'\r').filter(|c| **c >= 0x20 && **c != 0x7F).map(|c| *c as char).collect();
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// The names in the bytes that end in one of `suffixes`: "dos.library", "trackdisk.device".
fn names_ending(b: &[u8], suffixes: &[&str]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let word = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.');
    for (i, _) in b.iter().enumerate().filter(|(_, c)| **c == b'.') {
        for suffix in suffixes {
            let s = suffix.as_bytes();
            if !b[i..].starts_with(s) || b.get(i + s.len()).is_some_and(|c| word(*c)) {
                continue;
            }
            let mut start = i;
            while start > 0 && i - start < 40 && word(b[start - 1]) {
                start -= 1;
            }
            if start < i && b[start].is_ascii_alphabetic() {
                let name = String::from_utf8_lossy(&b[start..i + s.len()]).to_string();
                if !found.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
                    found.push(name);
                }
            }
        }
        if found.len() >= 60 {
            break;
        }
    }
    found.sort_by_key(|n| n.to_lowercase());
    found
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Resident {
    Library,
    Device,
    Resource,
    Other,
}

/// A library, device or resource's own description (its Resident structure, found by the $4AFC mark).
struct Found {
    kind: Resident,
    name: String,
    id: String,
    version: u8,
    priority: i8,
    how: String,
    /// The functions in its table, as far as it says (an auto-initialised library or device).
    functions: Option<usize>,
}

/// Looks for a Resident structure in the code and data hunks: the word $4AFC followed by a long that points back at
/// it (`rt_MatchTag`), as the system looks for them. Pointers in the file are offsets in the same hunk.
fn find_resident(b: &[u8], hunks: &[Hunk]) -> Option<Found> {
    hunks.iter().filter(|h| h.data_at > 0 && h.in_file >= 26).find_map(|h| {
        let end = (h.data_at + h.in_file as usize).min(b.len());
        let data = b.get(h.data_at..end)?;
        let at = (0..data.len().saturating_sub(26)).step_by(2).find(|&i| crate::file_kinds_exe::be16(data, i) == 0x4AFC && be32(data, i + 2) as usize == i)?;
        let text = |ptr: u32| -> String {
            let p = ptr as usize;
            let s = data.get(p..).unwrap_or_default();
            let n = s.iter().take(120).take_while(|c| **c != 0).count();
            s[..n].iter().filter(|c| **c >= 0x20 && **c != 0x7F).map(|c| *c as char).collect::<String>().trim().to_string()
        };
        let (flags, version, ty, pri) = (data[at + 10], data[at + 11], data[at + 12], data[at + 13] as i8);
        let init = be32(data, at + 22) as usize;
        let mut how = Vec::new();
        for (bit, label) in [(0x80u8, tr("initialised from a table (auto-init)")), (0x01, tr("at cold start")), (0x04, tr("after DOS starts")), (0x02, tr("single-task"))] {
            if flags & bit != 0 {
                how.push(label);
            }
        }
        // An auto-init table: data size, function table, data table, init routine. The functions are long addresses,
        // or (when the table starts with -1) words relative to the table, ending in -1.
        let functions = (flags & 0x80 != 0 && init + 16 <= data.len()).then(|| be32(data, init + 4) as usize).and_then(|table| {
            if be32(data, table) == 0xFFFF_FFFF {
                (0..2000).position(|i| crate::file_kinds_exe::be16(data, table + 4 + i * 2) == 0xFFFF)
            } else {
                (0..2000).position(|i| be32(data, table + i * 4) == 0xFFFF_FFFF)
            }
        });
        Some(Found {
            kind: match ty {
                9 => Resident::Library,
                3 => Resident::Device,
                8 => Resident::Resource,
                _ => Resident::Other,
            },
            name: text(be32(data, at + 14)),
            id: text(be32(data, at + 18)),
            version,
            priority: pri,
            how: how.join(", "),
            functions,
        })
    })
}
