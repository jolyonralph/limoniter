//! Paula's interrupts, sound, disk and serial port, through the chip bus.

use super::*;
use crate::board::Seen;

fn read(b: &mut Board, register: u16) -> u16 {
    b.access(Access::ReadRegister(register)).0
}

#[test]
fn interrupts_are_asked_for_let_through_and_cleared() {
    let mut b = Board::new(false, 512);
    let level = |b: &mut Board| b.clock(None).1.paula_out.level;
    b.frame();
    b.clock(None);
    b.clock(None);
    set(&mut b, &[(INTREQ, 0x3FFF)]);
    for (bit, expected) in [1, 1, 1, 2, 3, 3, 3, 4, 4, 4, 4, 5, 5, 6].into_iter().enumerate() {
        set(&mut b, &[(INTREQ, SETCLR | 1 << bit), (INTENA, SETCLR | 1 << bit)]);
        assert_eq!(level(&mut b), 0, "the master switch is off");
        set(&mut b, &[(INTENA, SETCLR | INTEN)]);
        assert_eq!(level(&mut b), expected);
        assert_eq!(read(&mut b, INTREQR), 1 << bit);
        set(&mut b, &[(INTREQ, 1 << bit), (INTENA, 0x7FFF)]);
        assert_eq!((level(&mut b), read(&mut b, INTENAR)), (0, 0));
    }
    // The vertical blank asks once a frame, and a CIA for as long as it holds its line.
    b.frame();
    b.clock(None);
    assert_eq!(read(&mut b, INTREQR), 0x20);
    b.lines.ports = true;
    b.clock(None);
    set(&mut b, &[(INTREQ, 0x3FFF)]);
    assert_eq!(read(&mut b, INTREQR), 8);
    b.lines.ports = false;
    set(&mut b, &[(INTREQ, 8)]);
    assert_eq!(read(&mut b, INTREQR), 0);
}

/// A channel's sound as it changes: each value and the clocks it lasted.
fn heard(b: &mut Board, channel: usize, changes: usize) -> Vec<(i16, u32)> {
    let mut all: Vec<(i16, u32)> = Vec::new();
    for _ in 0..200_000 {
        if all.len() > changes {
            break;
        }
        let now = b.clock(None).1.paula_out.sound[channel];
        match all.last_mut() {
            Some((value, clocks)) if *value == now => *clocks += 1,
            _ => all.push((now, 1)),
        }
    }
    all.pop();
    all
}

#[test]
fn a_sample_plays_round_and_the_next_is_taken_up_without_a_gap() {
    for channel in 0..4 {
        let mut b = Board::new(false, 512);
        let base = AUD + channel as u16 * 16;
        put(&mut b, 0x1_0000, &[0x0102, 0x0304, 0x0506]);
        put(&mut b, 0x1_2000, &[0xF0F1, 0xF2F3]);
        set(&mut b, &[(base, 1), (base + 2, 0), (base + 4, 3), (base + 6, 200), (base + 8, 10)]);
        set(&mut b, &[(DMACON, SETCLR | DMAEN | 1 << channel)]);
        let first = heard(&mut b, channel, 7);
        assert_eq!(first[0].0, 0);
        assert_eq!(first[1..], [10, 20, 30, 40, 50, 60].map(|v| (v, 200)));
        assert_eq!(read(&mut b, INTREQR) >> 7 & 15, 1 << channel, "its interrupt");
        // Its registers are for the next time round.
        set(&mut b, &[(base + 2, 0x2000), (base + 4, 2)]);
        let mut then = heard(&mut b, channel, 15).into_iter().map(|(v, _)| v).skip_while(|&v| v != 60).skip(1);
        let next: Vec<i16> = then.by_ref().take(8).collect();
        assert!(next.starts_with(&[-160, -150, -140, -130, -160]), "{next:?}");
        // Turned off, it stops.
        set(&mut b, &[(DMACON, 1 << channel)]);
        b.frame();
        assert_eq!(b.clock(None).1.paula_out.sound, [0; 4]);
    }
}

#[test]
fn the_processor_can_play_words_itself_and_one_channel_can_change_another() {
    let mut b = Board::new(false, 512);
    set(&mut b, &[(AUD + 6, 300), (AUD + 8, 64), (AUD + 10, 0x7F80)]);
    let sound = heard(&mut b, 0, 3);
    assert_eq!(sound[sound.len() - 2..], [(127 * 64, 300), (-128 * 64, 300)]);
    // Channel 0's words as channel 1's volume: it isn't heard, and 1 grows louder.
    let mut b = Board::new(false, 512);
    put(&mut b, 0x1_0000, &[0x0004, 0x0008, 0x0010, 0x0020]);
    put(&mut b, 0x1_1000, &[0x0101]);
    set(&mut b, &[(AUD, 1), (AUD + 2, 0), (AUD + 4, 4), (AUD + 6, 1000), (AUD + 8, 64)]);
    set(&mut b, &[(AUD + 16, 1), (AUD + 18, 0x1000), (AUD + 20, 1), (AUD + 22, 200), (AUD + 24, 0)]);
    set(&mut b, &[(ADKCON, SETCLR | 1), (DMACON, SETCLR | DMAEN | 3)]);
    let louder: Vec<i16> = heard(&mut b, 1, 5).into_iter().map(|(v, _)| v).collect();
    assert_eq!(louder, [0, 4, 8, 16, 32]);
    assert_eq!(b.clock(None).1.paula_out.sound[0], 0);
}

