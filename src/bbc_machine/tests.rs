use super::*;
use crate::bbc_tape::Piece;

/// A MOS made for the tests (the real one can't be committed): it sets the system VIA and the latch, puts the
/// CRTC and ULA in mode 7, writes a title, takes the vertical sync's interrupt (counting at &70), starts a tone,
/// and then scans the keyboard for ever, showing the internal number of a key that's down on the second row,
/// calling OSWORD 0 at &FFF1 each time round as BASIC's prompt does.
pub const TEST_MOS: &str = "
        org $C000
reset   sei
        cld
        ldx #$FF
        txs
        lda #$0F
        sta $FE42
        lda #$7F
        sta $FE43
        ldx #7
latch   txa
        ora #$08
        sta $FE40
        dex
        bpl latch
        lda #$03
        sta $FE40
        ldx #15
crtc    stx $FE00
        lda mode7,x
        sta $FE01
        dex
        bpl crtc
        lda #$4B
        sta $FE20
        ldx #0
title   lda text,x
        beq done
        sta $7C00,x
        inx
        bne title
done    lda #$04
        sta $FE4C
        lda #$7F
        sta $FE4D
        lda #$82
        sta $FE4E
        cli
        lda #$8E
        jsr sound
        lda #$0F
        jsr sound
        lda #$90
        jsr sound
        lda #$0E
        sta $18
main    ldx #$10
scan    stx $FE4F
        lda $FE4F
        bmi down
        inx
        cpx #$80
        bne scan
        lda #$20
        sta $7C28
        sta $7C29
        jmp prompt
down    txa
        and #$7F
        pha
        lsr
        lsr
        lsr
        lsr
        tay
        lda hex,y
        sta $7C28
        pla
        and #$0F
        tay
        lda hex,y
        sta $7C29
prompt  lda #0
        jsr $FFF1
        jmp main
sound   ldx #$FF
        stx $FE43
        sta $FE4F
        lda #$00
        sta $FE40
        nop
        nop
        nop
        nop
        lda #$08
        sta $FE40
        ldx #$7F
        stx $FE43
        rts
irq     pha
        lda $FE4D
        sta $FE4D
        inc $70
        bne irqdone
        inc $71
irqdone pla
        rti
mode7   byte $3F,$28,$33,$24,$1E,$02,$19,$1B,$93,$12,$72,$13,$28,$00,$28,$00
text    text \"BBC TEST>\"
        byte 0
hex     text \"0123456789ABCDEF\"
        org $FFF1
osword  rts
        org $FFFA
        word irq, reset, irq
";

pub fn assemble(source: &str, low: u16) -> Vec<u8> {
    let assembly = crate::asm::assemble(&crate::asm::m6502::M6502, std::path::Path::new("mos.a"), source, &|_| Err(crate::i18n::tr("no").into()));
    assert!(assembly.ok(), "{:?}", assembly.problems.first().map(|p| (&p.message, p.line)));
    assembly.image(i64::from(low), 0x10000)
}

pub fn test_roms() -> Roms {
    let mos = assemble(TEST_MOS, 0xC000);
    assert_eq!(mos.len(), 16384);
    Roms::bbc(mos, vec![0xFF; 16384], None)
}

fn frames(bbc: &mut Bbc, n: usize) {
    for _ in 0..n {
        bbc.frame().unwrap();
    }
}

#[test]
fn the_test_mos_boots_to_its_prompt_in_mode_7() {
    let mut bbc = Bbc::new(Model::B, &test_roms(), None);
    frames(&mut bbc, 10);
    assert_eq!(bbc.screen_text()[0], "BBC TEST>");
    let (width, height, pixels) = bbc.picture();
    assert_eq!((width, height), (crate::bbc_video::TEXT_WIDTH, crate::bbc_video::TEXT_HEIGHT));
    assert!(pixels.chunks(4).any(|p| p == [255, 255, 255, 255]), "white letters");
    assert!(bbc.at_prompt, "it called OSWORD 0");
}

#[test]
fn the_vertical_sync_interrupts_fifty_times_a_second() {
    let mut bbc = Bbc::new(Model::B, &test_roms(), None);
    frames(&mut bbc, 5);
    let before = bbc.sys.peek(0x70);
    frames(&mut bbc, 50);
    let counted = bbc.sys.peek(0x70).wrapping_sub(before);
    assert!((49..=51).contains(&counted), "{counted} interrupts in 50 frames");
}

