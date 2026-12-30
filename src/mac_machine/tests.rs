//! The whole machine, run on ROMs of our own from our own assembler. The person's real ones are tried by the tests that are
//! ignored, from the folder `LIMONITER_MAC_ROMS` names, with a System disk `LIMONITER_MAC_DISK` does.

use super::disk::{K400, K800};
use super::*;
use std::path::Path;

/// A ROM: the stack, where it starts, the overlay taken off and the VIA's port A set out, and then the source.
fn rom(source: &str) -> Vec<u8> {
    let source = format!(" org $400000\n dc.l $8000,start\nstart: move.b #$4f,$effffe\n move.b #$7f,$efe7fe\n{source}\nhere: bra.s here\n");
    let assembly = crate::asm::assemble(&crate::asm::m68k::M68k, Path::new("rom.s"), &source, &|_| Err("no files".into()));
    assert!(assembly.ok(), "{:?}", assembly.problems);
    let mut rom = assembly.image(0x40_0000, assembly.highest().unwrap());
    rom.resize(0x2_0000, 0);
    rom
}

fn plus(source: &str) -> Mac {
    Mac::new(Model::Plus, &rom(source), 1024, None, 0x1234_5678, None)
}

#[test]
fn it_shows_its_screen_and_counts_its_pictures() {
    // The screen buffer is $5900 below the top of memory; the vertical blank is the VIA's CA1.
    let mut mac = plus(" lea vbl(pc),a0\n move.l a0,$64.w\n lea $fa700,a1\n move.w #$a5c3,(a1)\n move.w #$ffff,(342*64-2,a1)\n clr.w $1000.w\n move.b #$82,$effdfe\n move.w #$2000,sr\n bra.s here\nvbl: addq.w #1,$1000.w\n move.b #2,$effbfe\n rte");
    for _ in 0..61 {
        mac.frame();
    }
    let rows = &mac.board.picture.rows;
    assert_eq!((rows[0], rows[1], rows[2], rows[342 * 64 - 1]), (0xA5, 0xC3, 0, 0xFF));
    let count = mac.board.peek_word(0x1000);
    assert!((59..=61).contains(&count), "{count}");
}

#[test]
fn the_clocks_second_goes_by_and_its_chip_is_read() {
    let mut mac = plus(" nop");
    let before = mac.board.clock.seconds;
    for _ in 0..602 {
        mac.frame();
    }
    assert!((before + 9..=before + 11).contains(&mac.board.clock.seconds));
}

/// An LC's video in 256 colours, its table, and the interrupt as each picture ends, which comes 66.67 times a second.
#[test]
fn an_lc_shows_its_colours() {
    let source = " org $a00000\n dc.l $8000,start\nstart: lea vbl(pc),a0\n move.l a0,$68.w\n clr.w $1000.w\n lea $f26000,a1\n move.b #3,$10(a1)\n move.b #$c0,$12(a1)\n move.b #$82,$13(a1)\n\
        lea $f24000,a2\n move.b #5,(a2)\n move.b #$10,1(a2)\n move.b #$80,1(a2)\n move.b #$f0,1(a2)\n move.b #5,$f40403\n move.w #$2000,sr\nhere: bra.s here\n\
        vbl: addq.w #1,$1000.w\n move.b #$40,2(a1)\n rte\n"
        .replace("        lea", " lea")
        .replace("        vbl", "vbl");
    let assembly = crate::asm::assemble(&crate::asm::m68k::M68k, Path::new("rom.s"), &source, &|_| Err("no files".into()));
    assert!(assembly.ok(), "{:?}", assembly.problems);
    let mut rom = assembly.image(0xA0_0000, assembly.highest().unwrap());
    rom.resize(0x8_0000, 0);
    let mut mac = Mac::new(Model::Lc, &rom, 4096, None, 0, None);
    for _ in 0..61 {
        mac.frame();
    }
    let mut picture = Vec::new();
    mac.board.v8.as_ref().unwrap().picture(&mut picture);
    assert_eq!((picture.len(), picture[640 + 2], picture[640 + 3]), (640 * 480, [0; 3], [0x10, 0x80, 0xF0]));
    let count = mac.board.peek_word(0x1000);
    assert!((65..=69).contains(&count), "{count}");
}

