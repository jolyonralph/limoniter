//! File properties for the executables a DOS stub leads to (`file_kinds_exe_dos`): NE (Windows 3.x and OS/2 1.x),
//! PE (Windows 95 on, 32 and 64 bit, .NET), and LE and LX (DOS extenders, OS/2 2 and later, VxDs). Only the
//! headers, the tables they point to and, for a PE, its resources' version entry are read.

use crate::file_kinds_exe::{Ctx, be32, bytes_text, hex_run, le16, le32, le64, listed, row, section, table};
use crate::i18n::{tf, tr};
use crate::image_meta::{Report, Section};

pub(crate) fn read(c: &Ctx, at: u64, scan: &[u8]) -> Option<Report> {
    let head = c.read(at, 0x400);
    match head.get(..4)? {
        [b'P', b'E', 0, 0] => pe(c, at, &head, scan),
        [b'N', b'E', ..] => ne(c, at, &head),
        [b'L', b'E', ..] | [b'L', b'X', ..] => le(c, at, &head),
        [b'B', b'W', ..] => Some(Report { summary: vec![(tr("Format").to_string(), tr("DOS/4G bound program (a DOS extender with its program joined on)").to_string())], ..Report::default() }),
        _ => None,
    }
}

/// A text of seconds since 1970 as a UTC date and time.
fn stamp(seconds: u32) -> String {
    if seconds == 0 {
        return tr("not set").to_string();
    }
    chrono::DateTime::from_timestamp(i64::from(seconds), 0).map_or_else(|| seconds.to_string(), |t| t.format("%d/%m/%Y %H:%M:%S UTC").to_string())
}

// ---------------------------------------------------------------------------------------------------------
// NE