#[test]
fn keys_are_read_through_the_system_via() {
    let mut bbc = Bbc::new(Model::B, &test_roms(), None);
    frames(&mut bbc, 5);
    assert_eq!(bbc.screen_text()[1], "");
    bbc.pc_key(eframe::egui::Key::Z, true);
    frames(&mut bbc, 2);
    assert_eq!(bbc.screen_text()[1], "61", "Z is internal key &61");
    bbc.pc_key(eframe::egui::Key::Z, false);
    bbc.modifiers(false, true);
    frames(&mut bbc, 2);
    assert_eq!(bbc.screen_text()[1], "", "CTRL is on row 0, which the scan doesn't look at");
    bbc.release_all();
    // Typing presses each key in turn.
    bbc.type_text("Q");
    frames(&mut bbc, 2);
    assert_eq!(bbc.screen_text()[1], "10");
    frames(&mut bbc, 5);
    assert_eq!(bbc.screen_text()[1], "");
    assert!(!bbc.typing());
}

#[test]
fn the_sound_chip_is_written_through_the_slow_data_bus() {
    let mut bbc = Bbc::new(Model::B, &test_roms(), None);
    frames(&mut bbc, 10);
    let heard = &bbc.heard[bbc.heard.len() - 4410..];
    let (low, high) = heard.iter().fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(*x), h.max(*x)));
    assert!(high - low > 0.1, "a tone is heard: {low} to {high}");
}

#[test]
fn a_basic_program_is_put_at_page_and_run_at_the_prompt() {
    let mut bbc = Bbc::new(Model::B, &test_roms(), None);
    let program = crate::basic_more::tokenise_bbc(&["10 PRINT \"HELLO\""]).unwrap();
    bbc.load = Load::Basic(program.clone());
    frames(&mut bbc, 3);
    assert_eq!(&bbc.memory_vec()[0x0E00..0x0E00 + program.len()], &program[..]);
    let top = 0x0E00 + program.len() as u16;
    assert_eq!(u16::from_le_bytes([bbc.sys.peek(0x12), bbc.sys.peek(0x13)]), top, "TOP");
    assert_eq!(u16::from_le_bytes([bbc.sys.peek(0x00), bbc.sys.peek(0x01)]), top, "LOMEM");
    assert!(bbc.typing(), "RUN is being typed");
    frames(&mut bbc, 30);
    assert!(!bbc.typing());
}

#[test]
fn the_one_megahertz_bus_slows_the_6502() {
    let mut bbc = Bbc::new(Model::B, &test_roms(), None);
    let before = bbc.sys.clock;
    bbc.sys.read(0x2000);
    assert_eq!(bbc.sys.clock - before, 1, "RAM at 2 MHz");
    for _ in 0..2 {
        let before = bbc.sys.clock;
        bbc.sys.read(0xFE40);
        let took = bbc.sys.clock - before;
        assert!(took == 2 || took == 3, "the system VIA at 1 MHz: {took}");
    }
    let before = bbc.sys.clock;
    bbc.sys.write(0xFE20, 0x4B);
    assert_eq!(bbc.sys.clock - before, 1, "the Video ULA keeps up");
}

#[test]
fn the_model_a_has_16k_and_no_user_via() {
    let mut a = Bbc::new(Model::A, &test_roms(), None);
    a.sys.write(0x4123, 0x5A);
    assert_eq!(a.sys.peek(0x0123), 0x5A, "16K seen twice");
    assert_eq!(a.sys.read(0xFE6E), 0xFE, "nothing at the user VIA");
    frames(&mut a, 10);
    assert_eq!(a.screen_text()[0], "BBC TEST>", "mode 7's screen at &3C00 is the same RAM");
    let mut b = Bbc::new(Model::B, &test_roms(), None);
    b.sys.write(0xFE6E, 0x82);
    assert_eq!(b.sys.read(0xFE6E), 0x82, "the B's user VIA");
}

#[test]
fn the_screen_size_comes_from_the_latch() {
    assert_eq!(screen_size(0x00), 0x4000);
    assert_eq!(screen_size(0x20), 0x5000, "modes 0 to 2's 20K");
    assert_eq!(screen_size(0x10), 0x2000);
    assert_eq!(screen_size(0x30), 0x2800);
}