/// A Classic II's picture is in its RAM, near the top of the two megabytes that are always at 8 MB; and a debugger reads through
/// the tables of its 68030's MMU.
#[test]
fn a_classic_ii_shows_its_ram() {
    // One table, of eight descriptors for 512 MB each, the first two of them for the same memory.
    let source = " org $a00000\n dc.l $8000,start\nstart: move.b #$20,$f26001\n move.w #$a5c3,$9f9a80\n lea $4000.w,a0\n moveq #7,d0\nfill: move.l #$02000001,(a0)+\n dbra d0,fill\n move.l #1,$4000.w\n move.l #1,$4004.w\n move.l #$1234,$3000.w\n\
        lea root(pc),a1\n pmove (a1),crp\n pmove 8(a1),tc\nhere: bra.s here\n cnop 0,4\nroot: dc.l $80000002,$4000,$80f03e00\n"
        .replace("        lea root", " lea root");
    let assembly = crate::asm::assemble(&crate::asm::m68k::M68k, Path::new("rom.s"), &format!(" mc68030\n{source}"), &|_| Err("no files".into()));
    assert!(assembly.ok(), "{:?}", assembly.problems);
    let mut rom = assembly.image(0xA0_0000, assembly.highest().unwrap());
    rom.resize(0x8_0000, 0);
    let mut mac = Mac::new(Model::Classic2, &rom, 4096, None, 0, None);
    for _ in 0..3 {
        mac.frame();
    }
    let mut picture = Vec::new();
    mac.board.v8.as_ref().unwrap().picture(&mut picture);
    let dots: String = picture[..16].iter().map(|dot| if *dot == [0; 3] { '1' } else { '0' }).collect();
    assert_eq!((picture.len(), dots.as_str()), (512 * 342, "1010010111000011"));
    assert_eq!((mac.peek_word(0x3002), mac.peek_word(0x2000_3002)), (0x1234, 0x1234));
}

/// Sonora's memory while its ROM looks at how much there is, and after.
#[test]
fn an_lc_iii_finds_its_memory() {
    for (megabytes, register) in [(4usize, 0x40u8), (5, 0x41), (6, 0x42), (8, 0x43), (12, 0x44), (20, 0x45), (36, 0x46)] {
        let mut v8 = v8::V8::new(Model::Lc3, v8::Monitor::Thirteen, megabytes << 20);
        v8.arrange(false);
        let there = |v8: &v8::V8, n: usize| if let v8::Place::Ram(at) = v8.decode((n << 20) as u32).0 { Some(at as usize >> 20) } else { None };
        v8.write_register(1, 0x7F);
        assert_eq!((there(&v8, 5), there(&v8, 16)), (Some(1), (megabytes > 4).then_some(4)), "{megabytes} MB");
        v8.write_register(1, register);
        assert_eq!((0..64).filter_map(|n| there(&v8, n)).collect::<Vec<_>>(), (0..megabytes).collect::<Vec<_>>());
    }
}

/// The SE/30's two banks: the room each has is as the second VIA says, and they're there again after both, which is how the ROM
/// finds where the memory ends.
#[test]
fn an_se_30_finds_its_memory() {
    for (megabytes, size) in [(1usize, 0u8), (2, 0), (4, 1), (5, 1), (8, 1)] {
        let mut glue = glue::Glue::new(megabytes << 20);
        glue.via.write(3, 0xC0);
        glue.via.write(15, size << 6);
        let there = |n: usize| if let (v8::Place::Ram(at), _) = glue.decode((n << 20) as u32, false) { Some(at as usize >> 20) } else { None };
        assert_eq!((0..megabytes).map(there).collect::<Vec<_>>(), (0..megabytes).map(Some).collect::<Vec<_>>(), "{megabytes} MB");
        assert_eq!(there(2 << (size * 2)), Some(0), "{megabytes} MB");
        // The empty slots don't answer.
        assert!([0xF900_0000, 0xFB00_0000].iter().all(|at| matches!(glue.decode(*at, false).0, v8::Place::Slot)));
    }
}