fn ne(c: &Ctx, at: u64, h: &[u8]) -> Option<Report> {
    let flags = le16(h, 0x0C);
    let target = match h.get(0x36).copied().unwrap_or(0) {
        1 => tr("OS/2 1.x"),
        2 => tr("Windows"),
        3 => tr("European MS-DOS 4.x"),
        4 => tr("Windows 386"),
        5 => tr("Borland Operating System Services"),
        _ => tr("unknown"),
    };
    let library = flags & 0x8000 != 0;
    let kind = if library { tr("library (DLL)") } else { tr("program") };
    let (segments, modrefs) = (usize::from(le16(h, 0x1C)), usize::from(le16(h, 0x1E)));
    let (segtab, restab, modtab, imptab) = (u64::from(le16(h, 0x22)), u64::from(le16(h, 0x24)), u64::from(le16(h, 0x28)), u64::from(le16(h, 0x2A)));
    let shift = le16(h, 0x32).min(15);
    let (nonres_at, nonres_len) = (u64::from(le32(h, 0x2C)), usize::from(le16(h, 0x20)));
    let win = le16(h, 0x3E);

    let first_name = |bytes: &[u8]| -> String {
        let n = usize::from(bytes.first().copied().unwrap_or(0));
        String::from_utf8_lossy(bytes.get(1..1 + n).unwrap_or(&[])).to_string()
    };
    let resident = c.read(at + restab, 512);
    let module = first_name(&resident);
    let nonresident = c.read(nonres_at, nonres_len.min(4096));
    let description = first_name(&nonresident);
    // Names exported: the resident and non-resident tables list one name for each, led by the module's own.
    let count_names = |bytes: &[u8]| -> usize {
        let (mut i, mut n) = (0usize, 0usize);
        while let Some(len) = bytes.get(i).map(|l| usize::from(*l)).filter(|l| *l > 0) {
            i += len + 3;
            n += 1;
        }
        n
    };
    let exports = count_names(&c.read(at + restab, 16384)).saturating_sub(1) + count_names(&nonresident).saturating_sub(1);

    let imports: Vec<String> = {
        let offsets = c.read(at + modtab, modrefs * 2);
        let names = c.read(at + imptab, 8192);
        (0..modrefs.min(offsets.len() / 2))
            .map(|i| {
                let o = usize::from(le16(&offsets, i * 2));
                let n = usize::from(names.get(o).copied().unwrap_or(0));
                String::from_utf8_lossy(names.get(o + 1..o + 1 + n).unwrap_or(&[])).to_string()
            })
            .collect()
    };

    let mut summary = vec![(tr("Format").to_string(), tf!("{} {} (NE, a 16-bit New Executable)", target, kind))];
    row(&mut summary, tr("File size"), bytes_text(c.len));
    row(&mut summary, tr("Module name"), module);
    row(&mut summary, tr("Description"), description);
    if target == tr("Windows") || target == tr("Windows 386") {
        row(&mut summary, tr("Expected Windows version"), format!("{}.{:02}", win >> 8, win & 0xFF));
    }
    let api = match (flags >> 8) & 7 {
        1 => tr("full screen: doesn't know the windowing API"),
        2 => tr("can run in a window: compatible with the windowing API"),
        3 => tr("uses the windowing API"),
        _ => "",
    };
    row(&mut summary, tr("Windowing"), api);
    row(&mut summary, tr("Linker version"), format!("{}.{}", h[2], h[3]));
    row(&mut summary, tr("Start (CS:IP)"), format!("segment {}, offset 0x{:04X}", le32(h, 0x14) >> 16, le32(h, 0x14) & 0xFFFF));
    row(&mut summary, tr("Heap and stack"), format!("{} / {} bytes", le16(h, 0x10), le16(h, 0x12)));
    row(&mut summary, tr("Segments"), segments.to_string());
    row(&mut summary, tr("Exported names"), exports.to_string());
    row(&mut summary, tr("Imports"), listed(&imports, 16));

    let raw = c.read(at + segtab, segments * 8);
    let rows: Vec<Vec<String>> = (0..segments.min(raw.len() / 8))
        .map(|i| {
            let e = &raw[i * 8..];
            let (sector, length, f, alloc) = (u64::from(le16(e, 0)), le16(e, 2), le16(e, 4), le16(e, 6));
            let mut how = Vec::new();
            for (bit, text) in [(0x10, tr("movable")), (0x40, tr("preloaded")), (0x1000, tr("discardable")), (0x20, tr("shared")), (0x100, tr("has relocations"))] {
                if f & bit != 0 {
                    how.push(text);
                }
            }
            vec![
                (i + 1).to_string(),
                if f & 1 != 0 { tr("data") } else { tr("code") }.to_string(),
                (sector << shift).to_string(),
                if length == 0 && sector != 0 { "65536".to_string() } else { length.to_string() },
                if alloc == 0 { "65536".to_string() } else { alloc.to_string() },
                how.join(", "),
            ]
        })
        .collect();
    let mut sections = Vec::new();
    if !rows.is_empty() {
        let columns = [tr("Segment"), tr("Kind"), tr("File offset"), tr("Length"), tr("Allocated"), tr("Attributes")];
        sections.push(section(tr("Segments"), Vec::new(), vec![table(tr("Segments"), &columns, rows)]));
    }
    Some(Report { summary, sections, ..Report::default() })
}

// ---------------------------------------------------------------------------------------------------------
// PE

struct Sect {
    name: String,
    vsize: u32,
    rva: u32,
    raw_size: u32,
    raw_at: u32,
    flags: u32,
}

/// Where in the file a relative address is, by the sections.
fn rva_to_offset(sections: &[Sect], rva: u32) -> Option<u64> {
    sections.iter().find(|s| rva >= s.rva && rva < s.rva + s.vsize.max(s.raw_size)).filter(|s| rva - s.rva < s.raw_size).map(|s| u64::from(s.raw_at) + u64::from(rva - s.rva))
}

