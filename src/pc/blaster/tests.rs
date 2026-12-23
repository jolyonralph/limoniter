//! The Sound Blaster driven as programs drive it: its reset and detection, the DSP's answers, DMA transfers through
//! the board's own 8237, ADPCM, the IRQ and the Pro's mixer.

use super::*;
use crate::pc::dma::Dma;

/// Crystal ticks in a microsecond.
fn us(n: f64) -> u64 {
    (n * OSC_HZ / 1e6) as u64
}

/// A card with an 8237 and memory around it, and time that goes on.
struct Rig {
    card: Blaster,
    dma: Dma,
    memory: Vec<u8>,
    now: u64,
    /// When each IRQ rose, in microseconds.
    irqs: Vec<f64>,
    irq_was: bool,
}

impl Rig {
    fn new(model: Model) -> Rig {
        Rig { card: Blaster::new(Settings { model, ..Settings::default() }, 44_100), dma: Dma::default(), memory: vec![0x80; 0x20000], now: 0, irqs: Vec::new(), irq_was: false }
    }

    fn out(&mut self, port: u16, value: u8) {
        self.wait(1.0);
        self.card.write(port, value, self.now);
    }

    fn inp(&mut self, port: u16) -> u8 {
        self.wait(1.0);
        self.card.read(port, self.now)
    }

    /// Lets time go on, serving the card's DMA requests as the board would.
    fn wait(&mut self, microseconds: f64) {
        let end = self.now + us(microseconds);
        while self.now < end {
            self.now = (self.now + 14).min(end);
            self.card.run_to_tick(self.now);
            self.dma.set_dreq(1, self.card.dreq_up());
            if self.dma.pending() == Some(1) {
                let t = self.dma.transfer(1);
                let byte = self.memory[t.address as usize];
                self.card.dma_byte_in(byte);
                self.dma.set_dreq(1, self.card.dreq_up());
            }
            let irq = self.card.irq_up();
            if irq && !self.irq_was {
                self.irqs.push(self.now as f64 * 1e6 / OSC_HZ);
                // The handler answers it, as a program's would.
                self.card.read(0x22E, self.now);
            }
            self.irq_was = self.card.irq_up();
        }
    }

    /// Writes to the DSP once it isn't busy, as Creative's guide says to.
    fn dsp(&mut self, value: u8) {
        for _ in 0..1000 {
            if self.inp(0x22C) & 0x80 == 0 {
                break;
            }
        }
        self.out(0x22C, value);
    }

    /// Reads from the DSP once it has data, or None after a while.
    fn dsp_read(&mut self) -> Option<u8> {
        for _ in 0..1000 {
            if self.inp(0x22E) & 0x80 != 0 {
                return Some(self.inp(0x22A));
            }
        }
        None
    }

    fn reset(&mut self) -> Option<u8> {
        self.out(0x226, 1);
        self.wait(3.0);
        self.out(0x226, 0);
        self.dsp_read()
    }

    /// Channel 1 set to read `count` bytes from `address`, single transfers, auto-initialise if asked.
    fn program_dma(&mut self, address: u32, count: u16, auto: bool) {
        self.dma.write(0x0A, 0x05);
        self.dma.write(0x0C, 0);
        self.dma.write(0x0B, if auto { 0x59 } else { 0x49 });
        self.dma.write(0x02, address as u8);
        self.dma.write(0x02, (address >> 8) as u8);
        self.dma.write_page(0x83, (address >> 16) as u8);
        self.dma.write(0x03, (count - 1) as u8);
        self.dma.write(0x03, ((count - 1) >> 8) as u8);
        self.dma.write(0x0A, 0x01);
    }
}

/// The reset gives AAh, and each card's DSP says its own version.
#[test]
fn reset_and_versions() {
    for (model, version) in [(Model::Sb1, (1, 5)), (Model::Sb2, (2, 1)), (Model::Pro, (3, 0)), (Model::Pro2, (3, 2))] {
        let mut rig = Rig::new(model);
        assert_eq!(rig.reset(), Some(0xAA), "{model:?}");
        rig.dsp(0xE1);
        assert_eq!((rig.dsp_read(), rig.dsp_read()), (Some(version.0), Some(version.1)));
        assert_eq!(rig.dsp_read(), None);
    }
}

/// The AAh doesn't come before the reset bit is lowered, nor at once after: detection code waits for it.
#[test]
fn reset_answer_timing() {
    let mut rig = Rig::new(Model::Sb2);
    rig.out(0x226, 1);
    rig.wait(50.0);
    assert_eq!(rig.inp(0x22E) & 0x80, 0);
    rig.out(0x226, 0);
    assert_eq!(rig.inp(0x22E) & 0x80, 0);
    rig.wait(25.0);
    assert_eq!(rig.inp(0x22E) & 0x80, 0x80);
    assert_eq!(rig.inp(0x22A), 0xAA);
    // A card that isn't there reads FFh everywhere: here, ports outside the card's.
    assert_eq!(rig.card.read(0x22F + 1, rig.now), 0xFF);
}

