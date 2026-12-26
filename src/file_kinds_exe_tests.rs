//! Tests for `file_kinds_exe`: small programs of each kind built here, and (ignored) real ones you point at.

use super::*;

fn value<'a>(report: &'a Report, label: &str) -> &'a str {
    report.summary.iter().find(|(l, _)| l == label).map(|(_, v)| v.as_str()).unwrap_or_else(|| panic!("no row {label}: {:?}", report.summary))
}

/// Puts bytes at a place in a buffer, whatever their length.
fn put(buf: &mut [u8], at: usize, bytes: &[u8]) {
    buf[at..at + bytes.len()].copy_from_slice(bytes);
}

fn longs(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_be_bytes()).collect()
}

/// A hunk executable: code with a version string and library name, a chip data hunk, a BSS hunk, relocations, symbols.
fn amiga_program() -> Vec<u8> {
    let text = b"$VER: Tiny 1.2 (3.4.93)\0dos.library\0graphics.library\0trackdisk.device\0";
    let text_longs = text.len().div_ceil(4);
    let mut padded = text.to_vec();
    padded.resize(text_longs * 4, 0);
    let mut file = longs(&[0x3F3, 0, 3, 0, 2, text_longs as u32, 0x4000_0004, 16]);
    file.extend(longs(&[0x3E9, text_longs as u32]));
    file.extend(&padded);
    file.extend(longs(&[0x3EC, 2, 1, 0, 8, 0, 0x3F0, 1, 0x4142_4344, 0, 0, 0x3F1, 2, 0, 0x4C49_4E45, 0x3F2]));
    file.extend(longs(&[0x3EA, 4, 1, 2, 3, 4, 0x3F2, 0x3EB, 16, 0x3F2]));
    file
}

#[test]
fn an_amiga_program_is_described() {
    let report = report_bytes(&amiga_program(), "tiny").expect("a hunk file");
    assert!(value(&report, "Format").starts_with("Amiga executable"));
    assert_eq!(value(&report, "Hunks"), "3");
    assert!(value(&report, "Memory needed").contains("chip"), "{}", value(&report, "Memory needed"));
    assert_eq!(value(&report, "Version"), "Tiny 1.2 (3.4.93)");
    assert_eq!(value(&report, "Libraries and devices"), "dos.library, graphics.library, trackdisk.device");
    assert_eq!(value(&report, "Relocations"), "2");
    assert_eq!(value(&report, "Symbols"), "1");
    assert!(value(&report, "Debug information").contains("LINE"));
    let table = &report.sections[0].tables[0];
    assert_eq!(table.rows.len(), 3);
    assert_eq!(table.rows[1][1], "data");
    assert_eq!(table.rows[1][2], "chip");
    assert_eq!(table.rows[2][1], "BSS");
}

/// A tiny library: a hunk holding a Resident structure at offset 0x10 with an auto-init table of six functions.
#[test]
fn an_amiga_library_or_device_says_what_it_is() {
    let mut code = vec![0u8; 0x100];
    let at = 0x10usize;
    put(&mut code, at, &0x4AFCu16.to_be_bytes());
    put(&mut code, at + 2, &(at as u32).to_be_bytes());
    put(&mut code, at + 6, &0x80u32.to_be_bytes());
    code[at + 10] = 0x80;
    code[at + 11] = 37;
    code[at + 12] = 9;
    code[at + 13] = 0;
    put(&mut code, at + 14, &0x80u32.to_be_bytes());
    put(&mut code, at + 18, &0x90u32.to_be_bytes());
    put(&mut code, at + 22, &0xB0u32.to_be_bytes());
    put(&mut code, 0x80, b"tiny.library\0");
    put(&mut code, 0x90, b"tiny 37.1 (1.2.93)\r\n\0");
    // The init table at 0xB0: size, functions at 0xC0, no data table, no init routine; six functions then -1.
    put(&mut code, 0xB0, &[0, 0, 0x30, 0, 0, 0, 0, 0xC0]);
    for i in 0..6u32 {
        put(&mut code, 0xC0 + i as usize * 4, &(0x20 + i).to_be_bytes());
    }
    put(&mut code, 0xC0 + 24, &0xFFFF_FFFFu32.to_be_bytes());
    let mut file = longs(&[0x3F3, 0, 1, 0, 0, 0x40]);
    file.extend(longs(&[0x3E9, 0x40]));
    file.extend(&code);
    file.extend(longs(&[0x3F2]));
    let report = report_bytes(&file, "tiny.library").expect("a library");
    assert!(value(&report, "Format").starts_with("Amiga library"), "{}", value(&report, "Format"));
    assert_eq!(value(&report, "Module name"), "tiny.library");
    assert!(value(&report, "Module version").starts_with("37 "));
    assert!(value(&report, "Module ID string").starts_with("tiny 37.1"));
    assert!(value(&report, "Functions").starts_with("6 "), "{}", value(&report, "Functions"));
    // Type 3 is a device.
    let at_type = 24 + 8 + 0x10 + 12;
    file[at_type] = 3;
    assert!(value(&report_bytes(&file, "x.device").unwrap(), "Format").starts_with("Amiga device"));
}