#[test]
fn the_master_has_shadow_and_sideways_ram_and_its_clock() {
    let mut roms = test_roms();
    roms.banks.push((12, vec![0xEE; 16384]));
    let mut master = Bbc::new(Model::Master, &roms, None);
    // Shadow RAM, for the CPU with ACCCON's X.
    master.sys.write(0x3000, 1);
    master.sys.write(0xFE34, 0x04);
    assert_eq!(master.sys.read(0x3000), 0);
    master.sys.write(0x3000, 2);
    master.sys.write(0xFE34, 0x00);
    assert_eq!(master.sys.read(0x3000), 1);
    // Sideways RAM in bank 4, ROM in bank 12, ANDY with ROMSEL's bit 7, HAZEL with ACCCON's Y.
    master.sys.write(0xFE30, 4);
    master.sys.write(0x8000, 0x44);
    assert_eq!(master.sys.read(0x8000), 0x44);
    master.sys.write(0xFE30, 12);
    assert_eq!(master.sys.read(0x8000), 0xEE);
    master.sys.write(0xFE30, 0x8C);
    master.sys.write(0x8000, 0x99);
    assert_eq!(master.sys.read(0x8000), 0x99);
    assert_eq!(master.sys.read(0x9000), 0xEE);
    master.sys.write(0xFE34, 0x08);
    master.sys.write(0xC000, 0x77);
    assert_eq!(master.sys.read(0xC000), 0x77);
    master.sys.write(0xFE34, 0x00);
    assert_eq!(master.sys.read(0xC000), 0x78, "the MOS again (the test MOS starts SEI, CLD: $78)");
    // The CMOS RAM through the system VIA: address 19 (the language and filing system byte) read back.
    let via = |m: &mut Bbc, register: u16, value: u8| m.sys.write(0xFE40 + register, value);
    via(&mut master, 2, 0xFF);
    via(&mut master, 3, 0xFF);
    via(&mut master, 0, 0x40 | 0x80);
    via(&mut master, 1, 19);
    via(&mut master, 0, 0x40);
    via(&mut master, 3, 0x00);
    via(&mut master, 0, 0x40 | 0x08 | 1);
    via(&mut master, 0, 0x40 | 0x08 | 2);
    assert_eq!(master.sys.read(0xFE4F), 0xC9, "BASIC in bank 12, the DFS in bank 9");
}

/// A held key interrupts again each time the keyboard's scan comes round to it, until it's let go (the Advanced User
/// Guide, pages 306 and 307).
#[test]
fn a_held_key_goes_on_interrupting() {
    let mut bbc = Bbc::new(Model::B, &test_roms(), None);
    let sys = &mut bbc.sys;
    sys.write(0xFE42, 0x0F);
    sys.write(0xFE40, 0x0B); // the latch's bit 3: the keyboard scans itself
    sys.write(0xFE4C, 0x04); // CA2 on its rising edge
    let round = |sys: &mut System| {
        sys.write(0xFE4D, 0x01);
        for _ in 0..64 {
            sys.cycle();
        }
        sys.sys_via.ifr & 1
    };
    assert_eq!(round(sys), 0, "nothing's down");
    sys.keys[1] = 0x02;
    sys.keyboard();
    for _ in 0..3 {
        assert_eq!(round(sys), 1, "down");
    }
    sys.keys[1] = 0;
    sys.keyboard();
    round(sys);
    assert_eq!(round(sys), 0, "let go");
}

/// The real ROMs, from the folder `LIMONITER_ACORN_ROMS` names (b2's or MAME's), if they're there.
pub fn real(part: crate::acorn_roms::Part) -> Option<Vec<u8>> {
    std::env::var_os("LIMONITER_ACORN_ROMS")?;
    crate::acorn_roms::rom(part).and_then(Result::ok)
}

fn real_bbc(dfs: bool) -> Option<Bbc> {
    use crate::acorn_roms::Part;
    let roms = Roms::bbc(real(Part::BbcMos)?, real(Part::Basic)?, if dfs { real(Part::BbcDfs) } else { None });
    Some(Bbc::new(Model::B, &roms, None))
}

/// Runs until BASIC's prompt, or gives up.
fn to_prompt(bbc: &mut Bbc) {
    for _ in 0..300 {
        bbc.frame().unwrap();
        if bbc.at_prompt && !bbc.typing() {
            break;
        }
    }
}

#[test]
#[ignore = "needs the real ROMs, in a folder named by LIMONITER_ACORN_ROMS"]
fn the_real_mos_boots_to_basic_and_runs_a_program() {
    let Some(mut bbc) = real_bbc(false) else { return };
    to_prompt(&mut bbc);
    let screen = bbc.screen_text();
    assert!(screen.iter().any(|l| l == "BBC Computer 32K"), "{screen:?}");
    assert!(screen.iter().any(|l| l == "BASIC"), "{screen:?}");
    assert!(screen.iter().any(|l| l == ">"), "{screen:?}");
    bbc.type_text("PRINT 6*7\r");
    frames(&mut bbc, 100);
    assert!(bbc.screen_text().iter().any(|l| l.trim() == "42"), "{:?}", bbc.screen_text());
    // A listing put at PAGE and RUN.
    let mut bbc = real_bbc(false).unwrap();
    bbc.load = Load::Basic(crate::basic_more::tokenise_bbc(&["10 FOR I=1 TO 3", "20 PRINT \"LINE \";I", "30 NEXT"]).unwrap());
    to_prompt(&mut bbc);
    frames(&mut bbc, 100);
    let screen = bbc.screen_text();
    assert!(screen.iter().any(|l| l == "LINE 3"), "{screen:?}");
}

