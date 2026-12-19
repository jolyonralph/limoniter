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

pub(crate) fn atom() -> Atom {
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
    // (Typing starts with a moment of nothing down.)
    atom.type_text("*");
    frames(&mut atom, 7);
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
    // And so is machine code that loads where BASIC's text goes: it starts inside itself.
    let mut atom = self::atom();
    atom.load_run(&crate::running::Runnable::from_file("code.atm", atm("code", 0x2900, 0x2901, &[0xEA, 0x60])).unwrap()).unwrap();
    assert!(matches!(&atom.load, Load::Code { load: 0x2900, exec: 0x2901, .. }));
    assert!(is_basic_file(0x2900, 0x2900, &program) && is_basic_file(0x2900, 0, &[1]) && !is_basic_file(0x3000, 0x3000, &[0x0D]));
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

/// A program put in RAM and run in place of the test kernel's loop, until it sets &80 to &FF.
fn run_program(atom: &mut Atom, source: &str, most_frames: usize) {
    // The assembler's image runs to the top of memory: only the program's first 1K is put in.
    let code = crate::bbc_machine::tests::assemble(source, 0x2000);
    atom.poke(0x2000, &code[..0x400]);
    atom.cpu.pc = 0x2000;
    for _ in 0..most_frames {
        atom.frame().unwrap();
        if atom.sys.ram[0x80] == 0xFF {
            return;
        }
    }
    panic!("the program didn't finish");
}

/// Reads bytes from the tape input (PC5) to &3000 as the Atom's own tones carry them: it times each half wave by
/// counting rounds of a loop (16 µs a round), a long one (1200 Hz) more than 19; a byte starts with a long half
/// wave, a zero bit is eight long ones and a one sixteen short ones. The count of bytes is at &86.
const LOAD_PROGRAM: &str = "
        org $2000
start   ldy #0
byte    jsr half
        cpx #19
        bcc byte
        lda #7
        jsr skip
        lda #8
        sta $83
bit     jsr half
        cpx #19
        bcs zero
        lda #15
        jsr skip
        sec
        bcs store
zero    lda #7
        jsr skip
        clc
store   ror $82
        dec $83
        bne bit
        lda $82
        sta $3000,y
        iny
        cpy $86
        bne byte
        lda #$FF
        sta $80
done    jmp done
half    lda $B002
        and #$20
        sta $84
        ldx #0
hloop   lda $B002
        and #$20
        cmp $84
        bne hdone
        inx
        bne hloop
hdone   rts
skip    sta $85
sloop   jsr half
        dec $85
        bne sloop
        rts
";

/// Sends the bytes at &3000 (as many as &86 says) through the tone output, as the Atom saves: half a second of
/// leader, then each byte a start bit, its bits from the lowest and two stop bits; a one is PC0 and PC1 set,
/// letting the 2.4 kHz clock through for 3.3 ms, a zero four waves of 1200 Hz made by turning PC0 on and off.
const SAVE_PROGRAM: &str = "
        org $2000
start   lda #150
        sta $87
lead    jsr one
        dec $87
        bne lead
        ldx #0
next    lda $3000,x
        jsr send
        inx
        cpx $86
        bne next
        lda #30
        sta $87
trail   jsr one
        dec $87
        bne trail
        lda #$00
        sta $B002
        lda #$FF
        sta $80
done    jmp done
send    sta $82
        jsr zero
        lda #8
        sta $83
sbit    lsr $82
        bcc s0
        jsr one
        jmp snext
s0      jsr zero
snext   dec $83
        bne sbit
        jsr one
        jsr one
        rts
one     lda #$03
        sta $B002
        lda #8
        sta $88
oloop   jsr wait
        dec $88
        bne oloop
        rts
zero    lda #4
        sta $88
zloop   lda #$01
        sta $B002
        jsr wait
        lda #$00
        sta $B002
        jsr wait
        dec $88
        bne zloop
        rts
wait    ldy #80
wloop   dey
        bne wloop
        rts
";

/// A short program's blocks, all their bytes one after another.
fn tape_bytes() -> (Vec<u8>, Vec<u8>) {
    let atm = atm("T", 0x3400, 0x3400, &[0xA9, 0x2A, 0x60]);
    let (header, body) = crate::atom_tape::blocks("T", 0x3400, 0x3400, &[0xA9, 0x2A, 0x60]).remove(0);
    (atm, [header, body].concat())
}

#[test]
fn an_atm_played_as_the_atoms_tones_is_read_through_pc5() {
    let (atm, bytes) = tape_bytes();
    let mut atom = atom();
    frames(&mut atom, 3);
    atom.insert_tape_file("prog.atm", &atm).unwrap();
    assert_eq!(atom.tape_playing(), Some(false), "it goes in stopped");
    atom.play_tape(true);
    atom.sys.ram[0x86] = bytes.len() as u8;
    run_program(&mut atom, LOAD_PROGRAM, 60 * 20);
    assert_eq!(&atom.sys.ram[0x3000..0x3000 + bytes.len()], &bytes[..]);
    assert!(atom.status().is_some_and(|s| s.contains("playing")));
}

#[test]
fn a_recording_of_an_atom_tape_is_heard_the_same() {
    let (atm, bytes) = tape_bytes();
    let wav = crate::atom_tape::tests::wav(&crate::atom_tape::Signal::from_atm(&atm).unwrap());
    let mut atom = atom();
    frames(&mut atom, 3);
    atom.insert_tape_file("recording.wav", &wav).unwrap();
    atom.play_tape(true);
    atom.sys.ram[0x86] = bytes.len() as u8;
    run_program(&mut atom, LOAD_PROGRAM, 60 * 20);
    assert_eq!(&atom.sys.ram[0x3000..0x3000 + bytes.len()], &bytes[..]);
    assert!(atom.insert_tape_file("noise.wav", &wav[..3000]).is_err());
}

#[test]
fn what_the_atom_sends_to_its_tone_output_is_saved_as_its_files() {
    let (atm, bytes) = tape_bytes();
    let mut atom = atom();
    frames(&mut atom, 3);
    assert!(!atom.tape_written());
    atom.sys.ram[0x3000..0x3000 + bytes.len()].copy_from_slice(&bytes);
    atom.sys.ram[0x86] = bytes.len() as u8;
    run_program(&mut atom, SAVE_PROGRAM, 60 * 20);
    assert!(atom.tape_written());
    let tape = atom.written_tape().expect("a tape");
    assert_eq!(tape.files, vec![("T".to_string(), atm.clone())]);
    // The UEF has the bytes at 300 baud and says it's the Atom's; F9 on it loads it as tones.
    let run = crate::running::Runnable::from_file("saved.uef", tape.uef.clone()).unwrap();
    assert_eq!((run.machine, run.format), (crate::running::Machine::Atom, crate::running::Format::Uef));
    let mut again = self::atom();
    again.load_run(&run).unwrap();
    frames(&mut again, 3);
    assert!(again.typing(), "*RUN\"T\" is typed first");
    for _ in 0..200 {
        again.frame().unwrap();
        if again.tape_playing() == Some(true) {
            break;
        }
    }
    assert_eq!(again.tape_playing(), Some(true), "then the tape plays");
}

#[test]
#[ignore = "needs the real ROMs, in a folder named by LIMONITER_ACORN_ROMS"]
fn the_real_atom_saves_a_program_that_loads_again() {
    use crate::acorn_roms::Part;
    let Some(basic) = crate::bbc_machine::tests::real(Part::AtomBasic) else { return };
    let real = || Atom::new(basic.clone(), crate::bbc_machine::tests::real(Part::AtomKernel), crate::bbc_machine::tests::real(Part::AtomFloat), None);
    let mut atom = real();
    atom.load = Load::Basic(program(&["10 PRINT \"SAVED AND LOADED\"", "20 END"]).unwrap());
    for _ in 0..300 {
        atom.frame().unwrap();
        if atom.at_prompt && !atom.typing() {
            break;
        }
    }
    frames(&mut atom, 120);
    // SAVE says RECORD TAPE and waits for a key.
    atom.type_text("SAVE\"PROG\"\r");
    frames(&mut atom, 180);
    atom.type_text("\r");
    frames(&mut atom, 60 * 60);
    let tape = atom.written_tape().unwrap_or_else(|| panic!("nothing saved: {:?}", atom.screen_text()));
    assert_eq!(tape.files.first().map(|f| f.0.as_str()), Some("PROG"));
    // The tape as the Atom made it, then one Limoniter makes of the same file.
    let ours = crate::atom_tape::Signal::from_atm(&tape.files[0].1).unwrap().pieces();
    let ours = crate::media::write::uef::write(&ours, crate::media::write::uef::Target::Atom);
    for (whose, uef) in [("the Atom's", tape.uef), ("ours", ours)] {
        let run = crate::running::Runnable::from_file("prog.uef", uef).unwrap();
        let mut again = real();
        again.load_run(&run).unwrap();
        for _ in 0..60 * 90 {
            again.frame().unwrap();
            if again.screen_text().iter().any(|l| l.contains("SAVED AND LOADED")) {
                break;
            }
        }
        assert!(again.screen_text().iter().any(|l| l.contains("SAVED AND LOADED")), "{whose}, at #{:04X}, {} s, tape {:?}: {:?}", again.cpu.pc, again.sys.clock / 1_000_000, again.sys.tape.as_ref().map(|t| (t.playing, t.ended())), again.screen_text());
    }
}

/// The kernel's OSWRCH looks at the printer's 6522 before it shows a letter: anything but 0 in the bottom of its PCR
/// and it waits for a printer that isn't there, with nothing on the screen.
#[test]
fn the_printers_6522_says_no_printer() {
    assert_eq!(atom().sys.peek(0xB80C) & 0x0E, 0);
}

#[test]
#[ignore = "needs the real ROMs, in a folder named by LIMONITER_ACORN_ROMS"]
fn the_real_atom_starts_and_runs_a_program() {
    use crate::acorn_roms::Part;
    let Some(basic) = crate::bbc_machine::tests::real(Part::AtomBasic) else { return };
    let mut atom = Atom::new(basic, crate::bbc_machine::tests::real(Part::AtomKernel), crate::bbc_machine::tests::real(Part::AtomFloat), None);
    atom.load = Load::Basic(program(&["10 PRINT \"HELLO FROM BASIC\"'", "20 END"]).unwrap());
    frames(&mut atom, 400);
    let screen: String = atom.sys.video[..512].iter().map(|b| b & 0x3F).map(|b| char::from(if b < 32 { b + 64 } else { b })).collect();
    assert!(screen.contains("ACORN ATOM") && screen.contains("HELLO FROM BASIC"), "{screen}");
}
