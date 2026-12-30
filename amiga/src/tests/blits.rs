//! The blitter against the same work done plainly, a bit at a time, and its timings from the manual's table.

use super::*;

/// A blit's registers. `modulo`, `pointers` and `data` are A's, B's, C's and D's.
#[derive(Clone, Copy, Debug)]
struct Blit {
    con0: u16,
    con1: u16,
    masks: [u16; 2],
    pointers: [u32; 4],
    modulo: [i16; 4],
    data: [u16; 3],
    width: usize,
    height: usize,
}

impl Blit {
    /// Starts it, and says how many clocks it takes with the bus to itself, the refresh's turns left out.
    fn run(&self, b: &mut Board) -> usize {
        set(b, &[(BLTCON0, self.con0), (BLTCON1, self.con1), (BLTAFWM, self.masks[0]), (BLTALWM, self.masks[1])]);
        for (i, at) in [2, 1, 0, 3].into_iter().enumerate() {
            let i = i as u16;
            set(b, &[(BLTCPT + i * 4, (self.pointers[at] >> 16) as u16), (BLTCPT + i * 4 + 2, self.pointers[at] as u16), (BLTCMOD + i * 2, self.modulo[at] as u16)]);
            if at < 3 {
                set(b, &[(BLTCDAT + i * 2, self.data[at])]);
            }
        }
        set(b, &[(BLTSIZE, (self.height as u16) << 6 | self.width as u16)]);
        let mut clocks = 0;
        while b.agnus.read(DMACONR).unwrap() & 0x4000 != 0 {
            clocks += usize::from(b.clock(None).1.agnus_out.owner != Owner::Refresh);
            assert!(clocks < 1_000_000);
        }
        assert!(b.clock(None).1.agnus_out.blitter_done, "the interrupt's pulse");
        clocks
    }

    /// The same done plainly: whole rows as strings of bits.
    fn plainly(&self, memory: &mut [u16]) -> bool {
        let down = self.con1 & 2 != 0;
        let used = |i: usize| self.con0 >> (11 - i) & 1 != 0;
        let mut at = self.pointers.map(|p| p as i64);
        let mut before = [0u16; 2];
        let mut zero = true;
        for _ in 0..self.height {
            let mut carry = self.con1 & 4 != 0;
            for x in 0..self.width {
                let mut words = self.data;
                for i in 0..3 {
                    if used(i) {
                        words[i] = memory[at[i] as usize / 2];
                    }
                }
                if x == 0 {
                    words[0] &= self.masks[0];
                }
                if x + 1 == self.width {
                    words[0] &= self.masks[1];
                }
                let shifted = |i: usize, by: u16| {
                    // Bit n of the result comes from `by` places to its left (or its right, going down).
                    (0..16).fold(0u16, |all, n| {
                        let from = if down { n - i32::from(by) } else { n + i32::from(by) };
                        let bit = if (0..16).contains(&from) { words[i] >> from & 1 } else { before[i] >> (from & 15) & 1 };
                        all | bit << n
                    })
                };
                let (a, y) = (shifted(0, self.con0 >> 12), shifted(1, self.con1 >> 12));
                before = [words[0], words[1]];
                let mut word = (0..16).fold(0u16, |all, n| {
                    let case = (a >> n & 1) << 2 | (y >> n & 1) << 1 | words[2] >> n & 1;
                    all | (self.con0 >> case & 1) << n
                });
                if self.con1 & 0x18 != 0 {
                    let edges = word;
                    word = (0..16).fold(0, |all, n| {
                        let edge = edges >> n & 1 != 0;
                        let inside = carry;
                        carry ^= edge;
                        let set = if self.con1 & 0x10 != 0 { inside != edge } else { inside || edge };
                        all | u16::from(set) << n
                    });
                }
                zero &= word == 0;
                if used(3) {
                    memory[at[3] as usize / 2] = word;
                }
                for i in 0..4 {
                    if used(i) {
                        let by = 2 + if x + 1 == self.width { i64::from(self.modulo[i]) } else { 0 };
                        at[i] += if down { -by } else { by };
                    }
                }
            }
        }
        zero
    }
}

/// Numbers with no pattern, the same each time.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u16 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 24) as u16
    }
}

fn blitting() -> Board {
    let mut b = Board::new(false, 512);
    set(&mut b, &[(DMACON, SETCLR | DMAEN | BLTEN)]);
    b
}

#[test]
fn blits_do_what_they_do_plainly() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut b = blitting();
    for round in 0..3000 {
        for word in &mut b.memory[0x8000..0xC000] {
            *word = random.next();
        }
        let down = round % 3 == 0;
        let filling = [0, 0, 8, 0x10][usize::from(random.next() & 3)] | random.next() & 4;
        let start = if down { 0x1_1000 } else { 0x1_0400 };
        let blit = Blit {
            con0: random.next(),
            con1: random.next() & 0xF000 | if down { 2 | filling } else { 0 },
            masks: [random.next(), random.next()],
            // Close together at times, so that some blits read what they've written.
            pointers: [0, 1, 2, 3].map(|i| start + i * 0x1000 * u32::from(round % 5 != 0) + u32::from(random.next() & 0x3E)),
            modulo: [0; 4].map(|_: i16| (random.next() & 0x3E) as i16 - 16),
            data: [random.next(), random.next(), random.next()],
            width: 1 + usize::from(random.next() % 9),
            height: 1 + usize::from(random.next() % 9),
        };
        if round % 5 == 0 && blit.con0 & 0x100 != 0 {
            // One word is always on its way while the next is read, which the plain way doesn't copy.
            continue;
        }
        let mut memory = b.memory.clone();
        let zero = blit.plainly(&mut memory);
        blit.run(&mut b);
        assert!(memory == b.memory, "round {round}: {blit:x?}");
        assert_eq!(b.agnus.read(DMACONR).unwrap() & 0x2000 != 0, zero, "round {round}: {blit:x?}");
    }
}