#[test]
#[ignore = "needs the real ROMs, in a folder named by LIMONITER_ACORN_ROMS"]
fn the_real_dfs_boots_a_disc_made_from_a_listing() {
    let Some(mut bbc) = real_bbc(true) else { return };
    assert!(bbc.has_disc_drive(), "a 1770 DFS was found");
    let program = crate::basic_more::tokenise_bbc(&["10 PRINT \"FROM THE DISC\""]).unwrap();
    let disc = crate::running::bbc_disc("hello", &program);
    bbc.insert_disc(crate::bbc_disc::Image::new(disc, false));
    bbc.boot_disc();
    for _ in 0..500 {
        bbc.frame().unwrap();
        if bbc.screen_text().iter().any(|l| l == "FROM THE DISC") {
            break;
        }
    }
    assert!(bbc.screen_text().iter().any(|l| l == "FROM THE DISC"), "{:?}", bbc.screen_text());
}

#[test]
#[ignore = "needs the real ROMs, in a folder named by LIMONITER_ACORN_ROMS"]
fn the_real_master_boots() {
    use crate::acorn_roms::Part;
    let Some(mos) = real(Part::MasterMos) else { return };
    let roms = Roms::master(mos, real(Part::MasterBasic), real(Part::MasterTerminal), real(Part::MasterDfs), real(Part::MasterAdfs), real(Part::MasterView));
    let mut master = Bbc::new(Model::Master, &roms, None);
    to_prompt(&mut master);
    let screen = master.screen_text();
    assert!(screen.iter().any(|l| l == "Acorn MOS"), "{screen:?}");
    assert!(screen.iter().any(|l| l == "Acorn 1770 DFS"), "{screen:?}");
    assert!(screen.iter().any(|l| l == ">"), "{screen:?}");
    master.type_text("PRINT 6*7\r");
    frames(&mut master, 100);
    assert!(master.screen_text().iter().any(|l| l.trim() == "42"), "{:?}", master.screen_text());
}

#[test]
#[ignore = "needs the real ROMs, in a folder named by LIMONITER_ACORN_ROMS"]
fn the_real_mos_loads_a_program_from_tape() {
    let Some(mut bbc) = real_bbc(false) else { return };
    let program = crate::basic_more::tokenise_bbc(&["10 PRINT \"FROM THE TAPE\""]).unwrap();
    let uef = crate::bbc_tape::tests::uef(&[(0x0110, 1500u16.to_le_bytes().to_vec()), (0x0100, crate::bbc_tape::tests::cfs_block("HELLO", 0xFFFF_0E00, 0xFFFF_8023, 0, &program, true)), (0x0110, 1500u16.to_le_bytes().to_vec())]);
    bbc.insert_tape(Tape::from_uef(&uef).unwrap());
    bbc.load = Load::Type("CHAIN \"\"\r".into());
    for _ in 0..1500 {
        bbc.frame().unwrap();
        if bbc.screen_text().iter().any(|l| l == "FROM THE TAPE") {
            break;
        }
    }
    assert!(bbc.screen_text().iter().any(|l| l == "FROM THE TAPE"), "{:?}", bbc.screen_text());
}

/// Bytes the tape tests save: a little of everything.
const SAVED: [u8; 6] = [0x2A, 0x41, 0x00, 0xFF, 0x0D, 0x55];

/// A program put in RAM and run in place of the MOS's loop (its interrupts off): it runs until it sets &80 to &FF.
fn run_program(bbc: &mut Bbc, source: &str) {
    // The assembler's image runs to the top of memory: only the program's first 1K is put in.
    let code = assemble(source, 0x2000);
    bbc.poke(0x2000, &code[..0x400]);
    bbc.cpu.pc = 0x2000;
    for _ in 0..500 {
        bbc.frame().unwrap();
        if bbc.sys.peek(0x80) == 0xFF {
            return;
        }
    }
    panic!("the program didn't finish");
}

/// Saves `SAVED` as the cassette filing system would, through the ACIA and serial ULA: the motor on, a third of a
/// second of tone, the bytes (each when the ACIA's register is empty), a little tone after, and the motor off.
const SAVE_PROGRAM: &str = "
        org $2000
start   sei
        lda #$03
        sta $FE08
        lda #$15
        sta $FE08
        lda #$85
        sta $FE10
        jsr pause
        ldx #0
send    lda $FE08
        and #$02
        beq send
        lda data,x
        sta $FE09
        inx
        cpx #6
        bne send
last    lda $FE08
        and #$02
        beq last
        jsr pause
        lda #$05
        sta $FE10
        lda #$FF
        sta $80
done    jmp done
pause   lda #3
        sta $81
outer   ldy #0
middle  ldx #0
inner   dex
        bne inner
        dey
        bne middle
        dec $81
        bne outer
        rts
data    byte $2A,$41,$00,$FF,$0D,$55
";

/// Reads six bytes from the tape through the ACIA, as they come, to &3000.
const LOAD_PROGRAM: &str = "
        org $2000
