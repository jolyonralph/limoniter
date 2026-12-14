use super::*;

/// A kernel made for the tests (the Atom's own can't be committed): the 8255 set up, the text screen cleared and a
/// title on it in the 6847's codes, then for ever: the keyboard scanned (the first row with a key down kept at &71, its keys
/// at &72), SHIFT kept at &73, the speaker clicked, the field sync's falls counted at &70, and OSRDCH at &FFE3
/// called as BASIC's prompt does.
const TEST_KERNEL: &str = "
        org $F000
reset   sei
        cld
        ldx #$FF
        txs
        lda #$8A
        sta $B003
        lda #$00
        sta $B000
        ldx #0
        lda #$20
clear   sta $8000,x
        sta $8100,x
        inx
        bne clear
title   lda text,x
        beq main
        cmp #$40
        bcc plain
        sec
        sbc #$40
plain   sta $8000,x
        inx
        bne title
main    ldx #0
scan    stx $B000
        lda $B001
        and #$3F
        cmp #$3F
        bne found
        inx
        cpx #10
        bne scan
        lda #$FF
        sta $71
        jmp shift
found   eor #$3F
        sta $72
        stx $71
shift   lda $B001
        and #$80
        sta $73
        lda #$00
        sta $B000
        lda $74
        eor #$01
        sta $74
        ora #$04
        sta $B003
sync    lda $B002
        and #$80
        cmp $75
        beq same
        sta $75
        cmp #$00
        bne same
        inc $70
same    jsr $FFE3
        jmp main
text    text \"ATOM TEST>\"
        byte 0
        org $FFE3
        rts
        org $FFFA
        word reset, reset, reset
";

fn atom() -> Atom {
    let kernel = crate::bbc_machine::tests::assemble(TEST_KERNEL, 0xF000);
    assert_eq!(kernel.len(), 4096);
    Atom::new(vec![0xFF; 4096], Some(kernel), None, None)
}

fn frames(atom: &mut Atom, n: usize) {
    for _ in 0..n {
        atom.frame().unwrap();
    }
}

#[test]
fn the_test_kernel_shows_its_title_in_green() {
    let mut atom = atom();
    frames(&mut atom, 3);
    assert_eq!(atom.screen_text()[0], "ATOM TEST>");
    assert_eq!(atom.screen_text()[1], "", "the rest cleared to spaces");
    let (width, height, pixels) = atom.picture();
    assert_eq!((width, height), (crate::mc6847::WIDTH, crate::mc6847::HEIGHT));
    assert!(pixels.chunks(4).any(|p| p == [0x30, 0xD2, 0x00, 0xFF]), "green letters");
    assert!(atom.at_prompt);
}

#[test]
fn the_keyboard_is_read_through_the_8255() {
    let mut atom = atom();
    frames(&mut atom, 2);
    assert_eq!(atom.sys.ram[0x71], 0xFF, "nothing down");
    atom.pc_key(eframe::egui::Key::A, true);
    frames(&mut atom, 2);
    assert_eq!((atom.sys.ram[0x71], atom.sys.ram[0x72]), (6, 0x08), "A is row 6, bit 3");
    atom.pc_key(eframe::egui::Key::A, false);
    atom.modifiers(true, false);
    frames(&mut atom, 2);
    assert_eq!((atom.sys.ram[0x71], atom.sys.ram[0x73]), (0xFF, 0), "SHIFT has its own line, low when down");
    atom.release_all();
    atom.type_text("*");
    frames(&mut atom, 1);
    assert_eq!((atom.sys.ram[0x71], atom.sys.ram[0x72], atom.sys.ram[0x73]), (3, 0x04, 0), ": with SHIFT");
}

#[test]
fn the_field_sync_falls_sixty_times_a_second() {
    let mut atom = atom();
    frames(&mut atom, 3);
    let before = atom.sys.ram[0x70];
    frames(&mut atom, 60);
    assert_eq!(atom.sys.ram[0x70].wrapping_sub(before), 60);
}

#[test]
fn the_speaker_clicks_with_port_c() {
    let mut atom = atom();
    frames(&mut atom, 5);
    let heard = &atom.heard[atom.heard.len() - 1000..];
    assert!(heard.iter().any(|x| *x > 0.05) && heard.iter().any(|x| *x < -0.05));
    // Bit set and reset on port C.
    atom.sys.write(0xB003, 0x07);
    assert_ne!(atom.sys.peek(0xB002) & 0x08, 0, "CSS set");
    atom.sys.write(0xB003, 0x06);
    assert_eq!(atom.sys.peek(0xB002) & 0x08, 0);
}

#[test]
fn port_a_chooses_the_6847s_mode() {
    let mut atom = atom();
    atom.sys.write(0xB000, 0xF0);
    assert_eq!(atom.sys.mode(), crate::mc6847::Mode { graphics: true, gm: 7, css: false });
    atom.sys.write(0xB000, 0x00);
    assert!(!atom.sys.mode().graphics);
}

#[test]
fn a_basic_program_is_put_in_the_text_space_and_run() {
    let mut atom = atom();
    let program = program(&["10 PRINT \"HELLO\"", "20 END"]).unwrap();
    assert_eq!(&program[..4], &[0x0D, 0x00, 0x0A, b' ']);
    assert!(program.ends_with(&[0x0D, 0xFF]));
    let file = atm("hello", TEXT_START, BASIC_RUN, &program);
    let run = crate::running::Runnable::from_file("hello.atm", file).expect("an Atom program");
    assert_eq!(run.machine, crate::running::Machine::Atom);
    atom.load_run(&run).unwrap();
    frames(&mut atom, 2);
    assert_eq!(&atom.sys.ram[0x2900..0x2900 + program.len()], &program[..]);
    assert!(atom.typing(), "RUN is typed");
    // Machine code is LINKed.
    let mut atom = self::atom();
    atom.load_run(&crate::running::Runnable::from_file("code.atm", atm("code", 0x3000, 0x3000, &[0x60])).unwrap()).unwrap();
    frames(&mut atom, 2);
    assert_eq!(atom.sys.ram[0x3000], 0x60);
}

#[test]
fn atm_files_and_listings() {
    let file = atm("my game.bas", 0x2900, 0xC2B2, &[1, 2, 3]);
    assert_eq!(read_atm(&file), Ok(("MYGAME".to_string(), 0x2900, 0xC2B2, vec![1, 2, 3])));
    assert!(read_atm(&file[..23]).is_err());
    assert!(program(&["PRINT 1"]).is_err(), "a line needs its number");
    let run = crate::running::Runnable::from_listing(&["10 P.\"HI\""], crate::basic::Machine::Atom, "hi").unwrap();
    assert_eq!((run.machine, run.format, run.name.as_str()), (crate::running::Machine::Atom, crate::running::Format::Atm, "hi.atm"));
}

/// Writes the test kernel as an 8K ROM (BASIC's half empty) to the folder `LIMONITER_TEST_ROMS_OUT` names, for
/// pictures of the panel: it passes as "another edition" of the Atom's BASIC and kernel.
#[test]
#[ignore = "writes a file, for pictures"]
fn write_the_test_kernel_for_pictures() {
    let Some(folder) = std::env::var_os("LIMONITER_TEST_ROMS_OUT") else { return };
    let mut rom = vec![0xFF; 4096];
    rom.extend(crate::bbc_machine::tests::assemble(TEST_KERNEL, 0xF000));
    assert_eq!(crate::acorn_roms::identify(crate::acorn_roms::Part::AtomBasic, &rom), Ok("another edition"));
    std::fs::write(std::path::Path::new(&folder).join("atom-test.rom"), rom).unwrap();
}