/// Bits from the drive, seven clocks each, until they run out or the disk interrupt comes.
fn turn_disk(b: &mut Board, words: &[u16], mut look: impl FnMut(&Seen)) {
    for bit in words.iter().flat_map(|word| (0..16).rev().map(move |n| word >> n & 1 != 0)) {
        b.lines.disk_bit = Some(bit);
        look(&b.clock(None).1);
        b.lines.disk_bit = None;
        for _ in 0..6 {
            look(&b.clock(None).1);
        }
    }
}

#[test]
fn a_disk_is_read_from_the_word_after_its_sync() {
    let mut b = Board::new(false, 512);
    set(&mut b, &[(DMACON, SETCLR | DMAEN | DSKEN), (ADKCON, 0x7FFF), (ADKCON, SETCLR | 0x1500), (DSKSYNC, 0x4489)]);
    set(&mut b, &[(DSKPTH, 1), (DSKPTL, 0), (DSKLEN, 0x8000 | 40), (DSKLEN, 0x8000 | 40), (INTREQ, 0x3FFF)]);
    // A track that begins three bits out of step, as they all do.
    let words: Vec<u16> = (0..45).map(|i| 0x2AA4 ^ (i * 0x111)).collect();
    turn_disk(&mut b, &[0xAAAA, 0x5], |_| {});
    b.lines.disk_bit = Some(true);
    b.clock(None);
    b.lines.disk_bit = None;
    turn_disk(&mut b, &[&[0xAAAA, 0x4489, 0x4489][..], &words].concat(), |_| {});
    assert_eq!(b.memory[0x8000], 0x4489, "the second sync word is kept");
    assert_eq!(b.memory[0x8001..0x8001 + 39], words[..39]);
    assert_eq!(b.memory[0x8000 + 40], 0, "and no more than was asked for");
    assert_eq!(read(&mut b, INTREQR) & 0x1002, 0x1002, "found, and done");
    // Once isn't enough to set it going.
    set(&mut b, &[(DSKLEN, 0), (DSKLEN, 0x8000 | 40), (INTREQ, 0x3FFF)]);
    turn_disk(&mut b, &[&[0x4489][..], &words].concat(), |_| {});
    assert_eq!(read(&mut b, INTREQR) & 2, 0);
}

#[test]
fn a_disk_is_written_bit_by_bit() {
    let mut b = Board::new(false, 512);
    let words: Vec<u16> = (0..50).map(|i| 0x5555 ^ (i * 0x1234)).collect();
    put(&mut b, 0x1_0000, &words);
    set(&mut b, &[(DMACON, SETCLR | DMAEN | DSKEN), (ADKCON, SETCLR | 0x100), (DSKPTH, 1), (DSKPTL, 0), (INTREQ, 0x3FFF)]);
    set(&mut b, &[(DSKLEN, 0xC000 | 50), (DSKLEN, 0xC000 | 50)]);
    let (mut bits, mut when) = (Vec::new(), Vec::new());
    for _ in 0..20_000 {
        if let Some(bit) = b.clock(None).1.paula_out.disk_bit {
            bits.push(bit);
            when.push(b.clocks);
        }
    }
    assert_eq!(bits.len(), 800);
    let written: Vec<u16> = bits.chunks(16).map(|word| word.iter().fold(0, |all, &bit| all << 1 | u16::from(bit))).collect();
    assert_eq!(written, words);
    assert!(when.windows(2).all(|w| w[1] - w[0] == 7));
    assert_eq!(read(&mut b, INTREQR) & 2, 2);
}

#[test]
fn the_serial_port_sends_a_word_in_its_own_time() {
    let mut b = Board::new(false, 512);
    set(&mut b, &[(INTREQ, 0x3FFF), (SERPER, 368), (SERDAT, 0x100 | u16::from(b'A'))]);
    let began = b.clocks;
    b.clock(None);
    assert_eq!(read(&mut b, SERDATR) >> 12 & 3, 2, "room for another while this one goes");
    let sent = (0..10_000).find_map(|_| b.clock(None).1.paula_out.serial).unwrap();
    assert_eq!(sent, 0x141);
    // A start bit, eight and a stop bit, at 9,600 a second.
    assert_eq!((b.clocks - began + 185) / 369, 10);
    assert_eq!(read(&mut b, INTREQR) & 1, 1);
}