start   sei
        lda #$03
        sta $FE08
        lda #$15
        sta $FE08
        lda #$85
        sta $FE10
        ldx #0
wait    lda $FE08
        and #$01
        beq wait
        lda $FE09
        sta $3000,x
        inx
        cpx #6
        bne wait
        lda #$FF
        sta $80
done    jmp done
";

#[test]
fn what_a_program_saves_to_tape_is_recorded_and_loads_again() {
    let mut bbc = Bbc::new(Model::B, &test_roms(), None);
    frames(&mut bbc, 5);
    assert!(!bbc.tape_written() && bbc.written_tape().is_none(), "nothing yet");
    run_program(&mut bbc, SAVE_PROGRAM);
    assert!(bbc.tape_written());
    let uef = bbc.written_tape().expect("a tape").uef;
    let pieces = crate::bbc_tape::read_uef(&uef).unwrap();
    let bytes: Vec<u8> = pieces.iter().filter_map(|p| if let Piece::Byte(b, _) = p { Some(*b) } else { None }).collect();
    assert_eq!(bytes, SAVED);
    // The tone before the bytes is the time the program waited with the motor on: three pauses of 256 x 256 loops.
    let Piece::Tone(cycles) = pieces[0] else { panic!("tone first: {pieces:?}") };
    assert!((900..1300).contains(&cycles), "{cycles} cycles of 2400 Hz");
    assert!(matches!(pieces.last(), Some(Piece::Tone(_))), "and tone after");
    assert_eq!(pieces.iter().filter(|p| matches!(p, Piece::Tone(_))).count(), 2, "the bytes together, not split by tone");
    // The UEF says it's the Model B's.
    assert_eq!(crate::running::Runnable::from_file("saved.uef", uef.clone()).unwrap().machine, crate::running::Machine::Bbc);

    // Played to another BBC Micro, the bytes are read through the ACIA as they were saved.
    let mut again = Bbc::new(Model::B, &test_roms(), None);
    again.insert_tape(Tape::from_uef(&uef).unwrap());
    frames(&mut again, 5);
    run_program(&mut again, LOAD_PROGRAM);
    assert_eq!(&again.memory_vec()[0x3000..0x3006], &SAVED);
}

#[test]
fn saving_at_the_tapes_own_speed_takes_a_byte_a_twelve_hundredth_of_ten_bits() {
    let time_to_save = |fast: bool| {
        let mut bbc = Bbc::new(Model::B, &test_roms(), None);
        bbc.set_tape_fast(fast);
        frames(&mut bbc, 5);
        let before = bbc.sys.clock;
        run_program(&mut bbc, SAVE_PROGRAM);
        (bbc.sys.clock - before) as f64 / CLOCK
    };
    let (fast, slow) = (time_to_save(true), time_to_save(false));
    // Six bytes at 1200 baud take 50 ms; the program's pauses are the same either way.
    assert!((slow - fast - 0.05).abs() < 0.03, "fast {fast}s, at its own speed {slow}s");
}

#[test]
fn the_joysticks_move_the_converters_channels_and_spring_back() {
    let mut bbc = Bbc::new(Model::B, &test_roms(), None);
    frames(&mut bbc, 2);
    assert_eq!(bbc.sys.adc.channels, [0x7FF0; 4], "centred");
    bbc.joystick("left", true);
    bbc.joystick("down2", true);
    frames(&mut bbc, 2);
    let moving = bbc.sys.adc.channels;
    assert!(moving[0] > 0x7FF0 && moving[0] < 0xFFF0, "on its way left: {:04X}", moving[0]);
    assert!(moving[3] < 0x7FF0 && moving[3] > 0, "the second stick on its way down");
    frames(&mut bbc, 10);
    assert_eq!(bbc.sys.adc.channels, [0xFFF0, 0x7FF0, 0x7FF0, 0x0000], "at the ends");
    bbc.joystick("left", false);
    bbc.joystick("down2", false);
    frames(&mut bbc, 10);
    assert_eq!(bbc.sys.adc.channels, [0x7FF0; 4], "and back to the middle");
    // Converting channel 0 reads it; the fire buttons are PB4 and PB5, low while held.
    bbc.joystick("right", true);
    frames(&mut bbc, 10);
    bbc.sys.write(0xFEC0, 0x08);
    for _ in 0..30_000 {
        bbc.sys.cycle();
    }
    assert_eq!(bbc.sys.read(0xFEC1), 0x00, "right is the lowest reading");
    assert_eq!(bbc.sys.read(0xFE40) & 0x30, 0x30, "no fire button held");
    bbc.joystick("fire2", true);
    assert_eq!(bbc.sys.read(0xFE40) & 0x30, 0x10, "the second's is PB5");
    bbc.joystick("fire", true);
    bbc.joystick("fire2", false);
    assert_eq!(bbc.sys.read(0xFE40) & 0x30, 0x20, "the first's PB4");
}