/// E0h gives the byte inverted, E4h and E8h keep and give back a test byte, D8h tells of the speaker.
#[test]
fn identification_and_test_register() {
    let mut rig = Rig::new(Model::Sb2);
    rig.reset();
    rig.dsp(0xE0);
    rig.dsp(0x5A);
    assert_eq!(rig.dsp_read(), Some(0xA5));
    rig.dsp(0xE4);
    rig.dsp(0x3C);
    rig.dsp(0xE8);
    assert_eq!(rig.dsp_read(), Some(0x3C));
    rig.dsp(0xD8);
    assert_eq!(rig.dsp_read(), Some(0x00));
    rig.dsp(0xD1);
    rig.dsp(0xD8);
    assert_eq!(rig.dsp_read(), Some(0xFF));
}

/// F2h raises the IRQ, and reading +Eh answers it.
#[test]
fn forced_irq() {
    let mut rig = Rig::new(Model::Sb1);
    rig.reset();
    assert!(!rig.card.irq_up());
    rig.dsp(0xF2);
    assert!(rig.card.irq_up());
    rig.inp(0x22E);
    assert!(!rig.card.irq_up());
}

/// A single-cycle 8-bit transfer of 100 bytes at 10 kHz: the DMA's count runs out, the IRQ comes after the 100th
/// byte, about 10 ms in, and the DAC played what memory held.
#[test]
fn single_cycle_dma() {
    let mut rig = Rig::new(Model::Sb2);
    rig.reset();
    for i in 0..100 {
        rig.memory[0x1000 + i] = if (i / 10) % 2 == 0 { 0xC0 } else { 0x40 };
    }
    rig.program_dma(0x1000, 100, false);
    rig.dsp(0xD1);
    rig.dsp(0x40);
    rig.dsp(156); // 1,000,000 / (256 - 156) = 10 kHz
    let start = rig.now as f64 * 1e6 / OSC_HZ;
    rig.card.take();
    rig.dsp(0x14);
    rig.dsp(99);
    rig.dsp(0);
    rig.wait(12_000.0);
    assert_eq!(rig.irqs.len(), 1);
    let took = rig.irqs[0] - start;
    assert!((took - 10_000.0).abs() < 200.0, "{took}");
    assert_eq!(rig.dma.channels[1].count, 0xFFFF);
    assert!(rig.card.transfer.is_none());
    // A 500 Hz square was played.
    let frames = rig.card.take();
    let loud = frames.iter().filter(|f| f[0].abs() > 0.2).count();
    assert!(loud > 200, "{loud}");
}

/// Auto-initialise: an IRQ at each block's end, both the DSP and the 8237 going round, until DAh ends it after the
/// block that's playing.
#[test]
fn auto_init_blocks() {
    let mut rig = Rig::new(Model::Sb2);
    rig.reset();
    rig.program_dma(0x2000, 200, true);
    rig.dsp(0x40);
    rig.dsp(156);
    rig.dsp(0x48);
    rig.dsp(99);
    rig.dsp(0);
    rig.dsp(0x1C);
    rig.wait(45_000.0);
    assert_eq!(rig.irqs.len(), 4, "{:?}", rig.irqs);
    let gaps: Vec<f64> = rig.irqs.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.iter().all(|g| (g - 10_000.0).abs() < 100.0), "{gaps:?}");
    rig.dsp(0xDA);
    rig.wait(30_000.0);
    assert_eq!(rig.irqs.len(), 5);
    assert!(rig.card.transfer.is_none());
    // The DSP 1.x has no auto-initialise.
    let mut old = Rig::new(Model::Sb1);
    old.reset();
    old.program_dma(0x2000, 200, true);
    old.dsp(0x40);
    old.dsp(156);
    old.dsp(0x1C);
    old.wait(15_000.0);
    assert!(old.irqs.is_empty());
}

/// D0h pauses a transfer and D4h carries it on.
#[test]
fn pause_and_continue() {
    let mut rig = Rig::new(Model::Sb2);
    rig.reset();
    rig.program_dma(0x1000, 100, false);
    rig.dsp(0x40);
    rig.dsp(156);
    rig.dsp(0x14);
    rig.dsp(99);
    rig.dsp(0);
    rig.wait(5_000.0);
    rig.dsp(0xD0);
    let left = rig.dma.channels[1].count;
    rig.wait(20_000.0);
    assert_eq!(rig.dma.channels[1].count, left);
    assert!(rig.irqs.is_empty());
    rig.dsp(0xD4);
    rig.wait(7_000.0);
    assert_eq!(rig.irqs.len(), 1);
}

