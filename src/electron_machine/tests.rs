use super::*;

/// An operating system made for the tests (the Electron's own can't be committed): mode 4 with its screen at
/// &5800 and a white pen 8, a lit byte at the screen's start, the RTC interrupt counted at &70, a tone, and then
/// the keyboard (paged in as ROM 8) scanned for ever, the first line with a key down kept at &71 (its line in the
/// top four bits, its keys in the bottom), calling OSWORD 0 at &FFF1 each time round as BASIC's prompt does.
const TEST_OS: &str = "
        org $C000
reset   sei
        cld
        ldx #$FF
        txs
        lda #$00
        sta $FE02
        lda #$2C
        sta $FE03
        lda #$BB
        sta $FE08
        lda #$FB
        sta $FE09
        lda #$20
        sta $FE06
        lda #$22
        sta $FE07
        lda #$FF
        sta $5800
        lda #$08
        sta $FE05
        lda #$08
        sta $FE00
        lda #$0E
        sta $18
        cli
main    ldx #0
scan    lda lows,x
        sta $80
        lda highs,x
        sta $81
        ldy #0
        lda ($80),y
        and #$0F
        bne found
        inx
        cpx #14
        bne scan
        lda #0
        sta $71
        jmp prompt
found   sta $72
        txa
        asl
        asl
        asl
        asl
        ora $72
        sta $71
prompt  lda #0
        jsr $FFF1
        jmp main
irq     pha
        lda $FE00
        and #$08
        beq notrtc
        inc $70
notrtc  lda #$28
        sta $FE05
        pla
        rti
banner  text \"Acorn Electron test\"
lows    byte $FE,$FD,$FB,$F7,$EF,$DF,$BF,$7F,$FF,$FF,$FF,$FF,$FF,$FF
highs   byte $BF,$BF,$BF,$BF,$BF,$BF,$BF,$BF,$BE,$BD,$BB,$B7,$AF,$9F
        org $FFF1
        rts
        org $FFFA
        word irq, reset, irq
";

pub(crate) fn electron() -> Electron {
    let os = crate::bbc_machine::tests::assemble(TEST_OS, 0xC000);
    Electron::new(os, Some(vec![0xFF; 16384]), None)
}

fn frames(electron: &mut Electron, n: usize) {
    for _ in 0..n {
        electron.frame().unwrap();
    }
}

#[test]
fn the_test_os_draws_mode_4_through_the_palette() {
    let mut electron = electron();
    frames(&mut electron, 3);
    assert_eq!(electron.mode(), 4);
    let (width, height, pixels) = electron.picture();
    assert_eq!((width, height), (WIDTH, HEIGHT));
    // The lit byte: eight mode 4 pixels, sixteen of the picture's, at the drawn area's top left.
    let white: Vec<usize> = pixels.chunks(4).enumerate().filter(|(_, p)| *p == [255, 255, 255, 255]).map(|(i, _)| i).collect();
    assert_eq!(white.len(), 16, "{white:?}");
    assert_eq!(white[0], TOP * WIDTH + LEFT);
    assert!(electron.at_prompt);
}

#[test]
fn the_rtc_interrupts_once_a_frame() {
    let mut electron = electron();
    frames(&mut electron, 5);
    let before = electron.sys.ram[0x70];
    frames(&mut electron, 50);
    let counted = electron.sys.ram[0x70].wrapping_sub(before);
    assert!((49..=51).contains(&counted), "{counted}");
}

#[test]
fn keys_are_read_through_rom_page_8() {
    let mut electron = electron();
    frames(&mut electron, 3);
    assert_eq!(electron.sys.ram[0x71], 0);
    electron.pc_key(eframe::egui::Key::Z, true);
    frames(&mut electron, 2);
    assert_eq!(electron.sys.ram[0x71], 0xC8, "Z is line 12, bit 3");
    electron.release_all();
    electron.pc_key(eframe::egui::Key::Z, false);
    electron.type_text("\r");
    frames(&mut electron, 1);
    assert_eq!(electron.sys.ram[0x71], 0x14, "RETURN is line 1, bit 2");
}

#[test]
fn the_ula_makes_a_square_wave() {
    let mut electron = electron();
    frames(&mut electron, 5);
    let heard = &electron.heard[electron.heard.len() - 2000..];
    assert!(heard.iter().any(|x| *x > 0.2) && heard.iter().any(|x| *x < -0.2));
    // 1 MHz over 32 times 33: about 947 Hz, so about 21 changes in 1,000 samples at 44.1 kHz... at least a few.
    let changes = heard.windows(2).filter(|w| (w[0] > 0.0) != (w[1] > 0.0)).count();
    assert!((60..=120).contains(&changes), "{changes} changes in 2,000 samples");
}

