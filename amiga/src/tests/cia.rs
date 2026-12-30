//! The 8520 by its data sheet.

use crate::chip::Chip;
use crate::cia::*;

fn write(cia: &mut Cia, register: u8, data: u8) {
    cia.clock(&In { access: Some((register, Some(data))), ..In::default() });
}

fn read(cia: &mut Cia, register: u8) -> u8 {
    let data = cia.read(register, 0xFF, 0xFF);
    cia.clock(&In { access: Some((register, None)), ..In::default() });
    data
}

/// The clocks until it interrupts.
fn until(cia: &mut Cia) -> Option<u32> {
    (0..1_000_000).find(|_| {
        let asked = cia.out().interrupt;
        if !asked {
            cia.clock(&In::default());
        }
        asked
    })
}

#[test]
fn timers_run_once_round_and_round_and_in_a_chain() {
    let mut cia = Cia::default();
    write(&mut cia, ICR, 0x81);
    write(&mut cia, CRA, 8);
    write(&mut cia, TALO, 100);
    write(&mut cia, TALO + 1, 0);
    // Written high byte last, one that runs once has started, and it takes the latch and one more.
    assert_eq!(until(&mut cia), Some(101));
    assert_eq!(read(&mut cia, ICR), 0x81);
    assert!(!cia.out().interrupt);
    assert_eq!(read(&mut cia, CRA) & 1, 0, "stopped");
    assert_eq!(until(&mut cia), None);
    // Round and round, the second counting the first.
    let mut cia = Cia::default();
    for (register, data) in [(TALO, 9), (TALO + 1, 0), (TBLO, 4), (TBLO + 1, 0), (ICR, 0x82), (CRB, 0x41), (CRA, 1)] {
        write(&mut cia, register, data);
    }
    assert_eq!(until(&mut cia), Some(50));
    assert_eq!(read(&mut cia, ICR), 0x83);
    assert_eq!(until(&mut cia), Some(49), "the read took one");
}

#[test]
fn the_count_of_ticks_is_kept_while_its_read_and_has_an_alarm() {
    let mut cia = Cia::default();
    let tick = |cia: &mut Cia| cia.clock(&In { tick: true, ..In::default() });
    write(&mut cia, TODHI, 0);
    tick(&mut cia);
    write(&mut cia, TODMID, 0);
    write(&mut cia, TODLO, 0xFE);
    tick(&mut cia);
    assert_eq!(read(&mut cia, TODHI), 0);
    tick(&mut cia);
    assert_eq!((read(&mut cia, TODMID), read(&mut cia, TODLO)), (0, 0xFF), "as it was");
    assert_eq!((read(&mut cia, TODMID), read(&mut cia, TODLO)), (1, 0));
    write(&mut cia, CRB, 0x80);
    for (register, data) in [(TODHI, 0), (TODMID, 1), (TODLO, 3), (ICR, 0x84)] {
        write(&mut cia, register, data);
    }
    tick(&mut cia);
    tick(&mut cia);
    assert!(!cia.out().interrupt);
    tick(&mut cia);
    assert_eq!(read(&mut cia, ICR), 0x84);
}

#[test]
fn a_byte_comes_in_by_its_bits_and_the_ports_mix_with_whats_outside() {
    let mut cia = Cia::default();
    write(&mut cia, ICR, 0x88);
    for bit in (0..8).rev() {
        assert!(!cia.out().interrupt);
        cia.clock(&In { serial: Some(0xA5 >> bit & 1 != 0), ..In::default() });
    }
    assert_eq!((read(&mut cia, SDR), read(&mut cia, ICR)), (0xA5, 0x88));
    write(&mut cia, CRA, 0x40);
    assert!(cia.out().sending);
    write(&mut cia, DDRA, 0x0F);
    write(&mut cia, PRA, 0xA5);
    assert_eq!(cia.out().pa, 0xF5);
    assert_eq!(cia.read(PRA, 0x3C, 0xFF), 0x34);
    write(&mut cia, ICR, 0x90);
    cia.clock(&In { flag: false, ..In::default() });
    assert_eq!(read(&mut cia, ICR), 0x90, "FLAG going low");
}