/// 4-bit ADPCM with a reference byte: the reference goes to the DAC as it is, then each nibble (high first) moves
/// it by the table, the step growing with big codes.
#[test]
fn adpcm_4_bit() {
    let mut rig = Rig::new(Model::Sb2);
    rig.reset();
    rig.memory[0x3000] = 0x80; // reference
    rig.memory[0x3001] = 0x77; // +7 (step 0 to 8), then +15 (step 8 to 16)
    rig.memory[0x3002] = 0xF1; // -30 (index 16|7 = 23, step 24), then +12 (index 24|1 = 25)
    rig.program_dma(0x3000, 3, false);
    rig.dsp(0x40);
    rig.dsp(156);
    rig.dsp(0x75);
    rig.dsp(2);
    rig.dsp(0);
    let mut seen = Vec::new();
    for _ in 0..80 {
        rig.wait(10.0);
        let dac = rig.card.dac[0];
        if seen.last() != Some(&dac) {
            seen.push(dac);
        }
    }
    // 80h; +7 = 87h; +15 = 96h; index 16|7: -30 = 78h, step 24; index 24|1: +12 = 84h.
    assert_eq!(seen, vec![0x80, 0x87, 0x96, 0x78, 0x84]);
    assert_eq!(rig.irqs.len(), 1);
}

/// 2-bit ADPCM plays four codes from each byte, highest first, and 2.6-bit three.
#[test]
fn adpcm_2_and_3_bit() {
    let mut rig = Rig::new(Model::Sb2);
    rig.reset();
    rig.memory[0x3000] = 0x80;
    rig.memory[0x3001] = 0b01_01_01_01; // each +1 then growing: index 1 (+1, step 2), 3 (+3, step 4), 5 (+6, step 6), 7 (+12, step 8)
    rig.program_dma(0x3000, 2, false);
    rig.dsp(0x40);
    rig.dsp(156);
    rig.dsp(0x17);
    rig.dsp(1);
    rig.dsp(0);
    rig.wait(800.0);
    assert_eq!(rig.card.dac[0], 0x80 + 1 + 3 + 6 + 12);
    let mut rig = Rig::new(Model::Sb2);
    rig.reset();
    rig.memory[0x3000] = 0x80;
    rig.memory[0x3001] = 0x6F; // codes 011, 011 and 11: +3 (step 4), +7 (index 7, step 8), then 101 (below)
    rig.program_dma(0x3000, 2, false);
    rig.dsp(0x40);
    rig.dsp(156);
    rig.dsp(0x77);
    rig.dsp(1);
    rig.dsp(0);
    rig.wait(800.0);
    // The last code is 101: sign, magnitude 1, index 8|1 = 9: 6.
    assert_eq!(rig.card.dac[0], 0x80 + 3 + 7 - 6);
}

/// 80h plays silence for a count of samples, then raises the IRQ.
#[test]
fn silence_then_irq() {
    let mut rig = Rig::new(Model::Sb1);
    rig.reset();
    rig.dsp(0x40);
    rig.dsp(206); // 20 kHz
    let start = rig.now as f64 * 1e6 / OSC_HZ;
    rig.dsp(0x80);
    rig.dsp(199);
    rig.dsp(0);
    rig.wait(12_000.0);
    assert_eq!(rig.irqs.len(), 1);
    assert!((rig.irqs[0] - start - 10_000.0).abs() < 200.0, "{:?}", rig.irqs);
}

/// Direct output is heard only with the speaker on.
#[test]
fn direct_output_and_speaker() {
    let mut rig = Rig::new(Model::Sb2);
    rig.reset();
    let level = |rig: &mut Rig| {
        rig.card.take();
        for i in 0..400 {
            rig.dsp(0x10);
            rig.dsp(if (i / 20) % 2 == 0 { 0xF0 } else { 0x10 });
            rig.wait(20.0);
        }
        rig.card.take().iter().fold(0f32, |a, f| a.max(f[0].abs()))
    };
    let off = level(&mut rig);
    rig.dsp(0xD1);
    let on = level(&mut rig);
    assert!(off < 0.01 && on > 0.3, "{off} {on}");
}

/// A high-speed transfer takes no commands until it ends; a reset stops it.
#[test]
fn high_speed() {
    let mut rig = Rig::new(Model::Sb2);
    rig.reset();
    rig.program_dma(0x1000, 1000, true);
    rig.dsp(0x40);
    rig.dsp(233); // 43.5 kHz
    rig.dsp(0x48);
    rig.dsp(0xE7);
    rig.dsp(0x03);
    rig.dsp(0x90);
    rig.wait(1_000.0);
    rig.out(0x22C, 0xE1);
    rig.wait(100.0);
    assert_eq!(rig.inp(0x22E) & 0x80, 0);
    assert!(rig.card.transfer.is_some());
    assert_eq!(rig.reset(), Some(0xAA));
    assert!(rig.card.transfer.is_none());
}

