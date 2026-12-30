//! The board of the Macintosh SE/30, whose GLUE chip answers for the memory and the devices as the Macintosh II's does: a second
//! VIA, the Apple Sound Chip, and a screen of its own that the Mac takes for a card in slot $E, with memory of its own and a ROM that's
//! ours (`mac_video.s`). From the Guide to the Macintosh Family Hardware.

use super::asc::Asc;
use super::v8::Place;
use super::{HEIGHT, ROW};
use crate::via6522::Via;
use std::path::Path;

const MEGABYTE: usize = 0x10_0000;
const VIDEO_MEMORY: usize = 0x1_0000;
/// The two pictures in the video memory. (The offsets are chosen: a program's told of them by our ROM.)
const PAGES: [usize; 2] = [0x40, 0x8040];
/// Slot $E's line on the second VIA's port A.
const SLOT_E: u8 = 0x20;

pub struct Glue {
    pub via: Via,
    pub sound: Asc,
    pub vram: Vec<u8>,
    /// The video's ROM, at the top of its space.
    pub card: Vec<u8>,
    /// The megabytes in each bank of RAM.
    banks: [usize; 2],
    /// The picture has ended, and the first VIA hasn't been told it's been heard.
    ended: bool,
}

/// The video's ROM: what we've written, and at its end the block that says it's one, with its length and its sum.
fn card() -> Vec<u8> {
    let assembly = crate::asm::assemble(&crate::asm::m68k::M68k, Path::new("mac_video.s"), include_str!("mac_video.s"), &|_| Err(String::new()));
    assert!(assembly.ok(), "Limoniter's own ROM assembles: {:?}", assembly.problems);
    let mut rom = assembly.image(0, assembly.highest().expect("it has some"));
    rom.resize(rom.len().next_multiple_of(4), 0);
    // The offset back to the directory has only 24 bits.
    let directory = 0xFF_FFFF & (rom.len() as u32).wrapping_neg();
    let length = rom.len() as u32 + 20;
    rom.extend(directory.to_be_bytes());
    rom.extend(length.to_be_bytes());
    let sum = rom.iter().fold(0u32, |sum, byte| sum.rotate_left(1).wrapping_add(u32::from(*byte)));
    // The sum counts itself as 0, and what's after it.
    let end = [1, 1, 0x5A, 0x93, 0x2B, 0xC7, 0, 0x0F];
    let sum = [0; 4].iter().chain(&end).fold(sum, |sum, byte| sum.rotate_left(1).wrapping_add(u32::from(*byte)));
    rom.extend(sum.to_be_bytes());
    rom.extend(end);
    rom
}

impl Glue {
    pub fn new(ram: usize) -> Glue {
        let mut via = Via::default();
        via.set_ca1(true);
        via.set_cb1(true);
        // Two lines held low say it's an SE/30.
        via.port_b_in = !0x48;
        via.ifr = 0;
        let banks = match ram / MEGABYTE {
            2 => [1, 1],
            5 => [4, 1],
            8 => [4, 4],
            all => [all, 0],
        };
        Glue { via, sound: Asc::default(), vram: vec![0; VIDEO_MEMORY], card: card(), banks, ended: false }
    }

    /// A reset clears its VIA's registers but for the timers and the shift register.
    pub fn reset(&mut self) {
        for register in [0, 1, 2, 3, 11, 12] {
            self.via.write(register, 0);
        }
        self.via.write(13, 0x7F);
        self.via.write(14, 0x7F);
        self.sound = Asc::default();
        self.ended = false;
    }

    /// Where an address goes. The first bank has room for the size the second VIA says its chips are, and the other's after it; a smaller one
    /// is there again and again.
    #[inline(always)]
    pub fn decode(&self, address: u32, overlay: bool) -> (Place, u32) {
        let n = (address >> 20) as usize;
        let place = match n {
            0..=0x3FF if overlay => Place::Rom,
            0..=0x3FF => {
                let room = 1 << (self.via.port_a() >> 6 << 1);
                let n = n % (room * 2);
                let [first, second] = self.banks;
                if n < room {
                    Place::Ram((n % first * MEGABYTE) as u32)
                } else if second > 0 {
                    Place::Ram(((first + (n - room) % second) * MEGABYTE) as u32)
                } else {
                    Place::Nothing
                }
            }
            0x400..=0x4FF => Place::Rom,
            0x500..=0x50F => return (Place::Devices, 0xF0_0000 | address & 0x1_FFFF),
            0xFE0..=0xFEF if address & 0xF_0000 == 0xF_0000 => Place::Card,
            0xFE0..=0xFEF => return (Place::Video, address & 0xFFFF),
            _ => Place::Slot,
        };
        (place, address)
    }

    /// The video ROM's byte at an address.
    pub fn card_byte(&self, address: u32) -> u8 {
        let from_end = 0xF_FFFF - (address as usize & 0xF_FFFF);
        self.card.len().checked_sub(from_end + 1).map_or(0, |at| self.card[at])
    }

    /// The lines that change by themselves brought to the VIA. `first` has the first VIA's port B, whose bit 6 stops the picture's.
    pub fn lines(&mut self, first: u8) {
        if first & 0x40 != 0 {
            self.ended = false;
        }
        self.via.port_a_in = if self.ended { !SLOT_E } else { 0xFF };
        self.via.set_ca1(!self.ended);
        self.via.set_cb1(!self.sound.asks);
    }

    /// The picture's end.
    pub fn end_picture(&mut self) {
        self.ended = true;
    }

    /// A line of the picture, `page` being the first VIA's choice of the two.
    pub fn row(&self, page: bool, line: usize) -> &[u8] {
        debug_assert!(line < HEIGHT);
        &self.vram[PAGES[usize::from(page)] + line * ROW..][..ROW]
    }
}
