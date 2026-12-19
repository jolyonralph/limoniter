//! The Tube and the 6502 second processor, tried with a host MOS and a Tube ROM of our own (Acorn's can't be here):
//! the two talk through all four registers, move a block through register 3, and take each other's interrupts.

use super::tests::{assemble, test_roms};
use super::*;

/// A host that does what the Tube's host code does at the start, in miniature: it puts the Tube in two-byte mode,
/// waits for 'P' on register 1, answers 'H' on register 2, waits for &A5 on register 4, sends eight bytes through
/// register 3, and reads them back (the parasite sends them in the other order) into &0900.
const HOST: &str = "
        org $C000
reset   sei
        cld
        ldx #$FF
        txs
        lda #$90
        sta $FEE0
w1      bit $FEE0
        bpl w1
        lda $FEE1
        sta $70
w2      bit $FEE2
        bvc w2
        lda #$48
        sta $FEE3
w4      bit $FEE6
        bpl w4
        lda $FEE7
        sta $71
        ldx #0
send    bit $FEE4
        bvc send
        lda table,x
        sta $FEE5
        inx
        cpx #8
        bne send
; Once the parasite has it all, the byte a reset leaves in register 3 is thrown away: until then it keeps the
; parasite's status from asking for a byte to send.
sent    bit $FEE4
        bvc sent
        bit $FEE5
        ldx #0
recv    bit $FEE4
        bpl recv
        lda $FEE5
        sta $0900,x
        inx
        lda $FEE5
        sta $0900,x
        inx
        cpx #8
        bne recv
        lda #1
        sta $72
done    jmp done
table   byte $01,$02,$03,$04,$05,$06,$07,$08
irq     rti
        org $FFFA
        word irq, reset, irq
";

/// Its parasite's ROM: copies itself into the RAM under it, reads register 1's status (which takes the ROM away),
/// and answers the host.
const CLIENT: &str = "
        org $F800
start   sei
        cld
        ldx #$FF
        txs
        lda #0
        sta $80
        lda #$F8
        sta $81
        ldy #0
        ldx #4
copy    lda ($80),y
        sta ($80),y
        iny
        bne copy
        inc $81
        dex
        bne copy
        lda $FEF8
s1      bit $FEF8
        bvc s1
        lda #$50
        sta $FEF9
w2      bit $FEFA
        bpl w2
        lda $FEFB
        sta $0200
s4      bit $FEFE
        bvc s4
        lda #$A5
        sta $FEFF
        ldx #0
r3      bit $FEFC
        bpl r3
        lda $FEFD
        sta $0800,x
        inx
        lda $FEFD
        sta $0800,x
        inx
        cpx #8
        bne r3
        ldx #7
b3      bit $FEFC
        bvc b3
        lda $0800,x
        sta $FEFD
        dex
        bpl b3
fin     jmp fin
        org $FFFC
        word start
";

/// A host that takes the Tube's interrupts: register 4's data from the parasite interrupts it, and it gives the
/// parasite register 1's byte (an interrupt there) and four bytes of register 3 (a non-maskable interrupt each).
const HOST_INTERRUPTS: &str = "
        org $C000
reset   sei
        cld
        ldx #$FF
        txs
        lda #$8B
        sta $FEE0
        cli
        lda #$77
        sta $FEE1
w4      lda $73
        beq w4
        ldx #0
s3      bit $FEE4
        bvc s3
        lda table,x
        sta $FEE5
        inx
        cpx #4
        bne s3
wd      bit $FEE2
        bpl wd
        lda $FEE3
        sta $75
done    jmp done
table   byte $C1,$C2,$C3,$C4
irq     pha
        lda $FEE7
        sta $74
        inc $73
        pla
        rti
        org $FFFA
        word irq, reset, irq
";

const CLIENT_INTERRUPTS: &str = "
        .setcpu \"65C02\"
        org $F800
start   sei
        cld
        ldx #$FF
        txs
        lda #0
        sta $80
        lda #$F8
        sta $81
        ldy #0
        ldx #4
copy    lda ($80),y
        sta ($80),y
        iny
        bne copy
        inc $81
        dex
        bne copy
        lda $FEF8
        lda #<nmi
        sta $FFFA
        lda #>nmi
        sta $FFFB
        lda #<irq
        sta $FFFE
        lda #>irq
        sta $FFFF
        stz $90
        cli
s4      bit $FEFE
        bvc s4
        lda #$5A
        sta $FEFF
wait    lda $90
        cmp #4
        bne wait