fn machine_name(m: u16) -> String {
    match m {
        0x014C => "x86 (Intel 386)",
        0x8664 => "x64 (AMD64)",
        0x01C0 => "ARM",
        0x01C4 => "ARM (Thumb-2)",
        0xAA64 => "ARM64",
        0x0200 => "Itanium",
        0x5032 => "RISC-V 32-bit",
        0x5064 => "RISC-V 64-bit",
        0x0EBC => "EFI byte code",
        0x0166 => "MIPS (R4000)",
        0x01F0 => "PowerPC",
        0x01F1 => "PowerPC (floating point)",
        0x0184 => "Alpha",
        0x01A2 | 0x01A6 => "Hitachi SuperH",
        0x6232 => "LoongArch 32-bit",
        0x6264 => "LoongArch 64-bit",
        _ => return format!("0x{m:04X}"),
    }
    .to_string()
}

fn subsystem_name(s: u16) -> String {
    match s {
        1 => tr("Native (a driver or system program)"),
        2 => tr("Windows graphical"),
        3 => tr("Windows console"),
        5 => tr("OS/2 console"),
        7 => tr("POSIX console"),
        8 => tr("Windows 9x native"),
        9 => tr("Windows CE graphical"),
        10 => tr("EFI application"),
        11 => tr("EFI boot service driver"),
        12 => tr("EFI runtime driver"),
        13 => tr("EFI ROM image"),
        14 => tr("Xbox"),
        16 => tr("Windows boot application"),
        _ => return tf!("unknown ({})", s),
    }
    .to_string()
}

fn section_flags(f: u32) -> String {
    let mut parts = Vec::new();
    for (bit, text) in [
        (0x20, tr("code")),
        (0x40, tr("initialised data")),
        (0x80, tr("uninitialised data")),
        (0x4000_0000, tr("readable")),
        (0x8000_0000, tr("writable")),
        (0x2000_0000, tr("executable")),
        (0x0200_0000, tr("discardable")),
        (0x1000_0000, tr("shared")),
    ] {
        if f & bit != 0 {
            parts.push(text);
        }
    }
    parts.join(", ")
}

/// A packer or protector a section name gives away.
fn packer_by_sections(sections: &[Sect]) -> Option<&'static str> {
    const KNOWN: [(&str, &str); 12] = [
        ("UPX0", "UPX"),
        ("UPX1", "UPX"),
        (".aspack", "ASPack"),
        (".adata", "ASPack"),
        (".MPRESS1", "MPRESS"),
        (".petite", "Petite"),
        (".vmp0", "VMProtect"),
        (".themida", "Themida"),
        (".enigma1", "Enigma Protector"),
        (".nsp0", "NsPack"),
        ("PEC2", "PECompact"),
        (".pec", "PECompact"),
    ];
    sections.iter().find_map(|s| KNOWN.iter().find(|(n, _)| s.name == *n).map(|(_, p)| *p))
}