/// The IIci's banks of RAM are 64 MB apart, each there again and again in its own, for the ROM to find how big they are.
#[test]
fn an_iici_finds_its_memory() {
    for (megabytes, banks) in [(4usize, [4usize, 0]), (5, [1, 4]), (8, [4, 4]), (16, [16, 0]), (20, [4, 16]), (32, [16, 16])] {
        let mut v8 = v8::V8::new(Model::Iici, v8::Monitor::Thirteen, megabytes << 20);
        v8.arrange(false);
        let there = |n: usize| if let v8::Place::Ram(at) = v8.decode((n << 20) as u32).0 { Some(at as usize >> 20) } else { None };
        let found: Vec<usize> = (0..banks[0]).chain(64..64 + banks[1]).filter_map(there).collect();
        assert_eq!(found, (0..megabytes).collect::<Vec<_>>(), "{megabytes} MB");
        assert_eq!((there(banks[0]), there(64 + banks[1])), (Some(0), (banks[1] > 0).then_some(banks[0])), "{megabytes} MB");
    }
}

/// The IIci's picture is at the bottom of its RAM, its colours numbered from the bottom of the table's top; and the end of each
/// picture asks for an interrupt only until the next begins.
#[test]
fn an_iici_shows_its_ram() {
    let mut v8 = v8::V8::new(Model::Iici, v8::Monitor::Thirteen, 4 << 20);
    v8.write_register(0x10, 1);
    for (entry, grey) in [(0xFCu8, 10u8), (0xFD, 20), (0xFE, 30), (0xFF, 40)] {
        v8.write_table(0, entry);
        (0..3).for_each(|_| v8.write_table(4, grey));
    }
    let mut ram = vec![0; 4 << 20];
    (ram[0], ram[160]) = (0b0001_1011, 0b1100_0000);
    v8.end_picture(&ram);
    let mut picture = Vec::new();
    v8.picture(&mut picture);
    assert_eq!((picture.len(), &picture[..4], picture[640]), (640 * 480, &[[10; 3], [20; 3], [30; 3], [40; 3]][..], [40; 3]));
    assert_eq!(v8.read_register(2) & 0x40, 0);
    v8.begin_picture();
    assert_eq!(v8.read_register(2) & 0x40, 0x40);
    assert!((v8::V8::new(Model::Iici, v8::Monitor::Portrait, 4 << 20)).size() == (640, 870));
}

/// The SE/30's ROM for its video ends in the block that says it's one: its length, a sum of it all, and where its directory is.
#[test]
fn an_se_30_has_a_rom_for_its_video() {
    let card = glue::Glue::new(1 << 20).card;
    let long = |at: usize| u32::from_be_bytes(card[at..at + 4].try_into().unwrap());
    let end = card.len();
    assert_eq!((long(end - 6), &card[end - 2..], card[end - 7], long(end - 16) as usize), (0x5A93_2BC7, &[0u8, 0x0F][..], 1, end));
    let sum = card.iter().enumerate().fold(0u32, |sum, (n, byte)| sum.rotate_left(1).wrapping_add(if (end - 12..end - 8).contains(&n) { 0 } else { u32::from(*byte) }));
    assert_eq!(sum, long(end - 12));
    // The directory's entries are in order, and its end is the one that says so.
    let mut at = end - 20 - (long(end - 20).wrapping_neg() & 0xFF_FFFF) as usize;
    let mut last = 0;
    while card[at] != 0xFF {
        assert!(card[at] > last);
        last = card[at];
        at += 4;
    }
    assert_eq!(long(at), 0xFF00_0000);
}