#[test]
#[ignore = "needs the real ROMs, in a folder named by LIMONITER_ACORN_ROMS"]
fn the_real_mos_saves_a_program_to_tape_that_loads_again() {
    let Some(mut bbc) = real_bbc(false) else { return };
    bbc.load = Load::Basic(crate::basic_more::tokenise_bbc(&["10 PRINT \"SAVED AND LOADED\""]).unwrap());
    to_prompt(&mut bbc);
    frames(&mut bbc, 50);
    // SAVE asks for RECORD then RETURN: the second RETURN answers it.
    bbc.type_text("SAVE \"PROG\"\r\r");
    for _ in 0..3000 {
        bbc.frame().unwrap();
        if bbc.tape_written() && !bbc.sys.recorder.running() && !bbc.typing() {
            break;
        }
    }
    let uef = bbc.written_tape().expect("saved").uef;
    let mut again = real_bbc(false).unwrap();
    again.insert_tape(Tape::from_uef(&uef).unwrap());
    again.load = Load::Type("CHAIN \"\"\r".into());
    for _ in 0..3000 {
        again.frame().unwrap();
        if again.screen_text().iter().any(|l| l == "SAVED AND LOADED") {
            break;
        }
    }
    assert!(again.screen_text().iter().any(|l| l == "SAVED AND LOADED"), "{:?}", again.screen_text());
}

#[test]
#[ignore = "needs the real ROMs, in a folder named by LIMONITER_ACORN_ROMS"]
fn the_real_dfs_saves_to_the_disc_and_the_catalogue_has_it() {
    let Some(mut bbc) = real_bbc(true) else { return };
    let disc = crate::running::bbc_disc("hello", &crate::basic_more::tokenise_bbc(&["10 PRINT 1"]).unwrap());
    bbc.insert_disc(crate::bbc_disc::Image::new(disc, false));
    bbc.load = Load::Basic(crate::basic_more::tokenise_bbc(&["10 PRINT \"ON THE DISC\""]).unwrap());
    to_prompt(&mut bbc);
    frames(&mut bbc, 50);
    assert!(!bbc.disc_changed());
    bbc.type_text("SAVE \"NEWPROG\"\r");
    for _ in 0..1000 {
        bbc.frame().unwrap();
        if bbc.disc_changed() && !bbc.typing() {
            break;
        }
    }
    frames(&mut bbc, 100);
    assert!(bbc.disc_changed());
    let image = crate::bbc_disc::Image::new(bbc.disc_bytes().unwrap(), false);
    let (_, files) = crate::bbc_disc::catalogue(&image).unwrap();
    assert!(files.iter().any(|f| f.name.ends_with("NEWPROG")), "{:?}", files.iter().map(|f| &f.name).collect::<Vec<_>>());
    bbc.disc_saved();
    assert!(!bbc.disc_changed());
}

#[test]
fn a_disc_a_program_writes_to_is_changed_and_can_be_saved() {
    use crate::media::write::{Addition, writer};
    // A 1770 DFS (by its title), so the disc is in a 1770's drive.
    let mut dfs = vec![0u8; 16384];
    dfs[9..13].copy_from_slice(b"1770");
    let roms = Roms::bbc(test_roms().mos, vec![0xFF; 16384], Some(dfs));
    let mut bbc = Bbc::new(Model::B, &roms, None);
    let before = crate::running::bbc_disc("hello", &crate::basic_more::tokenise_bbc(&["10 PRINT 1"]).unwrap());
    bbc.insert_disc(crate::bbc_disc::Image::new(before.clone(), false));
    assert!(!bbc.disc_changed(), "a disc put in is as it was");
    // The disc as DFS's SAVE would leave it, written a sector at a time through the 1770, as DFS writes it.
    let mut after = writer("disc.ssd", before.clone()).unwrap();
    after.add(None, &Addition { name: "NEWPROG".into(), bytes: crate::basic_more::tokenise_bbc(&["10 PRINT 2"]).unwrap(), kind: "BASIC program".into(), ..Default::default() }).unwrap();
    let after = after.bytes().to_vec();
    // Drive 0, single density, the 1770 running.
    bbc.sys.write(0xFE80, 0x29);
    let settle = |bbc: &mut Bbc| {
        for _ in 0..2_000_000 {
            bbc.sys.cycle();
            if bbc.sys.read(0xFE84) & 0x01 == 0 {
                break;
            }
        }
    };
    for (index, sector) in after.chunks(256).enumerate() {
        if before.get(index * 256..index * 256 + 256) == Some(sector) {
            continue;
        }
        bbc.sys.write(0xFE87, (index / 10) as u8);
        bbc.sys.write(0xFE84, 0x10);
        settle(&mut bbc);
        bbc.sys.write(0xFE86, (index % 10) as u8);
        bbc.sys.write(0xFE84, 0xA0);
        let mut at = 0;
        for _ in 0..2_000_000 {
            bbc.sys.cycle();
            if bbc.sys.disc.as_ref().unwrap().fdc.drq && at < 256 {
                bbc.sys.write(0xFE87, sector[at]);
                at += 1;
            }
            if at == 256 && bbc.sys.read(0xFE84) & 0x01 == 0 {
                break;
            }
        }
    }
    assert!(bbc.disc_changed());
    let saved = bbc.disc_bytes().unwrap();
    assert_eq!(&saved[..after.len()], &after[..]);
    let (_, files) = crate::bbc_disc::catalogue(&crate::bbc_disc::Image::new(saved, false)).unwrap();
    assert!(files.iter().any(|f| f.name.ends_with("NEWPROG")), "the catalogue has it");
    bbc.disc_saved();
    assert!(!bbc.disc_changed(), "until it changes again");
}