fn pe(c: &Ctx, at: u64, h: &[u8], scan: &[u8]) -> Option<Report> {
    let (machine, count, stamp_value, characteristics) = (le16(h, 4), usize::from(le16(h, 6)), le32(h, 8), le16(h, 22));
    let optional_size = usize::from(le16(h, 20));
    let o = 24;
    let magic = le16(h, o);
    let plus = match magic {
        0x10B => false,
        0x20B => true,
        _ => return Some(Report { summary: vec![(tr("Format").to_string(), tr("Windows executable (PE) with an optional header Limoniter doesn't know").to_string())], ..Report::default() }),
    };
    let (entry, image_size, header_size) = (le32(h, o + 16), le32(h, o + 56), le32(h, o + 60));
    let base = if plus { le64(h, o + 24) } else { u64::from(le32(h, o + 28)) };
    let (subsystem, dll_flags) = (le16(h, o + 68), le16(h, o + 70));
    let dd_at = o + if plus { 112 } else { 96 };
    let dd_count = le32(h, dd_at - 4) as usize;
    let dir = |i: usize| -> (u32, u32) { if i < dd_count && i < 16 && optional_size >= dd_at - o + (i + 1) * 8 { (le32(h, dd_at + i * 8), le32(h, dd_at + i * 8 + 4)) } else { (0, 0) } };
    let (os_major, os_minor, sub_major, sub_minor) = (le16(h, o + 40), le16(h, o + 42), le16(h, o + 48), le16(h, o + 50));

    // The section table follows the optional header.
    let table_at = at + (o + optional_size) as u64;
    let raw = c.read(table_at, count.min(96) * 40);
    let sections: Vec<Sect> = raw
        .as_chunks::<40>()
        .0
        .iter()
        .map(|e| Sect {
            name: String::from_utf8_lossy(&e[..8]).trim_end_matches('\0').to_string(),
            vsize: le32(e, 8),
            rva: le32(e, 12),
            raw_size: le32(e, 16),
            raw_at: le32(e, 20),
            flags: le32(e, 36),
        })
        .collect();

    let (clr_rva, _) = dir(14);
    let is_dll = characteristics & 0x2000 != 0;
    let what = if is_dll {
        tr("library (DLL)")
    } else if subsystem == 1 {
        tr("driver or system program")
    } else if matches!(subsystem, 10..=13) {
        tr("EFI program")
    } else {
        tr("program")
    };
    let bits = if plus { "64-bit" } else { "32-bit" };
    let mut summary = vec![(tr("Format").to_string(), tf!("Windows {} {} (PE, {})", bits, what, machine_name(machine)))];
    row(&mut summary, tr("File size"), bytes_text(c.len));
    row(&mut summary, tr("Subsystem"), subsystem_name(subsystem));
    row(&mut summary, tr("Compiled"), stamp(stamp_value));
    row(&mut summary, tr("Linker version"), format!("{}.{}", h[o + 2], h[o + 3]));
    row(&mut summary, tr("Entry point"), format!("0x{entry:X} ({})", rva_to_offset(&sections, entry).map_or_else(|| tr("not in the file").to_string(), |f| tf!("offset {} in the file", f))));
    row(&mut summary, tr("Image base"), format!("0x{base:X}"));
    row(&mut summary, tr("Needs Windows"), format!("{sub_major}.{sub_minor} ({})", tf!("system version {}.{}", os_major, os_minor)));
    let mut notes = Vec::new();
    for (bit, text) in [(0x0020u16, tr("handles addresses above 2 GB")), (0x0100, tr("32-bit machine")), (0x0001, tr("no base relocations"))] {
        if characteristics & bit != 0 {
            notes.push(text);
        }
    }
    for (bit, text) in [(0x0040u16, tr("can be moved in memory (ASLR)")), (0x0100, tr("data execution prevention (NX)")), (0x4000, tr("control flow guard")), (0x8000, tr("terminal server aware"))] {
        if dll_flags & bit != 0 {
            notes.push(text);
        }
    }
    row(&mut summary, tr("Flags"), notes.join(", "));

    // Imports, delay imports and exports.
    let read_rva = |rva: u32, n: usize| rva_to_offset(&sections, rva).map(|f| c.read(f, n)).unwrap_or_default();
    let cstring = |rva: u32| -> String {
        let b = read_rva(rva, 128);
        String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]).to_string()
    };
    let (imp_rva, imp_size) = dir(1);
    let mut imports: Vec<String> = Vec::new();
    if imp_rva != 0 {
        let table = read_rva(imp_rva, (imp_size as usize).clamp(20, 20 * 300));
        for e in table.as_chunks::<20>().0.iter().take_while(|e| le32(*e, 12) != 0) {
            imports.push(cstring(le32(e, 12)));
        }
    }
    let (delay_rva, _) = dir(13);
    let mut delayed: Vec<String> = Vec::new();
    if delay_rva != 0 {
        let table = read_rva(delay_rva, 32 * 100);
        for e in table.as_chunks::<32>().0.iter().take_while(|e| le32(*e, 4) != 0) {
            // Attribute bit 0 says the fields are relative addresses (all modern linkers).
            if le32(e, 0) & 1 != 0 {
                delayed.push(cstring(le32(e, 4)));
            }
        }
    }
    let (exp_rva, exp_size) = dir(0);
    let mut export_rows = Vec::new();
    if exp_rva != 0 && exp_size >= 40 {
        let e = read_rva(exp_rva, 40);
        let (functions, names) = (le32(&e, 20), le32(&e, 24));
        let dll = cstring(le32(&e, 12));
        row(&mut export_rows, tr("Library name"), dll);
        row(&mut export_rows, tr("Exported functions"), functions.to_string());
        row(&mut export_rows, tr("Of them by name"), names.to_string());
    }
    row(&mut summary, tr("Imports"), if imports.is_empty() { String::new() } else { format!("{}: {}", imports.len(), listed(&imports, 14)) });
    row(&mut summary, tr("Delay-loaded imports"), listed(&delayed, 10));
    if !export_rows.is_empty() {
        row(&mut summary, tr("Exports"), export_rows.iter().find(|(l, _)| l == tr("Exported functions")).map(|(_, v)| v.clone()).unwrap_or_default());
    }

    // .NET: a CLR header, and the runtime named at the start of its metadata.
    let mut dotnet_rows = Vec::new();
    if clr_rva != 0 {
        let clr = read_rva(clr_rva, 72);
        let meta = le32(&clr, 8);
        let mut runtime = String::new();
        if meta != 0 {
            let m = read_rva(meta, 64);
            if be32(&m, 0) == 0x4253_4A42 {
                let n = (le32(&m, 12) as usize).min(48);
                runtime = String::from_utf8_lossy(m.get(16..16 + n).unwrap_or(&[])).trim_end_matches('\0').to_string();
            }
        }
        row(&mut dotnet_rows, tr("Runtime version"), runtime.clone());
        row(&mut dotnet_rows, tr("CLR header version"), format!("{}.{}", le16(&clr, 4), le16(&clr, 6)));
        let f = le32(&clr, 16);
        let mut parts = Vec::new();
        for (bit, text) in [(1u32, tr("only managed code (IL)")), (2, tr("needs 32-bit")), (8, tr("strong-name signed")), (0x2_0000, tr("prefers 32-bit"))] {
            if f & bit != 0 {
                parts.push(text);
            }
        }
        row(&mut dotnet_rows, tr("Flags"), parts.join(", "));
        row(&mut summary, tr(".NET"), if runtime.is_empty() { tr("yes").to_string() } else { runtime });
    }

    // The signature table is addressed by file offset, not by a relative address.
    let (sig_at, sig_size) = dir(4);
    if sig_at != 0 && sig_size != 0 {
        row(&mut summary, tr("Digital signature"), tf!("present, {} bytes (not checked)", sig_size));
    } else {
        row(&mut summary, tr("Digital signature"), tr("none"));
    }

    // Where the debugging information says its symbols file is.
    let (dbg_rva, dbg_size) = dir(6);
    if dbg_rva != 0 {
        for e in read_rva(dbg_rva, (dbg_size as usize).min(28 * 8)).as_chunks::<28>().0.iter() {
            if le32(e, 12) & 0xFFFF == 2 && le32(e, 20) > 0 {
                let rec = c.read(u64::from(le32(e, 24)), 24 + 260);
                if rec.starts_with(b"RSDS") {
                    let path = &rec[24..];
                    row(&mut summary, tr("Symbols file (PDB)"), String::from_utf8_lossy(&path[..path.iter().position(|c| *c == 0).unwrap_or(path.len())]).to_string());
                    break;
                }
            }
        }
    }

    // What is in the file after the last section's data (a signature, a self-extractor's archive, an installer).
    let last = sections.iter().map(|s| u64::from(s.raw_at) + u64::from(s.raw_size)).max().unwrap_or(0);
    let mut overlay_rows = Vec::new();
    if last > 0 && last < c.len {
        let start = c.read(last, 8);
        let kind = match start.get(..4) {
            Some(b"PK\x03\x04") => tr("starts like a ZIP archive (a self-extracting program)"),
            Some([b'7', b'z', 0xBC, 0xAF]) => tr("starts like a 7-Zip archive"),
            Some(b"Rar!") => tr("starts like a RAR archive"),
            Some(b"MSCF") => tr("starts like a cabinet archive"),
            _ => "",
        };
        row(&mut overlay_rows, tr("Data after the last section"), format!("{} from offset {last}{}", bytes_text(c.len - last), if kind.is_empty() { String::new() } else { format!(": {kind}") }));
        if sig_at != 0 {
            row(&mut overlay_rows, tr("Of which the signature"), bytes_text(u64::from(sig_size)));
        }
    }
    if let Some(p) = packer_by_sections(&sections) {
        row(&mut summary, tr("Packed with"), tf!("{} (by its section names)", p));
    }
    if packer_by_sections(&sections).is_none() && crate::file_kinds_exe::find(&scan[..scan.len().min(0x1000)], b"UPX!").is_some() {
        row(&mut summary, tr("Packed with"), "UPX");
    }

    // The version resource.
    let mut version_rows = Vec::new();
    let (res_rva, res_size) = dir(2);
    if res_rva != 0
        && let Some(data) = version_data(c, &sections, res_rva, res_size)
    {
        version_rows = parse_version(&data);
        for key in ["FileDescription", "ProductName", "CompanyName", "FileVersion", "LegalCopyright", "OriginalFilename"] {
            if let Some((_, v)) = version_rows.iter().find(|(k, _)| k == key) {
                row(&mut summary, key_label(key), v.clone());
            }
        }
    }

    let mut out: Vec<Section> = Vec::new();
    let rows: Vec<Vec<String>> = sections.iter().map(|s| vec![s.name.clone(), s.vsize.to_string(), format!("0x{:X}", s.rva), s.raw_size.to_string(), format!("0x{:X}", s.raw_at), section_flags(s.flags)]).collect();
    let columns = [tr("Name"), tr("Size in memory"), tr("Address"), tr("Size in file"), tr("File offset"), tr("Characteristics")];
    out.push(section(tr("Sections"), Vec::new(), vec![table(tr("Sections"), &columns, rows)]));
    if !version_rows.is_empty() {
        out.push(section(tr("Version information"), version_rows, Vec::new()));
    }
    if !imports.is_empty() {
        out.push(section(tr("Imported libraries"), imports.iter().map(|n| (String::new(), n.clone())).collect(), Vec::new()));
    }
    if !export_rows.is_empty() {
        out.push(section(tr("Exports"), export_rows, Vec::new()));
    }
    if !dotnet_rows.is_empty() {
        out.push(section(tr(".NET"), dotnet_rows, Vec::new()));
    }
    let mut hdr = Vec::new();
    row(&mut hdr, tr("Machine"), machine_name(machine));
    row(&mut hdr, tr("Sections"), count.to_string());
    row(&mut hdr, tr("Size of the image in memory"), bytes_text(u64::from(image_size)));
    row(&mut hdr, tr("Size of the headers"), bytes_text(u64::from(header_size)));
    row(&mut hdr, tr("Checksum"), format!("0x{:X}", le32(h, o + 64)));
    row(&mut hdr, tr("Data directories"), dd_count.to_string());
    out.push(section(tr("PE header"), hdr, Vec::new()));
    if !overlay_rows.is_empty() {
        out.push(section(tr("After the sections"), overlay_rows, Vec::new()));
    }
    Some(Report { summary, sections: out, ..Report::default() })
}