#[test]
fn ram_is_slow_and_held_off_while_modes_0_to_3_are_drawn() {
    let mut electron = electron();
    // Mode 4: a RAM access waits for the 1 MHz clock only.
    let before = electron.sys.clock;
    electron.sys.read(0x1000);
    assert!(electron.sys.clock - before <= 2);
    // ROM runs at 2 MHz.
    let before = electron.sys.clock;
    electron.sys.read(0xC000);
    assert_eq!(electron.sys.clock - before, 1);
    // Mode 0, at the start of a drawn line: the access waits for the line's drawn part to end.
    electron.sys.write(0xFE07, 0x00);
    while electron.sys.clock % FRAME_CYCLES != 10 * LINE_CYCLES {
        electron.sys.cycle();
    }
    let before = electron.sys.clock;
    electron.sys.read(0x1000);
    assert!(electron.sys.clock - before >= DRAWN_CYCLES, "{}", electron.sys.clock - before);
}

#[test]
fn rom_pages_8_to_11_are_left_only_for_12_to_15() {
    let mut electron = electron();
    electron.sys.write(0xFE05, 10);
    assert_eq!(electron.sys.page, 10);
    electron.sys.write(0xFE05, 3);
    assert_eq!(electron.sys.page, 10, "not straight to page 3");
    electron.sys.write(0xFE05, 12);
    electron.sys.write(0xFE05, 3);
    assert_eq!(electron.sys.page, 3);
    // BASIC is paged in as 10 or 11.
    electron.sys.write(0xFE05, 12);
    electron.sys.write(0xFE05, 11);
    assert_eq!(electron.sys.peek(0x8000), 0xFF);
}

#[test]
fn the_tape_raises_high_tone_and_hands_over_bytes() {
    let mut electron = electron();
    let uef = crate::bbc_tape::tests::uef(&[(0x0110, 100u16.to_le_bytes().to_vec()), (0x0100, vec![0x2A])]);
    electron.sys.tape = Some(Tape::from_uef(&uef).unwrap());
    electron.sys.write(0xFE07, 0x40);
    electron.tape(0.001);
    assert_ne!(electron.sys.status & HIGH_TONE, 0);
    electron.tape(0.1);
    assert_ne!(electron.sys.status & RECEIVE_FULL, 0);
    assert_eq!(electron.sys.read(0xFE04), 0x2A);
    assert_eq!(electron.sys.status & RECEIVE_FULL, 0, "reading the data clears it");
}

#[test]
fn a_basic_program_is_put_at_page_at_the_prompt() {
    let mut electron = electron();
    let program = crate::basic_more::tokenise_bbc(&["10 PRINT 1"]).unwrap();
    electron.load = Load::Basic(program.clone());
    frames(&mut electron, 2);
    assert_eq!(&electron.sys.ram[0x0E00..0x0E00 + program.len()], &program[..]);
    assert!(electron.typing());
}

#[test]
fn characters_are_typed_with_the_electrons_keys() {
    assert_eq!(keys_for('a', true), Some(vec![SHIFT, Key(12, 2)]));
    assert_eq!(keys_for('A', true), Some(vec![Key(12, 2)]));
    assert_eq!(keys_for('"', true), Some(vec![SHIFT, Key(11, 0)]));
    assert_eq!(keys_for('@', true), Some(vec![SHIFT, Key(3, 0)]));
    assert_eq!(keys_for('^', true), Some(vec![CTRL, Key(1, 0)]));
}

/// Writes the test OS as a 32K ROM (BASIC's half empty) to the folder `LIMONITER_TEST_ROMS_OUT` names, for
/// pictures of the panel: it passes as "another edition" of the Electron's MOS.
#[test]
#[ignore = "writes a file, for pictures"]
fn write_the_test_os_for_pictures() {
    let Some(folder) = std::env::var_os("LIMONITER_TEST_ROMS_OUT") else { return };
    let mut rom = vec![0xFF; 16384];
    rom.extend(crate::bbc_machine::tests::assemble(TEST_OS, 0xC000));
    assert_eq!(crate::acorn_roms::identify(crate::acorn_roms::Part::ElectronMos, &rom), Ok("another edition"));
    std::fs::write(std::path::Path::new(&folder).join("electron-test.rom"), rom).unwrap();
}

/// A program put in RAM and run in place of the test OS's loop (its interrupts off), until it sets &90 to &FF (the
/// test OS keeps a pointer at &80).
fn run_program(electron: &mut Electron, source: &str) {
    // The assembler's image runs to the top of memory: only the program's first 1K is put in.
    let code = crate::bbc_machine::tests::assemble(source, 0x2000);
    electron.poke(0x2000, &code[..0x400]);
    electron.cpu.pc = 0x2000;
    for _ in 0..500 {
        electron.frame().unwrap();
        if electron.sys.peek(0x90) == 0xFF {
            return;
        }
    }
    panic!("the program didn't finish");
}