#[test]
fn a_blit_takes_the_manuals_clocks() {
    // For each way of using the channels, the clocks for a word; one more ends a blit that writes.
    for (used, each) in [2, 2, 2, 3, 3, 3, 3, 4, 2, 2, 2, 3, 3, 3, 3, 4].into_iter().enumerate() {
        let blit = Blit {
            con0: (used as u16) << 8 | 0xCA,
            con1: 0,
            masks: [0xFFFF; 2],
            pointers: [0x1_0000, 0x1_1000, 0x1_2000, 0x1_3000],
            modulo: [0; 4],
            data: [0; 3],
            width: 10,
            height: 8,
        };
        assert_eq!(blit.run(&mut blitting()), 80 * each + (used & 1), "channels {used:x}");
    }
}

/// A line's registers, from the manual's recipe, on a bitmap 40 bytes wide.
fn line(from: (i32, i32), to: (i32, i32), single: bool) -> Blit {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let (long, short) = (dx.abs().max(dy.abs()), dx.abs().min(dy.abs()));
    let octant = match (dx.abs() >= dy.abs(), dx < 0, dy < 0) {
        (true, false, false) => 0x10,
        (true, false, true) => 0x18,
        (true, true, false) => 0x14,
        (true, true, true) => 0x1C,
        (false, false, false) => 0,
        (false, true, false) => 8,
        (false, false, true) => 4,
        (false, true, true) => 0xC,
    };
    let sum = 4 * short - 2 * long;
    let at = 0x1_0000 + from.1 as u32 * 40 + (from.0 as u32 >> 4) * 2;
    Blit {
        con0: (from.0 as u16 & 15) << 12 | 0x0BCA,
        con1: octant | 1 | if sum < 0 { 0x40 } else { 0 } | if single { 2 } else { 0 },
        masks: [0xFFFF; 2],
        pointers: [sum as u32 & 0xFFFF, 0, at, at],
        modulo: [(4 * (short - long)) as i16, (4 * short) as i16, 40, 40],
        data: [0x8000, 0xFFFF, 0],
        width: 2,
        height: long as usize + 1,
    }
}

#[test]
fn lines_go_every_way_and_reach_their_ends() {
    for to in [(200, 60), (110, 90), (90, 95), (10, 70), (15, 40), (80, 2), (120, 3), (190, 30), (100, 90), (180, 50), (150, 0), (150, 100)] {
        let from = (100i32, 50i32);
        let mut b = blitting();
        let long = (to.0 - from.0).abs().max((to.1 - from.1).abs());
        let clocks = line(from, to, false).run(&mut b);
        assert_eq!(clocks as i32, (long + 1) * 4);
        let mut found = Vec::new();
        for y in 0..128 {
            for x in 0..320 {
                if b.memory[0x8000 + y * 20 + x / 16] >> (15 - x % 16) & 1 != 0 {
                    found.push((x as i32, y as i32));
                }
            }
        }
        assert_eq!(found.len() as i32, long + 1, "to {to:?}");
        assert!(found.contains(&from) && found.contains(&to), "to {to:?}: {found:?}");
        // Every pixel within half of one from the true line.
        for (x, y) in found {
            let across = (x - from.0) * (to.1 - from.1) - (y - from.1) * (to.0 - from.0);
            assert!(across.abs() * 2 <= long, "to {to:?}, at {x},{y}");
        }
        // One pixel a row, for filling.
        let mut b = blitting();
        line(from, to, true).run(&mut b);
        for y in 0..128 {
            let lit: u32 = b.memory[0x8000 + y * 20..][..20].iter().map(|w| w.count_ones()).sum();
            assert_eq!(lit, u32::from((from.1.min(to.1)..=from.1.max(to.1)).contains(&(y as i32))), "to {to:?}, row {y}");
        }
    }
}

#[test]
fn the_blitter_gives_the_processor_a_turn_in_four_unless_it_is_told_not_to() {
    let blit = Blit {
        con0: 0x0FCA,
        con1: 0,
        masks: [0xFFFF; 2],
        pointers: [0x1_0000, 0x1_1000, 0x1_2000, 0x1_3000],
        modulo: [0; 4],
        data: [0; 3],
        width: 20,
        height: 20,
    };
    for (nasty, most) in [(false, 5), (true, 400)] {
        let mut b = blitting();
        if nasty {
            set(&mut b, &[(DMACON, SETCLR | BLTPRI)]);
        }
        let mut other = blit;
        other.height = 1;
        other.run(&mut b);
        set(&mut b, &[(BLTSIZE, 20 << 6 | 20)]);
        while b.agnus.beam().1 != 40 {
            b.clock(None);
        }
        let waits: Vec<u32> = (0..20).map(|_| b.access(Access::ReadMemory(0)).1).collect();
        if nasty {
            assert!(waits[0] > most, "{waits:?}");
        } else {
            assert!(waits[2..].iter().all(|&w| w == 4), "{waits:?}");
        }
    }
}