/// A program draws in the SE/30's video RAM, and works with the 68882.
#[test]
fn an_se_30_shows_its_picture_and_does_sums() {
    let source = " org $40800000\n dc.l $8000,start\nstart: move.b #$10,$50f00600\n clr.b $50f01e00\n move.l #$fee00000,a1\n move.w #$a5c3,$8040(a1)\n fmove.w #2,fp0\n fsqrt.x fp0\n fmul.x fp0,fp0\n fmove.w fp0,$1002.w\n\
        here: bra.s here\n"
        .replace("        here", "here")
        .replace("move.w #$a5c3,$8040(a1)", "add.l #$8040,a1\n move.w #$a5c3,(a1)");
    let assembly = crate::asm::assemble(&crate::asm::m68k::M68k, Path::new("rom.s"), &format!(" mc68030\n fpu 1\n{source}"), &|_| Err("no files".into()));
    assert!(assembly.ok(), "{:?}", assembly.problems);
    let mut rom = assembly.image(0x4080_0000, assembly.highest().unwrap());
    rom.resize(0x4_0000, 0);
    let mut mac = Mac::new(Model::Se30, &rom, 1024, None, 0, None);
    for _ in 0..3 {
        mac.frame();
    }
    assert_eq!((mac.board.picture.rows[0], mac.board.picture.rows[1], mac.peek_word(0x1002)), (0xA5, 0xC3, 2));
}

/// Each size of memory an LC II can have is all there, the last two megabytes of ten being the board's own.
#[test]
fn an_lc_ii_finds_its_memory() {
    for (kilobytes, register) in [(4096, 0x04u8), (6144, 0x44), (8192, 0x84), (10_240, 0xC4)] {
        let ram = if kilobytes == 10_240 { 12_288 } else { kilobytes } * 1024;
        let mut v8 = v8::V8::new(Model::Lc2, v8::Monitor::Thirteen, ram);
        assert!(v8.write_register(1, register));
        v8.arrange(false);
        let places: std::collections::BTreeSet<u32> = (0..kilobytes as u32 / 1024).filter_map(|n| if let v8::Place::Ram(at) = v8.places[n as usize] { Some(at) } else { None }).collect();
        assert_eq!(places.len(), kilobytes / 1024, "{kilobytes}K: {:?}", v8.places);
    }
}

#[test]
fn each_mac_takes_the_floppies_its_drives_do() {
    let floppies = [Floppy::blank(1), Floppy::blank(2), Floppy::blank_high()];
    for (model, takes) in [(Model::Mac512, [true, false, false]), (Model::Plus, [true, true, false]), (Model::Lc, [true; 3]), (Model::Classic2, [true; 3]), (Model::ColorClassic, [true; 3]), (Model::Lc3, [true; 3]), (Model::Se30, [true; 3]), (Model::Iici, [true; 3])] {
        assert_eq!([0, 1, 2].map(|n| model.takes(&floppies[n])), takes, "{}", model.name());
    }
}

/// The IWM reads a disk's track as the ROM would: the first header it finds is one of track 0's.
#[test]
fn a_program_reads_a_header_off_a_disk() {
    // Registers are told by the address: CA0 at $dfe1ff and up, each line off and then on.
    let read = " lea $dfe1ff,a0\n lea $2000.w,a1\n tst.b $1200(a0)\n tst.b $1a00(a0)\n tst.b $1000(a0)\nmode: move.b #$1f,$1e00(a0)\n tst.b $1c00(a0)\n move.b $1c00(a0),d0\n andi.b #$1f,d0\n cmpi.b #$1f,d0\n bne.s mode\n\
        tst.b $1200(a0)\n\
        tst.b (a0)\n tst.b $600(a0)\n tst.b $800(a0)\n tst.b $e00(a0)\n tst.b $c00(a0)\n\
        tst.b $400(a0)\n tst.b $a00(a0)\n tst.b $200(a0)\n tst.b (a0)\n tst.b $400(a0)\n\
        lea $1800(a0),a2\n tst.b $1c00(a0)\n\
        a: bsr.s next\nb: cmpi.b #$d5,d0\n bne.s a\n bsr.s next\n cmpi.b #$aa,d0\n bne.s b\n bsr.s next\n cmpi.b #$96,d0\n bne.s b\n\
        moveq #6,d2\ncopy: bsr.s next\n move.b d0,(a1)+\n dbra d2,copy\n bra.s here\n\
        next: move.b (a2),d0\n bpl.s next\n rts"
        .replace("        a:", "a:")
        .replace("        next:", "next:");
    let mut mac = plus(&read);
    mac.board.iwm.drives[0].insert(Floppy::blank(2));
    for _ in 0..90 {
        mac.frame();
    }
    let found: Vec<u8> = (0..7).map(|n| mac.board.peek(0x2000 + n)).collect();
    // Track 0, a sector, side 0, two sides, the check of those, and the marker after it.
    assert_eq!((found[0], found[2], &found[5..]), (0x96, 0x96, &[0xDE, 0xAA][..]), "{found:02X?}");
}