fn key_label(key: &str) -> &'static str {
    match key {
        "FileDescription" => tr("Description"),
        "ProductName" => tr("Product"),
        "CompanyName" => tr("Company"),
        "FileVersion" => tr("File version"),
        "LegalCopyright" => tr("Copyright"),
        _ => tr("Original file name"),
    }
}

/// The bytes of the version resource (type 16): read through the resource directory, a level at a time.
fn version_data(c: &Ctx, sections: &[Sect], rva: u32, size: u32) -> Option<Vec<u8>> {
    let base = rva_to_offset(sections, rva)?;
    let _ = size;
    // Entries of a directory at `at` (relative to the resource start): (id or name offset, target, is a directory).
    let entries = |at: u32| -> Vec<(u32, u32, bool)> {
        let d = c.read(base + u64::from(at), 16);
        let n = (usize::from(le16(&d, 12)) + usize::from(le16(&d, 14))).min(64);
        let e = c.read(base + u64::from(at) + 16, n * 8);
        e.as_chunks::<8>().0.iter().map(|e| (le32(e, 0), le32(e, 4) & 0x7FFF_FFFF, le32(e, 4) & 0x8000_0000 != 0)).collect()
    };
    let (_, kind_dir, _) = entries(0).into_iter().find(|(id, _, dir)| *id == 16 && *dir)?;
    let (_, name_dir, is_dir) = entries(kind_dir).into_iter().next()?;
    if !is_dir {
        return None;
    }
    let (_, leaf, is_dir) = entries(name_dir).into_iter().next()?;
    if is_dir {
        return None;
    }
    let entry = c.read(base + u64::from(leaf), 16);
    let (data_rva, data_size) = (le32(&entry, 0), le32(&entry, 4) as usize);
    if data_size == 0 || data_size > 256 * 1024 {
        return None;
    }
    rva_to_offset(sections, data_rva).map(|f| c.read(f, data_size.min(1 << 20)))
}

