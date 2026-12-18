//! MEMC, the Archimedes' memory controller: which page of the RAM answers to which of the processor's addresses and
//! who may use it, and the addresses the picture, the pointer and the sound are fetched from. Written from the
//! VL86C110's data sheet. It has no data pins: everything it's told is in the address of a write.

/// What a mapped page allows, kept beside its place in the table the processor's accesses go through.
pub const USER_READS: u32 = 1;
pub const USER_WRITES: u32 = 2;
pub const OS_WRITES: u32 = 4;
/// A page of the processor's that no page of the RAM answers to.
pub const UNMAPPED: u32 = u32::MAX;

pub struct Memc {
    /// For each 4K of the 32 megabytes of logical memory: where it is in the RAM, with the bits above.
    pub map: Vec<u32>,
    /// For each of the RAM's 128 pages: the logical page it answers to, and its protection. This is the chip's
    /// own way round, so one page of RAM is never in two places.
    pages: [Option<(u16, u8)>; 128],
    /// When each page was last set, counted up: where two answer to one logical page, the later has it. (RISC OS 3's
    /// own self-test leaves pages that way, and expects the one it has just set.)
    set_at: [u32; 128],
    sets: u32,
    pub control: u32,
    /// The video's: where the frame starts, where the buffer starts and its last sixteen bytes, and the pointer's.
    pub vinit: u32,
    pub vstart: u32,
    pub vend: u32,
    pub cinit: u32,
    /// The sound's next buffer, and the one being played.
    sstart: u32,
    send_next: u32,
    pub sptr: u32,
    send: u32,
    /// Set by MEMC when it starts on the next buffer, which asks for another; writing Sstart clears it.
    pub sound_wants_more: bool,
}

impl Default for Memc {
    fn default() -> Memc {
        Memc { map: vec![UNMAPPED; 8192], pages: [None; 128], set_at: [0; 128], sets: 0, control: 0, vinit: 0, vstart: 0, vend: 0, cinit: 0, sstart: 0, send_next: 0, sptr: 0, send: 0, sound_wants_more: false }
    }
}

impl Memc {
    /// The bits of an address the page's number takes away: 12 for 4K pages to 15 for 32K.
    pub fn page_shift(&self) -> u32 {
        12 + ((self.control >> 2) & 3)
    }

    pub fn video_on(&self) -> bool {
        self.control & (1 << 10) != 0
    }

    pub fn sound_on(&self) -> bool {
        self.control & (1 << 11) != 0
    }

    pub fn os_mode(&self) -> bool {
        self.control & (1 << 12) != 0
    }

    /// A write to 3600000 to 37FFFFF: the register is in the address's bits 17 to 19, and what's written to it in
    /// bits 2 to 16, for an address in units of sixteen bytes.
    pub fn write_register(&mut self, address: u32) {
        let place = (address << 2) & 0x7_FFF0;
        match (address >> 17) & 7 {
            0 => self.vinit = place,
            1 => self.vstart = place,
            2 => self.vend = place,
            3 => self.cinit = place,
            4 => {
                self.sstart = place;
                self.sound_wants_more = false;
            }
            5 => self.send_next = place,
            6 => {
                self.sptr = self.sstart;
                self.send = self.send_next;
                self.sound_wants_more = true;
            }
            _ => {
                let pages_were = self.page_shift();
                self.control = address & 0x3FFC;
                if self.page_shift() != pages_were {
                    self.remap();
                }
            }
        }
    }

    /// The next sixteen bytes of sound: where they are, moving on to the next buffer at this one's end. With no new
    /// buffer given it goes round the last one again, as a stopped Archimedes does, buzzing.
    pub fn next_sound(&mut self) -> u32 {
        let now = self.sptr;
        if now == self.send {
            self.sptr = self.sstart;
            self.send = self.send_next;
            self.sound_wants_more = true;
        } else {
            self.sptr = (now + 16) & 0x7_FFF0;
        }
        now
    }

    /// A write to 3800000 and up: the RAM's page, its protection and the logical page, scattered through the
    /// address differently for each page size.
    pub fn write_translation(&mut self, address: u32) {
        let a = address;
        let (physical, logical) = match self.page_shift() {
            12 => (a & 0x7F, ((a >> 12) & 0x7FF) | ((a & 0xC00) << 1)),
            13 => (((a >> 1) & 0x3F) | ((a & 1) << 6), ((a >> 13) & 0x3FF) | (a & 0xC00)),
            14 => (((a >> 2) & 0x1F) | ((a & 3) << 5), ((a >> 14) & 0x1FF) | ((a >> 1) & 0x600)),
            _ => (((a >> 3) & 0xF) | ((a & 1) << 4) | ((a & 2) << 5) | ((a & 4) << 3), ((a >> 15) & 0xFF) | ((a >> 2) & 0x300)),
        };
        let old = self.pages[physical as usize].replace((logical as u16, ((a >> 8) & 3) as u8));
        self.sets += 1;
        self.set_at[physical as usize] = self.sets;
        if let Some((old, _)) = old {
            self.map_logical(u32::from(old));
        }
        self.map_logical(logical);
    }

    fn remap(&mut self) {
        self.map.fill(UNMAPPED);
        for page in self.pages.into_iter().flatten() {
            self.map_logical(u32::from(page.0));
        }
    }

    /// Works out one logical page's entries again, from whichever page of the RAM answers to it now.
    fn map_logical(&mut self, logical: u32) {
        let shift = self.page_shift();
        let found = (0..128).filter(|p| self.pages[*p].is_some_and(|(l, _)| u32::from(l) == logical)).max_by_key(|p| self.set_at[*p]);
        let fours = 1 << (shift - 12);
        for i in 0..fours {
            let entry = found.and_then(|physical| self.pages[physical].map(|(_, protection)| {
                let allows = match protection {
                    0 => USER_READS | USER_WRITES | OS_WRITES,
                    1 => USER_READS | OS_WRITES,
                    _ => 0,
                };
                ((physical as u32) << shift) + (i << 12) + allows
            }));
            if let Some(slot) = self.map.get_mut((logical * fours + i) as usize) {
                *slot = entry.unwrap_or(UNMAPPED);
            }
        }
    }
}