/// What the panel's pause, breakpoints and watches are made from.
#[test]
fn it_stops_where_its_told() {
    let mut mac = plus(" moveq #0,d0\nloop: addq.l #1,d0\n move.w d0,$3000.w\n bra.s loop");
    mac.set_watched(vec![(0x3000, 0x3000)]);
    mac.frame();
    assert!(mac.stops.paused && mac.cpu.registers()[0] == 1);
    mac.set_watched(Vec::new());
    let at = mac.cpu.address();
    mac.stops.breakpoints.insert(at);
    mac.carry_on();
    mac.frame();
    assert!(mac.stops.paused && mac.cpu.address() == at && mac.cpu.registers()[0] == 2, "{:?}", mac.cpu.registers());
}

#[test]
fn a_disk_copy_image_comes_back_as_it_went() {
    let sectors: Vec<u8> = (0..K800).map(|n| (n / 512 * 7 + n) as u8).collect();
    let mut header = vec![0u8; 84];
    header[0] = 4;
    header[1..5].copy_from_slice(b"Disk");
    header[64..68].copy_from_slice(&(K800 as u32).to_be_bytes());
    header[68..72].copy_from_slice(&19_200u32.to_be_bytes());
    (header[80], header[81], header[82]) = (1, 0x22, 1);
    let mut image = header.clone();
    image.extend(&sectors);
    image.extend((0..19_200).map(|n| n as u8));
    let mut floppy = Floppy::new(&image).unwrap();
    assert_eq!(floppy.sectors(), sectors);
    let back = floppy.image();
    assert!(back[..72] == image[..72] && back[80..] == image[80..]);
    assert_eq!(disk::bare(&back), sectors);
    // Its sums are right whatever they were, so it's an image that's the same the next time.
    assert_eq!(Floppy::new(&back).unwrap().image(), back);
}

/// A disk the Mac formats with the other number of sides is saved as that size.
#[test]
fn a_disk_takes_the_sides_its_formatted_with() {
    for (from, to, size) in [(1, 2, K800), (2, 1, K400)] {
        let mut drive = disk::Drive::new(disk::Kind::Double, true);
        drive.insert(Floppy::blank(from));
        let blank = [0u8; 512];
        let filled = [0x5Au8; 512];
        for side in 0..to {
            let sectors: Vec<(&[u8], &[u8])> = (0..12).map(|n| (&[0u8; 12][..], if n == 3 { &filled[..] } else { &blank[..] })).collect();
            let mut made = gcr::Track::format(0, side, to, &sectors);
            made.written = true;
            *drive.track(side).unwrap() = made;
        }
        let mut floppy = drive.disk.take().unwrap();
        let image = floppy.image();
        assert_eq!((image.len(), floppy.sides), (size, to));
        let side_two = if to == 2 { 12 * 512 } else { 0 };
        assert!(image[3 * 512..4 * 512] == filled && image[side_two + 3 * 512..][..512] == filled && image[..3 * 512].iter().all(|b| *b == 0));
    }
}