/// The strings of a VS_VERSIONINFO block, with the fixed file version first: ("FileVersion", "1.2.3.4").
fn parse_version(b: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    // Each block: length, value length, type, then its key in UTF-16, padded to four, the value, padded, children.
    let key_of = |at: usize| -> (String, usize) {
        let mut chars = Vec::new();
        let mut i = at;
        while i + 2 <= b.len() {
            let w = le16(b, i);
            i += 2;
            if w == 0 {
                break;
            }
            chars.push(w);
        }
        (String::from_utf16_lossy(&chars), i)
    };
    let pad = |n: usize| (n + 3) & !3;
    let (root_len, value_len) = (usize::from(le16(b, 0)).min(b.len()), usize::from(le16(b, 2)));
    let (_, key_end) = key_of(6);
    let mut at = pad(key_end);
    if value_len >= 52 && le32(b, at) == 0xFEEF_04BD {
        let v = |o: usize| le32(b, at + o);
        let (fv, pv) = (|ms: u32, ls: u32| format!("{}.{}.{}.{}", ms >> 16, ms & 0xFFFF, ls >> 16, ls & 0xFFFF), 0);
        let _ = pv;
        out.push((tr("Fixed file version").to_string(), fv(v(8), v(12))));
        out.push((tr("Fixed product version").to_string(), fv(v(16), v(20))));
    }
    at = pad(at + value_len);
    // StringFileInfo holds tables (a language each) of strings.
    while at + 6 <= root_len {
        let len = usize::from(le16(b, at));
        if len < 6 {
            break;
        }
        let end = (at + len).min(b.len());
        let (name, after) = key_of(at + 6);
        if name == "StringFileInfo" {
            let table_at = pad(after);
            if table_at + 6 <= end {
                let table_len = usize::from(le16(b, table_at)).max(6);
                let table_end = (table_at + table_len).min(end);
                let (_, mut s) = key_of(table_at + 6);
                s = pad(s);
                while s + 6 <= table_end {
                    let (slen, vlen) = (usize::from(le16(b, s)), usize::from(le16(b, s + 2)));
                    if slen < 6 {
                        break;
                    }
                    let (k, k_end) = key_of(s + 6);
                    let value_at = pad(k_end);
                    let words: Vec<u16> = (0..vlen).map(|i| le16(b, value_at + i * 2)).take_while(|w| *w != 0).collect();
                    if !k.is_empty() && !words.is_empty() {
                        out.push((k, String::from_utf16_lossy(&words)));
                    }
                    s = pad(s + slen);
                }
                // One language's strings are enough.
            }
        }
        at = pad(at + len);
    }
    out
}