#[test]
fn amiga_object_files_and_libraries_are_told_from_programs() {
    let mut object = longs(&[0x3E7, 1, 0x4142_4300, 0x3E9, 1, 0x4E75_0000]);
    object.extend(longs(&[0x3EF, 0x0100_0001, 0x4142_4300, 0, 0x8100_0001, 0x4445_4600, 1, 0x10, 0, 0x3F2]));
    let report = report_bytes(&object, "x.o").expect("an object");
    assert!(value(&report, "Format").starts_with("Amiga object file"));
    assert_eq!(value(&report, "External symbols"), "1 defined, 1 referred to");
    let mut library = longs(&[0x3FA, 12]);
    library.extend(&object);
    library.extend(&object);
    let report = report_bytes(&library, "x.lib").expect("a library");
    assert!(value(&report, "Format").starts_with("Amiga object library"));
    assert_eq!(value(&report, "Units"), "2");
}

#[test]
fn a_cut_short_amiga_header_is_said_not_panicked_over() {
    let report = report_bytes(&longs(&[0x3F3, 0, 5, 0, 1, 0]), "x").expect("a report");
    assert!(value(&report, "Format").contains("damaged"));
}

#[test]
fn a_com_file_says_what_it_starts_with() {
    let mut com = vec![0xE9, 0x20, 0x00];
    com.extend(b"Tiny Tool v1.0 (c) 1991 Somebody\r\n$");
    com.resize(0x23, 0);
    com.extend([0xB4, 0x09, 0xBA, 0x03, 0x01, 0xCD, 0x21, 0xC3]);
    let report = report_bytes(&com, "TOOL.COM").expect("a com file");
    assert!(value(&report, "Format").starts_with("DOS .COM"));
    assert!(value(&report, "Starts with").contains("jump to 0x0123"), "{}", value(&report, "Starts with"));
    assert!(value(&report, "Text near the start").contains("(c) 1991"));
    assert!(value(&report, "Fits in a segment").starts_with("Yes"));
    // A text file with that ending is not a program, and a COM the wrong size says so.
    assert!(report_bytes(b"Hello there, this is only text.\r\n", "README.COM").is_none());
    let big = vec![0x90; 70_000];
    assert!(value(&report_bytes(&big, "BIG.COM").unwrap(), "Fits in a segment").starts_with("No"));
}

#[test]
fn a_com_file_packed_with_upx_or_pklite_is_named() {
    let mut upx = vec![0xBE, 0, 1, 0x90, 0x90];
    upx.extend(b"UPX! $Id: UPX 3.96 Copyright (C) 1996-2020 the UPX Team $\0");
    upx.resize(300, 0x90);
    assert!(value(&report_bytes(&upx, "A.COM").unwrap(), "Packed with").starts_with("UPX"));
    let mut pk = vec![0xBE, 0, 1, 0x90, 0x90];
    pk.extend(b"PKLITE Copr. 1990-92 PKWARE Inc. All Rights Reserved\0");
    pk.resize(300, 0x90);
    assert_eq!(value(&report_bytes(&pk, "A.COM").unwrap(), "Packed with"), "PKLITE");
}