/// Writes ROMs for pictures of the panel to the folder `LIMONITER_TEST_ROMS_OUT` names: the test MOS with a start
/// that saves a few bytes to tape and writes a sector of the disc (through the ACIA and the 1770, as a program
/// would), an empty BASIC and a 1770 DFS that are only their headers. Each passes as "another edition".
#[test]
#[ignore = "writes files, for pictures"]
fn write_the_test_roms_for_pictures() {
    use crate::acorn_roms::{Part, identify};
    let Some(folder) = std::env::var_os("LIMONITER_TEST_ROMS_OUT") else { return };
    let saving = "
picsave lda #$03
        sta $FE08
        lda #$15
        sta $FE08
        lda #$85
        sta $FE10
        ldx #0
pictape lda $FE08
        and #$02
        beq pictape
        lda pictext,x
        sta $FE09
        inx
        cpx #6
        bne pictape
        lda #$05
        sta $FE10
        lda #$29
        sta $FE80
        lda #9
        sta $FE86
        lda #$A0
        sta $FE84
        ldy #0
picdisc lda $FE84
        and #$02
        beq picdisc
        sty $FE87
        iny
        bne picdisc
        rts
pictext text \"*SAVED\"
        org $FFF1";
    let source = TEST_MOS.replace("main    ldx #$10", "        jsr picsave\nmain    ldx #$10").replacen("        org $FFF1", saving, 1);
    let mos = assemble(&source, 0xC000);
    let paged = |title: &str| {
        let mut rom = vec![0u8; 16384];
        rom[6] = 0x82;
        rom[7] = (9 + title.len()) as u8;
        rom[9..9 + title.len()].copy_from_slice(title.as_bytes());
        rom[9 + title.len()..9 + title.len() + 4].copy_from_slice(b"\0(C)");
        rom
    };
    let (basic, dfs) = (paged("BASIC"), paged("1770 DFS"));
    assert_eq!(identify(Part::BbcMos, &mos), Ok("another edition"));
    assert_eq!(identify(Part::Basic, &basic), Ok("another edition"));
    assert_eq!(identify(Part::BbcDfs, &dfs), Ok("another edition"));
    let folder = std::path::Path::new(&folder);
    std::fs::write(folder.join("bbc-mos-test.rom"), mos).unwrap();
    std::fs::write(folder.join("bbc-basic-test.rom"), basic).unwrap();
    std::fs::write(folder.join("bbc-dfs-test.rom"), dfs).unwrap();
}

/// Calls a sideways ROM's service entry as the MOS does (its bank paged in, A the service number, X its bank, Y the
/// command's offset, &F2 pointing at the command line), and gives what it printed through OSASCI and the A it ends
/// with. OSASCI itself isn't in the test MOS, so the call is caught at &FFE3 and returned from here.
fn service_call(bbc: &mut Bbc, bank: usize, call: u8, command: &[u8]) -> (String, u8) {
    for (i, byte) in command.iter().enumerate() {
        bbc.sys.ram[0x0700 + i] = *byte;
    }
    bbc.sys.ram[0xF2] = 0x00;
    bbc.sys.ram[0xF3] = 0x07;
    bbc.sys.romsel = bank as u8;
    // Return to &3000, in RAM, by pushing &2FFF as JSR does.
    bbc.sys.ram[0x01FF] = 0x2F;
    bbc.sys.ram[0x01FE] = 0xFF;
    bbc.cpu.s = 0xFD;
    bbc.cpu.pc = 0x8003;
    (bbc.cpu.a, bbc.cpu.x, bbc.cpu.y) = (call, bank as u8, 0);
    let mut printed = String::new();
    for _ in 0..100_000 {
        if bbc.cpu.pc == 0x3000 {
            return (printed, bbc.cpu.a);
        }
        if bbc.cpu.pc == 0xFFE3 {
            printed.push(if bbc.cpu.a == 13 { '\n' } else { char::from(bbc.cpu.a) });
            bbc.cpu.s = bbc.cpu.s.wrapping_add(2);
            let at = 0x100 + usize::from(bbc.cpu.s);
            bbc.cpu.pc = u16::from_le_bytes([bbc.sys.ram[at - 1], bbc.sys.ram[at]]).wrapping_add(1);
            continue;
        }
        bbc.cpu.step(&mut bbc.sys);
    }
    panic!("the ROM didn't return");
}