/// The Pro's mixer keeps its registers and goes back to its reset values; stereo sends the bytes left and right in
/// turn.
#[test]
fn pro_mixer_and_stereo() {
    let mut rig = Rig::new(Model::Pro);
    rig.reset();
    rig.out(0x224, 0x22);
    assert_eq!(rig.inp(0x225), 0x99);
    rig.out(0x225, 0xFF);
    assert_eq!(rig.inp(0x225), 0xFF);
    rig.out(0x224, 0x00);
    rig.out(0x225, 0x00);
    rig.out(0x224, 0x22);
    assert_eq!(rig.inp(0x225), 0x99);
    rig.out(0x224, 0x0E);
    rig.out(0x225, 0x02);
    for i in 0..200 {
        rig.memory[0x4000 + i] = if i % 2 == 0 { 0xF0 } else { 0x80 };
    }
    rig.program_dma(0x4000, 200, false);
    rig.dsp(0xD1);
    rig.dsp(0x40);
    rig.dsp(206);
    rig.card.take();
    rig.dsp(0x14);
    rig.dsp(199);
    rig.dsp(0);
    rig.wait(5_000.0);
    let frames = rig.card.take();
    let (left, right) = frames.iter().fold((0f32, 0f32), |(l, r), f| (l.max(f[0].abs()), r.max(f[1].abs())));
    assert!(left > 0.3 && right < 0.05, "{left} {right}");
    // A 2.0 has no mixer there.
    let mut sb2 = Rig::new(Model::Sb2);
    sb2.out(0x224, 0x22);
    assert_eq!(sb2.inp(0x225), 0xFF);
}

/// The FM chips answer at +8 and at 388h; the Pro 2's is an OPL3 (no bits 1 and 2 in its status), the others OPL2s.
#[test]
fn fm_detection() {
    for (model, low_bits) in [(Model::Sb1, 0x06), (Model::Pro, 0x06), (Model::Pro2, 0x00)] {
        let mut rig = Rig::new(model);
        for port in [0x228u16, 0x388] {
            rig.out(port, 4);
            rig.out(port + 1, 0x60);
            rig.out(port, 4);
            rig.out(port + 1, 0x80);
            let before = rig.inp(port);
            rig.out(port, 2);
            rig.out(port + 1, 0xFF);
            rig.out(port, 4);
            rig.out(port + 1, 0x21);
            rig.wait(100.0);
            let after = rig.inp(port);
            assert_eq!((before & 0xE0, after & 0xE0, after & 0x06), (0, 0xC0, low_bits), "{model:?} {port:X}");
        }
    }
}

/// The BLASTER setting for each card.
#[test]
fn blaster_setting() {
    assert_eq!(Settings::default().blaster(), "A220 I7 D1 T3");
    assert_eq!(Settings { model: Model::Pro2, base: 0x240, irq: 5, dma: 1 }.blaster(), "A240 I5 D1 T4");
}

/// The card as the machine sees it, through the slot: processor clocks at 4.77 MHz, IRQ and DMA lines as bits, the
/// sound at the slot's rate.
#[test]
fn through_the_slot() {
    use crate::pc::card::{Card, Slot};
    let mut card: Box<dyn Card> = Box::new(Blaster::new(Settings::default(), 44_100));
    card.plug(Slot::default());
    card.io_write(0x226, 1, 100);
    card.io_write(0x226, 0, 200);
    // 20 microseconds is about 95 clocks.
    assert_eq!(card.io_read(0x22E, 250).0 & 0x80, 0);
    assert_eq!(card.io_read(0x22E, 400).0 & 0x80, 0x80);
    assert_eq!(card.io_read(0x22A, 410).0, 0xAA);
    card.io_write(0x22C, 0xF2, 500);
    assert_eq!(card.irq(), 1 << 7);
    card.io_write(0x22C, 0x40, 600);
    card.io_write(0x22C, 156, 700);
    card.io_write(0x22C, 0x14, 800);
    card.io_write(0x22C, 9, 900);
    card.io_write(0x22C, 0, 1000);
    card.run_to(2000);
    assert_eq!(card.dreq(), 1 << 1);
    card.dma_write(1, 0xFF);
    assert_eq!(card.dreq(), 0);
    card.run_to(4_772_727);
    let frames = card.take_sound().len();
    assert!((47_900..=48_100).contains(&frames), "{frames}");
    let blaster = card.as_any().downcast_ref::<Blaster>().map(|b| b.settings.blaster());
    assert_eq!(blaster.as_deref(), Some("A220 I7 D1 T3"));
}