/// An MZ header of `pages` pages and `last` bytes in the last, with the header 4 paragraphs long.
fn mz_header(pages: u16, last: u16, new_at: u32) -> Vec<u8> {
    let mut h = vec![0u8; 64];
    h[..2].copy_from_slice(b"MZ");
    for (at, v) in [(2, last), (4, pages), (6, 0), (8, 4), (10, 16), (12, 0xFFFF), (14, 0x10), (16, 0x100), (18, 0x1234), (20, 0x20), (22, 0x5), (24, if new_at > 0 { 0x40 } else { 0x1C }), (26, 0)] {
        h[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
    h[0x3C..0x40].copy_from_slice(&new_at.to_le_bytes());
    h
}

#[test]
fn an_mz_exe_shows_its_header_and_its_overlay() {
    let mut exe = mz_header(2, 100, 0);
    exe.resize(612, 0);
    exe.extend(b"PK\x03\x04 extra");
    let report = report_bytes(&exe, "PROG.EXE").expect("an exe");
    assert_eq!(value(&report, "Format"), "DOS .EXE program (MZ)");
    let dos = &report.sections[0];
    let get = |l: &str| dos.rows.iter().find(|(k, _)| k == l).map(|(_, v)| v.clone()).unwrap_or_default();
    assert!(get("Bytes in the last page").starts_with("100"));
    assert!(get("Code start CS:IP").starts_with("0005:0020"));
    assert!(get("Checksum").contains("1234"));
    // 1 page of 512 + 100 = 612 bytes; the header is 64, so the image is 548.
    assert!(get("Load image").starts_with("548 bytes"), "{}", get("Load image"));
    assert!(get("Overlay data after the load image").contains("ZIP"), "{:?}", dos.rows);
    // Renamed to .COM it says so.
    assert!(value(&report_bytes(&exe, "PROG.COM").unwrap(), "Format").contains("wrong ending"));
}

#[test]
fn packers_extenders_and_compilers_are_named_where_their_text_is() {
    let mut lz = mz_header(1, 0, 0);
    lz.resize(200, 0);
    lz[0x1C..0x20].copy_from_slice(b"LZ91");
    assert_eq!(value(&report_bytes(&lz, "A.EXE").unwrap(), "Packed with"), "LZEXE 0.91");
    let mut pk = mz_header(1, 0, 0);
    pk.resize(300, 0);
    pk[0x1C..0x1E].copy_from_slice(&0x310Cu16.to_le_bytes());
    pk[0x1E..0x1E + 20].copy_from_slice(b"PKLITE Copr. 1990-92");
    let said = value(&report_bytes(&pk, "A.EXE").unwrap(), "Packed with").to_string();
    assert!(said.starts_with("PKLITE 1.12"), "{said}");
    assert!(said.contains("extra compression") && said.contains("large model"));
    let mut ext = mz_header(2, 0, 0);
    ext.resize(1024, 0);
    put(&mut ext, 100, b"DOS/4GW Protected Mode Run-time");
    put(&mut ext, 300, b"Borland C++ - Copyright 1991 Borland Intl.");
    let report = report_bytes(&ext, "B.EXE").unwrap();
    assert_eq!(value(&report, "DOS extender"), "DOS/4GW");
    assert!(value(&report, "Made with").starts_with("Borland C++"));
}

/// A small PE32 program: one section holding an import table, a resource directory and a version resource.
fn pe_program() -> Vec<u8> {
    let mut file = mz_header(1, 0, 0x80);
    file.resize(0x80, 0);
    put(&mut file, 0x40, b"\x0e\x1f\xba\x0e\x00\xb4\x09\xcd\x21\xb8\x01\x4c\xcd\x21This program cannot be run in DOS mode.$");
    file.extend(b"PE\0\0");
    let mut coff = vec![0u8; 20];
    coff[..2].copy_from_slice(&0x014Cu16.to_le_bytes());
    coff[2..4].copy_from_slice(&1u16.to_le_bytes());
    coff[4..8].copy_from_slice(&1_000_000_000u32.to_le_bytes());
    coff[16..18].copy_from_slice(&224u16.to_le_bytes());
    coff[18..20].copy_from_slice(&0x0102u16.to_le_bytes());
    file.extend(coff);
    let mut opt = vec![0u8; 224];
    let put16 = |v: &mut Vec<u8>, at: usize, n: u16| v[at..at + 2].copy_from_slice(&n.to_le_bytes());
    let put32 = |v: &mut Vec<u8>, at: usize, n: u32| v[at..at + 4].copy_from_slice(&n.to_le_bytes());
    put16(&mut opt, 0, 0x10B);
    opt[2] = 14;
    opt[3] = 29;
    put32(&mut opt, 16, 0x1000);
    put32(&mut opt, 28, 0x40_0000);
    put16(&mut opt, 48, 6);
    put16(&mut opt, 50, 0);
    put32(&mut opt, 56, 0x2000);
    put32(&mut opt, 60, 0x200);
    put16(&mut opt, 68, 3);
    put32(&mut opt, 92, 16);
    // Directories: imports at section +0x00, resources at +0x100.
    put32(&mut opt, 96 + 8, 0x1000);
    put32(&mut opt, 96 + 12, 40);
    put32(&mut opt, 96 + 16, 0x1100);
    put32(&mut opt, 96 + 20, 0x200);
    file.extend(opt);
    // The section: .rdata at RVA 0x1000, file offset 0x200.
    let mut sect = vec![0u8; 40];
    sect[..6].copy_from_slice(b".rdata");
    sect[8..12].copy_from_slice(&0x400u32.to_le_bytes());
    sect[12..16].copy_from_slice(&0x1000u32.to_le_bytes());
    sect[16..20].copy_from_slice(&0x400u32.to_le_bytes());
    sect[20..24].copy_from_slice(&0x200u32.to_le_bytes());
    sect[36..40].copy_from_slice(&0x4000_0040u32.to_le_bytes());
    file.extend(sect);
    file.resize(0x200, 0);
    let mut body = vec![0u8; 0x400];
    // Import descriptor: name at 0x1080.
    body[12..16].copy_from_slice(&0x1080u32.to_le_bytes());
    body[0x80..0x8D].copy_from_slice(b"KERNEL32.dll\0");
    // Resource directory at 0x100: type 16 -> name 1 -> language 0x409 -> data entry at 0x160.
    let dir = |body: &mut Vec<u8>, at: usize, id: u32, target: u32, is_dir: bool| {
        body[at + 14..at + 16].copy_from_slice(&1u16.to_le_bytes());
        body[at + 16..at + 20].copy_from_slice(&id.to_le_bytes());
        body[at + 20..at + 24].copy_from_slice(&(target | if is_dir { 0x8000_0000 } else { 0 }).to_le_bytes());
    };
    dir(&mut body, 0x100, 16, 0x20, true);
    dir(&mut body, 0x120, 1, 0x40, true);
    dir(&mut body, 0x140, 0x409, 0x60, false);
    // The version block at 0x1180 (offset 0x180 in the body).
    let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().chain(std::iter::once(0)).flat_map(|w| w.to_le_bytes()).collect() };
    let string = |k: &str, v: &str| -> Vec<u8> {
        let mut b = vec![0u8; 6];
        b.extend(utf16(k));
        while !b.len().is_multiple_of(4) {
            b.push(0);
        }
        b.extend(utf16(v));
        while !b.len().is_multiple_of(4) {
            b.push(0);
        }
        let n = b.len() as u16;
        b[..2].copy_from_slice(&n.to_le_bytes());
        b[2..4].copy_from_slice(&((v.len() + 1) as u16).to_le_bytes());
        b[4..6].copy_from_slice(&1u16.to_le_bytes());
        b
    };
    let mut table = vec![0u8; 6];
    table.extend(utf16("040904B0"));
    while !table.len().is_multiple_of(4) {
        table.push(0);
    }
    for (k, v) in [("CompanyName", "Acme Ltd"), ("FileDescription", "A test program"), ("FileVersion", "1.2.3.4"), ("OriginalFilename", "test.exe")] {
        table.extend(string(k, v));
    }
    let n = table.len() as u16;
    table[..2].copy_from_slice(&n.to_le_bytes());
    let mut info = vec![0u8; 6];
    info.extend(utf16("StringFileInfo"));
    while !info.len().is_multiple_of(4) {
        info.push(0);
    }
    info.extend(table);
    let n = info.len() as u16;
    info[..2].copy_from_slice(&n.to_le_bytes());
    let mut root = vec![0u8; 6];
    root.extend(utf16("VS_VERSION_INFO"));
    while !root.len().is_multiple_of(4) {
        root.push(0);
    }
    let mut fixed = vec![0u8; 52];
    fixed[..4].copy_from_slice(&0xFEEF_04BDu32.to_le_bytes());
    fixed[8..12].copy_from_slice(&0x0001_0002u32.to_le_bytes());
    fixed[12..16].copy_from_slice(&0x0003_0004u32.to_le_bytes());
    root.extend(fixed);
    root.extend(info);
    let n = root.len() as u16;
    root[..2].copy_from_slice(&n.to_le_bytes());
    root[2..4].copy_from_slice(&52u16.to_le_bytes());
    body[0x180..0x180 + root.len()].copy_from_slice(&root);
    // The data entry at 0x160 of the resources (0x1160): RVA 0x1180, its size.
    body[0x160..0x164].copy_from_slice(&0x1180u32.to_le_bytes());
    body[0x164..0x168].copy_from_slice(&(root.len() as u32).to_le_bytes());
    file.extend(body);
    file
}

#[test]
fn a_pe_program_gives_its_header_imports_and_version() {
    let report = report_bytes(&pe_program(), "test.exe").expect("a pe");
    assert_eq!(value(&report, "Format"), "Windows 32-bit program (PE, x86 (Intel 386))");
    assert_eq!(value(&report, "Subsystem"), "Windows console");
    assert!(value(&report, "Compiled").starts_with("09/09/2001"), "{}", value(&report, "Compiled"));
    assert_eq!(value(&report, "Linker version"), "14.29");
    assert_eq!(value(&report, "Image base"), "0x400000");
    assert_eq!(value(&report, "Imports"), "1: KERNEL32.dll");
    assert_eq!(value(&report, "Company"), "Acme Ltd");
    assert_eq!(value(&report, "Description"), "A test program");
    assert_eq!(value(&report, "File version"), "1.2.3.4");
    assert_eq!(value(&report, "Original file name"), "test.exe");
    assert_eq!(value(&report, "Digital signature"), "none");
    let sections = report.sections.iter().find(|s| s.title == "Sections").unwrap();
    assert_eq!(sections.tables[0].rows[0][0], ".rdata");
    let dos = report.sections.iter().find(|s| s.title == "DOS header").unwrap();
    assert!(dos.rows.iter().any(|(l, v)| l == "DOS stub says" && v == "This program cannot be run in DOS mode."), "{:?}", dos.rows);
    let version = report.sections.iter().find(|s| s.title == "Version information").unwrap();
    assert_eq!(version.rows[0].1, "1.2.3.4");
}

#[test]
fn a_chosen_file_gives_plain_sections() {
    let sections = sections_of(&pe_program(), "test.exe");
    assert_eq!(sections[0].title, "Program");
    assert!(sections.iter().any(|s| s.title == "Sections" && !s.rows.is_empty()));
    assert!(sections_of(b"just some words, not a program at all", "a.txt").is_empty());
}

#[test]
fn an_ne_program_gives_its_names_and_segments() {
    let mut file = mz_header(1, 0, 0x80);
    file.resize(0x80, 0);
    let mut ne = vec![0u8; 0x40];
    ne[..2].copy_from_slice(b"NE");
    ne[2] = 5;
    ne[3] = 10;
    ne[0x0C..0x0E].copy_from_slice(&0x0302u16.to_le_bytes());
    ne[0x1C..0x1E].copy_from_slice(&2u16.to_le_bytes());
    ne[0x1E..0x20].copy_from_slice(&1u16.to_le_bytes());
    ne[0x22..0x24].copy_from_slice(&0x40u16.to_le_bytes());
    ne[0x24..0x26].copy_from_slice(&0x60u16.to_le_bytes());
    ne[0x28..0x2A].copy_from_slice(&0x70u16.to_le_bytes());
    ne[0x2A..0x2C].copy_from_slice(&0x72u16.to_le_bytes());
    ne[0x32..0x34].copy_from_slice(&4u16.to_le_bytes());
    ne[0x36] = 2;
    ne[0x3E..0x40].copy_from_slice(&0x030Au16.to_le_bytes());
    file.extend(ne);
    // Segment table at +0x40: code then data.
    for (sector, length, flags, alloc) in [(0x10u16, 0x200u16, 0x0050u16, 0x200u16), (0x20, 0x100, 0x0001, 0x300)] {
        for v in [sector, length, flags, alloc] {
            file.extend(v.to_le_bytes());
        }
    }
    file.resize(0x80 + 0x60, 0);
    file.extend([4, b'T', b'E', b'S', b'T', 0, 0, 0]);
    file.resize(0x80 + 0x70, 0);
    file.extend([0x01, 0x00, 0x00]);
    file.extend([8, b'K', b'E', b'R', b'N', b'E', b'L', b'3', b'2']);
    let report = report_bytes(&file, "T.EXE").expect("an ne");
    assert_eq!(value(&report, "Format"), "Windows program (NE, a 16-bit New Executable)");
    assert_eq!(value(&report, "Module name"), "TEST");
    assert_eq!(value(&report, "Expected Windows version"), "3.10");
    assert_eq!(value(&report, "Segments"), "2");
    assert_eq!(value(&report, "Imports"), "KERNEL32");
    let rows = &report.sections.iter().find(|s| s.title == "Segments").unwrap().tables[0].rows;
    assert_eq!(rows[0][1], "code");
    assert_eq!(rows[0][2], "256");
    assert!(rows[0][5].contains("movable"));
    assert_eq!(rows[1][1], "data");
}

#[test]
fn an_le_program_gives_its_cpu_os_and_objects() {
    let mut file = mz_header(1, 0, 0x80);
    file.resize(0x80, 0);
    let mut le = vec![0u8; 0xB0];
    le[..2].copy_from_slice(b"LE");
    le[8..10].copy_from_slice(&2u16.to_le_bytes());
    le[10..12].copy_from_slice(&1u16.to_le_bytes());
    le[0x14..0x18].copy_from_slice(&3u32.to_le_bytes());
    le[0x28..0x2C].copy_from_slice(&4096u32.to_le_bytes());
    le[0x40..0x44].copy_from_slice(&0x60u32.to_le_bytes());
    le[0x44..0x48].copy_from_slice(&1u32.to_le_bytes());
    le[0x58..0x5C].copy_from_slice(&0x90u32.to_le_bytes());
    // Object table at 0x60: size, base, flags (readable, executable, 32-bit), page map index, pages.
    for (at, v) in [(0x60, 0x3000u32), (0x64, 0x10000), (0x68, 0x2005), (0x6C, 1), (0x70, 3)] {
        le[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    le[0x90..0x95].copy_from_slice(&[3, b'G', b'A', b'M', 0]);
    file.extend(le);
    let report = report_bytes(&file, "G.EXE").expect("an le");
    assert_eq!(value(&report, "Format"), "program for OS/2, Intel 80386 (LE)");
    assert_eq!(value(&report, "Module name"), "GAM");
    let rows = &report.sections.iter().find(|s| s.title == "Objects").unwrap().tables[0].rows;
    assert!(rows[0][4].contains("executable") && rows[0][4].contains("32-bit"));
}

#[test]
fn things_that_are_not_programs_are_left_alone() {
    assert!(report_bytes(b"MZ", "tiny.exe").is_none());
    assert!(report_bytes(&[0u8; 100], "zeros.dat").is_none());
    assert!(report_bytes(b"GIF89a....", "a.gif").is_none());
    // Damaged inputs must not panic: every cut of a real file.
    let pe = pe_program();
    for n in (2..pe.len()).step_by(37) {
        let _ = report_bytes(&pe[..n], "cut.exe");
    }
    let amiga = amiga_program();
    for n in 2..amiga.len() {
        let _ = report_bytes(&amiga[..n], "cut");
    }
}

/// Points at real programs: LIMONITER_EXE_FILES="a.exe;b.com;prog" (any number, separated by semicolons). Prints each
/// report so you can check it against what you know of the file.
#[test]
#[ignore = "needs real files: set LIMONITER_EXE_FILES"]
fn real_programs_are_described() {
    let Ok(list) = std::env::var("LIMONITER_EXE_FILES") else { panic!("set LIMONITER_EXE_FILES") };
    for path in list.split(';').filter(|p| !p.is_empty()) {
        let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path);
        let report = report(Path::new(path), name).unwrap_or_else(|| panic!("{path} is not a program Limoniter knows"));
        println!("== {path}");
        for (l, v) in &report.summary {
            println!("{l}: {v}");
        }
        for s in &report.sections {
            println!("-- {}", s.title);
            for (l, v) in &s.rows {
                println!("{l}: {v}");
            }
            for t in &s.tables {
                println!("{:?}", t.columns);
                for r in &t.rows {
                    println!("  {r:?}");
                }
            }
        }
    }
}
