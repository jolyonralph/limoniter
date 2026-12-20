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
    assert!(mac.stops.paused && mac.cpu.state.r[0] == 1);
    mac.set_watched(Vec::new());
    let at = mac.cpu.state.address();
    mac.stops.breakpoints.insert(at);
    mac.carry_on();
    mac.frame();
    assert!(mac.stops.paused && mac.cpu.state.address() == at && mac.cpu.state.r[0] == 2, "{:?}", mac.cpu.state.r);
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
            let black: u32 = mac.board.picture.rows.iter().map(|b| b.count_ones()).sum();
            // A grey desktop is half black; the System has its menu bar over it, with the pointer near its left.
            let menus = mac.board.picture.rows[64 * 19 + 8..64 * 20].iter().all(|b| *b == 0xFF);
            println!("{} on a {}: {black} dots black, menu bar {menus}", rom.name, model.name());
            assert!((50_000..120_000).contains(&black), "{} on a {}", rom.name, model.name());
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