#[test]
fn a_sideways_rom_from_the_starter_answers_help_and_its_own_command() {
    let assembled = crate::assemblers::assemble_own(crate::assemblers::Cpu::M6502, std::path::Path::new("hello.asm"), crate::sideways_rom::STARTER);
    let image = crate::sideways_rom::image(&assembled.assembly.image(0x8000, assembled.assembly.highest().unwrap())).unwrap();
    let mut bbc = Bbc::new(Model::B, &test_roms(), None);
    let bank = bbc.add_sideways_rom(image).unwrap();
    assert_eq!(bank, 13, "the highest free socket, below the DFS's and BASIC's");
    assert_eq!(bbc.bank_title(13).as_deref(), Some("Hello ROM"));
    // Another goes in the next one down.
    assert_eq!(bbc.add_sideways_rom(vec![0xFF; 8192]).unwrap(), 12);
    // *HELP lists the ROM, and passes the call on (A is kept as 9).
    let (printed, a) = service_call(&mut bbc, bank, 9, b"");
    assert!(printed.contains("Hello ROM 1.00") && printed.contains("HELLO"), "{printed:?}");
    assert_eq!(a, 9);
    // *HELLO (in any case, and followed by a space or RETURN) is taken: A comes back 0.
    for line in [&b"HELLO\r"[..], b"hello \r", b"Hello 12\r"] {
        let (printed, a) = service_call(&mut bbc, bank, 4, line);
        assert_eq!((printed.as_str(), a), ("Hello from a sideways ROM!\n", 0), "{:?}", String::from_utf8_lossy(line));
    }
    // Another command, or one that only starts with HELLO, is passed on untouched.
    for line in [&b"HELP\r"[..], b"HELLOS\r", b"HE\r"] {
        let (printed, a) = service_call(&mut bbc, bank, 4, line);
        assert_eq!((printed.as_str(), a), ("", 4), "{:?}", String::from_utf8_lossy(line));
    }
    // The Master's sideways RAM banks and its own ROMs are left alone.
    let mut master = Bbc::new(Model::Master, &Roms::master(vec![0xFF; 16384], None, None, None, None, None), None);
    assert_eq!(master.add_sideways_rom(vec![0xFF; 16384]).unwrap(), 8);
    assert_eq!(master.add_sideways_rom(vec![0xFF; 16384]).unwrap(), 3);
}

/// A hash of what the machine shows and where its 6502 is, frame by frame, with no second processor plugged in.
/// The number was made by the program as it was before the Tube was added, so that this proves the Tube's code
/// leaves a machine without one exactly as it was.
fn frame_by_frame_hash(roms: &Roms, master: bool) -> u64 {
    let mut bbc = Bbc::new(if master { Model::Master } else { Model::B }, roms, None);
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    let mut mix = |value: u64| {
        hash ^= value;
        hash = hash.wrapping_mul(0x0100_0000_01B3);
    };
    for frame in 0..40 {
        if frame == 8 {
            bbc.pc_key(eframe::egui::Key::A, true);
        }
        if frame == 20 {
            bbc.pc_key(eframe::egui::Key::A, false);
        }
        bbc.frame().unwrap();
        let (width, height, pixels) = bbc.picture();
        mix((width * 65536 + height) as u64);
        for chunk in pixels.chunks(8) {
            mix(chunk.iter().fold(0u64, |a, b| a.wrapping_mul(257).wrapping_add(u64::from(*b))));
        }
        mix(bbc.sys.clock);
        mix(u64::from(bbc.cpu.pc) | u64::from(bbc.cpu.a) << 16 | u64::from(bbc.cpu.x) << 24 | u64::from(bbc.cpu.y) << 32 | u64::from(bbc.cpu.s) << 40);
        mix(bbc.sys.samples.len() as u64);
        bbc.sys.samples.clear();
    }
    hash
}

#[test]
fn without_a_second_processor_the_machine_runs_exactly_as_before_the_tube() {
    let roms = test_roms();
    assert!(!Bbc::new(Model::B, &roms, None).has_tube());
    assert_eq!(frame_by_frame_hash(&roms, false), GOLDEN_MODEL_B);
}

const GOLDEN_MODEL_B: u64 = 0x210a_3f3d_4202_8a33;
