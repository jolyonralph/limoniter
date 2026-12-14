use super::*;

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
    let roms = Roms::master(mos, real(Part::MasterBasic), real(Part::MasterTerminal), real(Part::MasterDfs));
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