/// A command given to a drive through the 5380's registers, as a program would, and what comes back with its status.
fn command(scsi: &mut scsi::Scsi, command: &[u8], send: &[u8]) -> (Vec<u8>, u8) {
    scsi.write(0, 0x81, false);
    scsi.write(1, 0x05, false);
    assert!(scsi.read(4, false) & 0x40 != 0, "the drive answers");
    scsi.write(1, 0, false);
    let hand = |scsi: &mut scsi::Scsi, out: Option<u8>| {
        assert!(scsi.read(4, false) & 0x20 != 0, "it asks");
        if let Some(byte) = out {
            scsi.write(0, byte, false);
            scsi.write(1, 1, false);
        }
        let byte = scsi.read(0, false);
        let data = u8::from(out.is_some());
        scsi.write(1, 0x10 | data, false);
        assert!(scsi.read(4, false) & 0x20 == 0, "it has it");
        scsi.write(1, data, false);
        byte
    };
    for byte in command {
        hand(scsi, Some(*byte));
    }
    let phase = |scsi: &mut scsi::Scsi| scsi.read(4, false) >> 2 & 7;
    let (mut back, mut sent) = (Vec::new(), 0);
    loop {
        match phase(scsi) {
            0 => {
                hand(scsi, Some(send[sent]));
                sent += 1;
            }
            // The chip makes the handshakes of a block itself.
            1 => {
                scsi.write(1, 0, false);
                scsi.write(3, 1, false);
                scsi.write(2, 2, false);
                while phase(scsi) == 1 {
                    assert!(scsi.read(5, false) & 0x40 != 0);
                    back.push(scsi.read(6, true));
                }
                scsi.write(2, 0, false);
            }
            3 => break,
            other => panic!("phase {other}"),
        }
    }
    scsi.write(1, 0, false);
    let status = hand(scsi, None);
    hand(scsi, None);
    assert!(scsi.read(4, false) & 0x40 == 0, "the bus is free");
    (back, status)
}

#[test]
fn a_hard_disk_answers_its_commands() {
    let mut scsi = scsi::Scsi::default();
    scsi.drives[0] = Some(HardDisk::in_memory(vec![0; 100 * 512]));
    assert_eq!(command(&mut scsi, &[0x00, 0, 0, 0, 0, 0], &[]), (vec![], 0));
    let (who, _) = command(&mut scsi, &[0x12, 0, 0, 0, 36, 0], &[]);
    assert!(who.len() == 36 && who[0] == 0 && who[8..].starts_with(b" SEAGATE"));
    assert_eq!(command(&mut scsi, &[0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0], &[]).0, [0, 0, 0, 99, 0, 0, 2, 0]);
    let block: Vec<u8> = (0..1024).map(|n| (n * 3) as u8).collect();
    assert_eq!(command(&mut scsi, &[0x0A, 0, 0, 5, 2, 0], &block).1, 0);
    assert_eq!(command(&mut scsi, &[0x28, 0, 0, 0, 0, 5, 0, 0, 2, 0], &[]), (block, 0));
    assert_eq!(scsi.drives[0].as_ref().map(|d| d.writes > 0), Some(true));
    // Past its end: a bad status, and the reason when it's asked for.
    assert_eq!(command(&mut scsi, &[0x08, 0, 0, 99, 2, 0], &[]), (vec![], 2));
    let (why, _) = command(&mut scsi, &[0x03, 0, 0, 0, 18, 0], &[]);
    assert_eq!((why[2], why[12]), (5, 0x21));
}

#[test]
fn a_hard_disks_file_is_written_to_as_it_goes() {
    use std::io::Read;
    let path = std::env::temp_dir().join(format!("limoniter-test-mac-disk-{}.img", std::process::id()));
    std::fs::write(&path, vec![0u8; 10 * 512]).unwrap();
    let file = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
    let mut scsi = scsi::Scsi::default();
    scsi.drives[0] = Some(HardDisk::open(file).unwrap());
    assert_eq!(command(&mut scsi, &[0x0A, 0, 0, 9, 1, 0], &[7; 512]).1, 0);
    drop(scsi);
    let mut back = Vec::new();
    std::fs::File::open(&path).unwrap().read_to_end(&mut back).unwrap();
    assert!(back.len() == 5120 && back[4608..] == [7; 512] && back[..4608].iter().all(|b| *b == 0));
    std::fs::remove_file(&path).unwrap();
}