s2      bit $FEFA
        bvc s2
        lda #$DD
        sta $FEFB
fin     jmp fin
nmi     pha
        phy
        ldy $90
        lda $FEFD
        sta $0800,y
        inc $90
        ply
        pla
        rti
irq     pha
        lda $FEF9
        sta $0210
        pla
        rti
        org $FFFC
        word start
";

/// A host that takes sixteen bytes as the MOS's filing systems do: register 3's interrupt let through, the two reads that
/// start it, and then a byte every so often by the clock alone, with no look at the status.
const HOST_TIMED: &str = "
        org $C000
reset   sei
        cld
        ldx #$FF
        txs
w2      bit $FEE2
        bpl w2
        lda $FEE3
        lda #$88
        sta $FEE0
        bit $FEE5
        bit $FEE5
        ldx #0
take    ldy #8
wait    dey
        bne wait
        lda $FEE5
        sta $0900,x
        inx
        cpx #16
        bne take
        lda #$08
        sta $FEE0
        lda #1
        sta $72
done    jmp done
irq     rti
        org $FFFA
        word irq, reset, irq
";

/// Its parasite: says it's ready on register 2, and sends a byte for each non-maskable interrupt.
const CLIENT_TIMED: &str = "
        .setcpu \"65C02\"
        org $F800
start   sei
        cld
        ldx #$FF
        txs
        lda #0
        sta $80
        lda #$F8
        sta $81
        ldy #0
        ldx #4
copy    lda ($80),y
        sta ($80),y
        iny
        bne copy
        inc $81
        dex
        bne copy
        lda #<nmi
        sta $FFFA
        lda #>nmi
        sta $FFFB
        lda #$40
        sta $90
        lda $FEF8
        sta $FEFB
fin     jmp fin
nmi     pha
        lda $90
        sta $FEFD
        inc $90
        pla
        rti
        org $FFFC
        word start
";

fn machine(host: &str, client: &str) -> Bbc {
    let mos = assemble(host, 0xC000);
    let mut bbc = Bbc::new(Model::B, &Roms::bbc(mos, vec![0xFF; 16384], None), None);
    let rom = assemble(client, 0xF800);
    assert_eq!(rom.len(), 2048);
    bbc.add_tube(&rom).unwrap();
    // Start the host over with the Tube in place, as a power-on would.
    bbc.break_key();
    bbc
}

fn frames(bbc: &mut Bbc, n: usize) {
    for _ in 0..n {
        bbc.frame().unwrap();
    }
}

fn second(bbc: &Bbc) -> Vec<u8> {
    bbc.sys.tube.as_ref().unwrap().memory()
}