/// Saves six bytes through the ULA's cassette output, as the MOS does: the motor on in output mode (mode 4), a
/// pause of tone, each byte once the transmit register is empty, more tone, and the motor off.
const SAVE_PROGRAM: &str = "
        org $2000
start   sei
        lda #$64
        sta $FE07
        jsr pause
        ldx #0
send    lda $FE00
        and #$20
        beq send
        lda data,x
        sta $FE04
        inx
        cpx #6
        bne send
last    lda $FE00
        and #$20
        beq last
        jsr pause
        lda #$20
        sta $FE07
        lda #$FF
        sta $90
done    jmp done
pause   ldy #0
middle  ldx #0
inner   dex
        bne inner
        dey
        bne middle
        rts
data    byte $2A,$45,$4C,$4B,$0D,$80
";

/// Reads six bytes from the tape with the ULA in input mode, the motor on, to &3000.
const LOAD_PROGRAM: &str = "
        org $2000
start   sei
        lda #$60
        sta $FE07
        ldx #0
wait    lda $FE00
        and #$10
        beq wait
        lda $FE04
        sta $3000,x
        inx
        cpx #6
        bne wait
        lda #$FF
        sta $90
done    jmp done
";

#[test]
fn what_a_program_saves_through_the_ula_is_recorded_and_loads_again() {
    let mut electron = electron();
    frames(&mut electron, 5);
    assert!(!electron.tape_written());
    run_program(&mut electron, SAVE_PROGRAM);
    let uef = electron.written_tape().expect("a tape").uef;
    let pieces = crate::bbc_tape::read_uef(&uef).unwrap();
    let bytes: Vec<u8> = pieces.iter().filter_map(|p| if let crate::bbc_tape::Piece::Byte(b, _) = p { Some(*b) } else { None }).collect();
    assert_eq!(bytes, [0x2A, 0x45, 0x4C, 0x4B, 0x0D, 0x80]);
    assert!(matches!(pieces[0], crate::bbc_tape::Piece::Tone(cycles) if cycles > 100), "tone before: {pieces:?}");
    assert_eq!(crate::running::Runnable::from_file("saved.uef", uef.clone()).unwrap().machine, crate::running::Machine::Electron, "the UEF says it's the Electron's");

    let mut again = self::electron();
    again.sys.tape = Some(Tape::from_uef(&uef).unwrap());
    frames(&mut again, 5);
    run_program(&mut again, LOAD_PROGRAM);
    assert_eq!(&again.memory()[0x3000..0x3006], &[0x2A, 0x45, 0x4C, 0x4B, 0x0D, 0x80]);
}

#[test]
fn the_transmit_register_empties_once_the_byte_has_gone() {
    let mut electron = electron();
    electron.set_tape_fast(false);
    electron.sys.write(0xFE07, 0x64);
    assert_ne!(electron.sys.read(0xFE00) & 0x20, 0, "empty in output mode");
    electron.sys.write(0xFE04, 0x41);
    assert_eq!(electron.sys.read(0xFE00) & 0x20, 0, "full while the byte goes");
    // Ten bits at 1200 baud: 8.3 ms, 16,667 cycles of 2 MHz.
    for _ in 0..16_000 {
        electron.sys.cycle();
    }
    assert_eq!(electron.sys.read(0xFE00) & 0x20, 0);
    for _ in 0..1_000 {
        electron.sys.cycle();
    }
    assert_ne!(electron.sys.read(0xFE00) & 0x20, 0, "and empty again");
}

#[test]
fn a_sideways_rom_is_paged_in_where_it_was_put() {
    let mut electron = Electron::new(vec![0xFF; 16384], Some(vec![0xAA; 16384]), None);
    let mut rom = vec![0x11; 16384];
    rom[9..14].copy_from_slice(b"Hello");
    assert_eq!(electron.sys.add_sideways_rom(rom.clone()), Ok(15));
    assert_eq!(electron.sys.add_sideways_rom(vec![0x22; 8192]), Ok(14));
    electron.sys.page = 15;
    assert_eq!(electron.sys.peek(0x8009), b'H');
    // An 8K ROM is read twice over, as the chip's address lines make it.
    electron.sys.page = 14;
    assert_eq!((electron.sys.peek(0x8000), electron.sys.peek(0xA000)), (0x22, 0x22));
    electron.sys.page = 10;
    assert_eq!(electron.sys.peek(0x8000), 0xAA, "BASIC is where it was");
    electron.sys.page = 13;
    assert_eq!(electron.sys.peek(0x8000), 0xFF, "an empty page");
}