/// The person's own ROMs each get to the disk they ask for, or start from the disk given.
#[test]
#[ignore = "needs a Mac's ROMs"]
fn real_roms_start() {
    let Some(folder) = std::env::var_os("LIMONITER_MAC_ROMS") else { return };
    let system = std::env::var_os("LIMONITER_MAC_DISK").map(|path| std::fs::read(path).unwrap());
    for (rom, image) in crate::mac_roms::find(&[folder.into()]) {
        for model in rom.models {
            let mut mac = Mac::new(*model, &image, model.memory()[0], None, 0x9000_0000, None);
            if let Some(floppy) = system.as_deref().and_then(Floppy::new).filter(|f| f.sides == 1 || model.takes_800k()) {
                mac.board.iwm.drives[0].insert(floppy);
            }
            (0..3000).for_each(|_| mac.frame());
            let (width, height) = mac.board.size();
            let mut dots = Vec::new();
            match &mac.board.v8 {
                Some(v8) => v8.picture(&mut dots),
                None => dots.extend(mac.board.picture.rows.iter().flat_map(|byte| (0..8).map(move |n| if byte << n & 0x80 != 0 { [0; 3] } else { [0xFF; 3] }))),
            }
            let dark: Vec<bool> = dots.iter().map(|dot| dot.iter().map(|part| u32::from(*part)).sum::<u32>() < 384).collect();
            let black = dark.iter().filter(|dot| **dot).count() * 100 / (width * height);
            // A grey desktop is half black; the System has its menu bar over it, with the pointer near its left.
            let menus = dark[width * 19 + 64..width * 20].iter().all(|dot| *dot);
            println!("{} on a {}: {black}% of it black, menu bar {menus}", rom.name, model.name());
            assert!((28..69).contains(&black), "{} on a {}", rom.name, model.name());
            assert!(system.is_none() || menus);
        }
    }
}

/// A program on the SE asks the mouse and the keyboard over the bus, as the ROM does: a command, then the answer's two bytes.
#[test]
fn the_desktop_bus_answers_for_the_keyboard_and_mouse() {
    // Port B's two lines out; the shift register out, the command sent with the lines at 0, then turned round for the two bytes.
    let source = " tst.b $400000\n move.b #$30,$efe1fe\n move.b #$30,$efe5fe\n moveq #$3c,d0\n bsr.s ask\n move.w d1,$1000.w\n moveq #$2c,d0\n bsr.s ask\n move.w d1,$1002.w\n moveq #$2f,d0\n bsr.s ask\n move.w d1,$1004.w\n bra.s here\n\
        ask: move.b #$1c,$eff7fe\n move.b d0,$eff5fe\n move.b #0,$efe1fe\n bsr.s done\n move.b #$0c,$eff7fe\n tst.b $eff5fe\n\
        move.b #$10,$efe1fe\n bsr.s done\n move.b $eff5fe,d1\n lsl.w #8,d1\n move.b #$20,$efe1fe\n bsr.s done\n move.b $eff5fe,d1\n move.b #$30,$efe1fe\n rts\n\
        done: btst #2,$effbfe\n beq.s done\n rts"
        .replace("        ask:", "ask:")
        .replace("        done:", "done:");
    let mut mac = Mac::new(Model::Se, &rom(&source), 1024, None, 0, None);
    mac.move_mouse(5, -3);
    mac.hold_button(true);
    mac.key(keys::LEFT, true);
    (0..10).for_each(|_| mac.frame());
    assert_eq!(mac.board.peek_word(0x1000), 0x7D85, "the button down, three up and five right");
    assert_eq!(mac.board.peek_word(0x1002), 0x3BFF, "the left arrow, and nothing else");
    assert_eq!(mac.board.peek_word(0x1004), 0x6201, "which device it is");
}