#[test]
fn host_and_parasite_talk_through_all_four_registers_and_move_a_block_through_register_three() {
    let mut bbc = machine(HOST, CLIENT);
    frames(&mut bbc, 5);
    // Register 1 and 4 to the host, register 2 to the parasite.
    assert_eq!(bbc.sys.peek(0x70), 0x50);
    assert_eq!(bbc.sys.peek(0x71), 0xA5);
    assert_eq!(second(&bbc)[0x200], 0x48);
    // The block went to the parasite (in &0800) and came back in the other order.
    assert_eq!(&second(&bbc)[0x800..0x808], &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(bbc.sys.peek(0x72), 1);
    let back: Vec<u8> = (0..8).map(|i| bbc.sys.peek(0x900 + i)).collect();
    assert_eq!(back, [8, 7, 6, 5, 4, 3, 2, 1]);
}

#[test]
fn the_tube_rom_is_there_until_the_parasite_reads_the_first_status_and_then_ram_is() {
    let mut bbc = machine(HOST, CLIENT);
    assert!(bbc.sys.tube.as_ref().unwrap().rom_in());
    assert_eq!(second(&bbc)[0xF800], 0x78, "the ROM's first instruction, SEI");
    frames(&mut bbc, 2);
    let tube = bbc.sys.tube.as_ref().unwrap();
    assert!(!tube.rom_in());
    // What the ROM copied is now in the RAM that took its place.
    let memory = tube.memory();
    assert_eq!(memory[0xF800], 0x78);
    assert_eq!(memory[0xFFFC], 0, "past the copy the RAM is empty");
}

#[test]
fn the_tubes_interrupts_reach_both_processors() {
    let mut bbc = machine(HOST_INTERRUPTS, CLIENT_INTERRUPTS);
    frames(&mut bbc, 5);
    // The host's own interrupt took register 4's byte; the parasite's took register 1's; its non-maskable one took
    // register 3's four, one at a time; and it told the host it had them.
    assert_eq!(bbc.sys.peek(0x74), 0x5A);
    assert_eq!(bbc.sys.peek(0x73), 1);
    assert_eq!(second(&bbc)[0x210], 0x77);
    assert_eq!(&second(&bbc)[0x800..0x804], &[0xC1, 0xC2, 0xC3, 0xC4]);
    assert_eq!(bbc.sys.peek(0x75), 0xDD);
}

#[test]
fn register_three_moves_a_block_at_the_two_processors_full_speed() {
    // 8 bytes each way takes the host well under a frame, as the registers (not the clocks) are what it waits for.
    let mut bbc = machine(HOST, CLIENT);
    let start = bbc.sys.clock;
    while bbc.sys.peek(0x72) != 1 {
        bbc.instruction(false).unwrap();
        assert!(bbc.sys.clock - start < 20_000, "it should be done in 10 ms");
    }
}

#[test]
fn a_block_goes_to_the_host_by_the_clock_with_an_interrupt_for_each_byte_and_none_missed() {
    let mut bbc = machine(HOST_TIMED, CLIENT_TIMED);
    frames(&mut bbc, 3);
    assert_eq!(bbc.sys.peek(0x72), 1);
    let got: Vec<u8> = (0..16).map(|i| bbc.sys.peek(0x900 + i)).collect();
    assert_eq!(got, (0x40..0x50).collect::<Vec<u8>>());
}

#[test]
fn the_parasite_runs_three_cycles_for_every_two_of_the_hosts() {
    let mut bbc = machine(HOST, CLIENT);
    frames(&mut bbc, 3);
    let tube = bbc.sys.tube.as_ref().unwrap();
    let want = SecondProcessor::parasite_time(bbc.sys.clock);
    // Within an instruction (the longest is seven cycles, an interrupt).
    assert!(tube.cycles() >= want && tube.cycles() < want + 8, "{} against {want}", tube.cycles());
    assert_eq!(SecondProcessor::parasite_time(2_000_000), 3_000_000);
}

#[test]
fn the_host_holds_the_parasite_in_reset_and_lets_it_go() {
    let mut bbc = machine(HOST, CLIENT);
    frames(&mut bbc, 1);
    // P set: the parasite stops where it is.
    bbc.sys.io_write(0xFEE0, 0x80 | crate::tube_ula::P);
    let at = bbc.sys.tube.as_ref().unwrap().cpu.pc;
    frames(&mut bbc, 1);
    assert_eq!(bbc.sys.tube.as_ref().unwrap().cpu.pc, at);
    // P cleared: it starts again from its reset vector, with the ROM back.
    bbc.sys.io_write(0xFEE0, crate::tube_ula::P);
    bbc.sys.tube_catch_up();
    assert!(bbc.sys.tube.as_ref().unwrap().rom_in() || bbc.sys.tube.as_ref().unwrap().cpu.pc >= 0xF800);
}

#[test]
fn a_break_resets_the_tube_but_keeps_the_parasites_ram() {
    let mut bbc = machine(HOST, CLIENT);
    frames(&mut bbc, 2);
    assert_eq!(second(&bbc)[0x200], 0x48);
    bbc.break_key();
    let tube = bbc.sys.tube.as_ref().unwrap();
    assert!(tube.rom_in());
    assert_eq!(tube.memory()[0x200], 0x48);
}

#[test]
fn a_model_a_has_no_tube_and_nothing_is_there_without_one() {
    let mut a = Bbc::new(Model::A, &test_roms(), None);
    assert!(a.add_tube(&[0; 2048]).is_err());
    let mut b = Bbc::new(Model::B, &test_roms(), None);
    assert!(b.add_tube(&[0; 100]).is_err());
    // With no second processor the Tube's addresses read as nothing, as they always did.
    assert!(!b.has_tube());
    assert_eq!(b.sys.io_read(0xFEE0), 0xFE);
    b.sys.io_write(0xFEE0, 0x90);
    assert!(!b.sys.irq());
}

#[test]
fn a_master_takes_a_tube_too() {
    let mut master = Bbc::new(Model::Master, &Roms::master(vec![0xFF; 16384], None, None, None, None, None), None);
    assert!(master.add_tube(&[0xEA; 2048]).is_ok());
    assert!(master.has_tube());
    // Its Tube is at the same place.
    assert_eq!(master.sys.io_read(0xFEE0) & 0xC0, 0x40);
}