// ---------------------------------------------------------------------------------------------------------
// LE and LX

fn le(c: &Ctx, at: u64, h: &[u8]) -> Option<Report> {
    let lx = h.get(1) == Some(&b'X');
    let cpu = match le16(h, 8) {
        1 => "Intel 80286",
        2 => "Intel 80386",
        3 => "Intel 80486",
        4 => "Intel Pentium",
        _ => "?",
    };
    let os = match le16(h, 10) {
        1 => tr("OS/2"),
        2 => tr("Windows"),
        3 => tr("DOS 4.x"),
        4 => tr("Windows 386"),
        _ => tr("unknown"),
    };
    let flags = le32(h, 0x10);
    let module_type = match flags & 0x38000 {
        0x00000 => tr("program"),
        0x08000 => tr("library"),
        0x20000 => tr("protected-mode program"),
        0x28000 => tr("protected-mode library"),
        0x30000 => tr("physical device driver"),
        0x38000 => tr("virtual device driver (VxD)"),
        _ => tr("module"),
    };
    let (pages, objects, object_at) = (le32(h, 0x14), le32(h, 0x44) as usize, u64::from(le32(h, 0x40)));
    let mut summary = vec![(tr("Format").to_string(), tf!("{} for {}, {} ({})", module_type, os, cpu, if lx { "LX" } else { "LE" }))];
    row(&mut summary, tr("File size"), bytes_text(c.len));
    row(&mut summary, tr("Objects"), objects.to_string());
    row(&mut summary, tr("Pages"), format!("{pages} ({} {})", le32(h, 0x28), tr("bytes each")));
    row(&mut summary, tr("Start"), format!("object {}, offset 0x{:X}", le32(h, 0x18), le32(h, 0x1C)));
    row(&mut summary, tr("Stack"), format!("object {}, offset 0x{:X}", le32(h, 0x20), le32(h, 0x24)));
    row(&mut summary, tr("Module version"), le32(h, 0x0C).to_string());
    // The module's own name is the first entry of the resident names table.
    let names = c.read(at + u64::from(le32(h, 0x58)), 64);
    let n = usize::from(names.first().copied().unwrap_or(0));
    row(&mut summary, tr("Module name"), String::from_utf8_lossy(names.get(1..1 + n).unwrap_or(&[])).to_string());
    let imports = le32(h, 0x6C);
    row(&mut summary, tr("Imported modules"), imports.to_string());
    let raw = c.read(at + object_at, objects.min(64) * 24);
    let rows: Vec<Vec<String>> = raw
        .as_chunks::<24>()
        .0
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let f = le32(e, 8);
            let mut how = Vec::new();
            for (bit, text) in [(1, tr("readable")), (2, tr("writable")), (4, tr("executable")), (0x2000, tr("32-bit")), (0x10, tr("resource"))] {
                if f & bit != 0 {
                    how.push(text);
                }
            }
            vec![(i + 1).to_string(), le32(e, 0).to_string(), format!("0x{:X}", le32(e, 4)), le32(e, 16).to_string(), how.join(", ")]
        })
        .collect();
    let mut sections = Vec::new();
    if !rows.is_empty() {
        let columns = [tr("Object"), tr("Size in memory"), tr("Base address"), tr("Pages"), tr("Attributes")];
        sections.push(section(tr("Objects"), Vec::new(), vec![table(tr("Objects"), &columns, rows)]));
    }
    let _ = hex_run;
    Some(Report { summary, sections, ..Report::default() })
}
