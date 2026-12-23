//! Yamaha's OPL2 (YM3812) and OPL3 (YMF262) FM chips: the AdLib's and the Sound Blaster's music. A port to safe
//! Rust of Aaron Giles's **ymfm** (its `ymfm.h`, `ymfm_fm.h`, `ymfm_fm.ipp`, `ymfm_opl.h` and `ymfm_opl.cpp`, only
//! the parts the two chips use), kept exact: the same tables, the same integer arithmetic and the same order of
//! steps, so a register write gives the very samples ymfm gives. ymfm's licence, which travels with this port:
//!
//! > BSD 3-Clause License
//! >
//! > Copyright (c) 2021, Aaron Giles
//! > All rights reserved.
//! >
//! > Redistribution and use in source and binary forms, with or without modification, are permitted provided that
//! > the following conditions are met:
//! >
//! > 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the
//! >    following disclaimer.
//! > 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
//! >    following disclaimer in the documentation and/or other materials provided with the distribution.
//! > 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or
//! >    promote products derived from this software without specific prior written permission.
//! >
//! > THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED
//! > WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
//! > PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY
//! > DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
//! > PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
//! > CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR
//! > OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH
//! > DAMAGE.
//!
//! What's ours: the timers are counted here in the chip's input clocks (ymfm hands them to its host), and time is
//! given in ticks of the PC's 14.31818 MHz crystal, which both chips' clocks divide exactly (the OPL2's 3.58 MHz is
//! a quarter of it, the OPL3's is the same). Both make a sample every 288 ticks, 49,716 a second.

/// The PC's crystal, in ticks a second: the unit of time for the sound cards.
pub const OSC_HZ: f64 = 14_318_180.0;

/// Crystal ticks to one of the chip's samples (72 OPL2 clocks of 3.58 MHz, 288 OPL3 clocks of 14.3 MHz).
pub const TICKS_PER_SAMPLE: u64 = 288;

// The envelope's states, numbered as ymfm numbers them (depress and reverb belong to other chips).
const EG_DEPRESS: usize = 0;
const EG_ATTACK: usize = 1;
const EG_DECAY: usize = 2;
const EG_SUSTAIN: usize = 3;
const EG_RELEASE: usize = 4;
const EG_STATES: usize = 6;

const EG_MAX: u32 = 0x3ff;
const EG_QUIET: u32 = 0x380;
const EG_ATTACK_FULL: u32 = 62;

const KEYON_NORMAL: u32 = 0;
const KEYON_RHYTHM: u32 = 1;
const KEYON_CSM: u32 = 2;

const PHASE_STEP_DYNAMIC: u32 = 1;
const RHYTHM_CHANNEL: u32 = 0xff;
const WAVEFORM_LENGTH: usize = 0x400;
const REG_MODE: u16 = 0x04;

const STATUS_TIMERA: u8 = 0x40;
const STATUS_TIMERB: u8 = 0x20;
const STATUS_IRQ: u8 = 0x80;

fn bitfield(value: u32, start: u32, length: u32) -> u32 {
    (value >> start) & ((1 << length) - 1)
}

fn bit(value: u32, start: u32) -> u32 {
    bitfield(value, start, 1)
}

/// ymfm's `roundtrip_fp`: the YM3812's DAC keeps a 10-bit mantissa and a 3-bit exponent, so small detail is lost.
fn roundtrip_fp(value: i32) -> i32 {
    if value < -32768 {
        return -32768;
    }
    if value > 32767 {
        return 32767;
    }
    let scanvalue = value ^ (value >> 31);
    let exponent = 7 - ((scanvalue << 17) as u32).leading_zeros() as i32;
    let exponent = exponent.max(1) - 1;
    let mask = (1i32 << exponent) - 1;
    value & !mask
}

/// The logarithmic attenuation of a quarter of a sine, from the chip's own ROM.
#[rustfmt::skip]
const SIN_TABLE: [u16; 256] = [
    0x859,0x6c3,0x607,0x58b,0x52e,0x4e4,0x4a6,0x471,0x443,0x41a,0x3f5,0x3d3,0x3b5,0x398,0x37e,0x365,
    0x34e,0x339,0x324,0x311,0x2ff,0x2ed,0x2dc,0x2cd,0x2bd,0x2af,0x2a0,0x293,0x286,0x279,0x26d,0x261,
    0x256,0x24b,0x240,0x236,0x22c,0x222,0x218,0x20f,0x206,0x1fd,0x1f5,0x1ec,0x1e4,0x1dc,0x1d4,0x1cd,
    0x1c5,0x1be,0x1b7,0x1b0,0x1a9,0x1a2,0x19b,0x195,0x18f,0x188,0x182,0x17c,0x177,0x171,0x16b,0x166,
    0x160,0x15b,0x155,0x150,0x14b,0x146,0x141,0x13c,0x137,0x133,0x12e,0x129,0x125,0x121,0x11c,0x118,
    0x114,0x10f,0x10b,0x107,0x103,0x0ff,0x0fb,0x0f8,0x0f4,0x0f0,0x0ec,0x0e9,0x0e5,0x0e2,0x0de,0x0db,
    0x0d7,0x0d4,0x0d1,0x0cd,0x0ca,0x0c7,0x0c4,0x0c1,0x0be,0x0bb,0x0b8,0x0b5,0x0b2,0x0af,0x0ac,0x0a9,
    0x0a7,0x0a4,0x0a1,0x09f,0x09c,0x099,0x097,0x094,0x092,0x08f,0x08d,0x08a,0x088,0x086,0x083,0x081,
    0x07f,0x07d,0x07a,0x078,0x076,0x074,0x072,0x070,0x06e,0x06c,0x06a,0x068,0x066,0x064,0x062,0x060,
    0x05e,0x05c,0x05b,0x059,0x057,0x055,0x053,0x052,0x050,0x04e,0x04d,0x04b,0x04a,0x048,0x046,0x045,
    0x043,0x042,0x040,0x03f,0x03e,0x03c,0x03b,0x039,0x038,0x037,0x035,0x034,0x033,0x031,0x030,0x02f,
    0x02e,0x02d,0x02b,0x02a,0x029,0x028,0x027,0x026,0x025,0x024,0x023,0x022,0x021,0x020,0x01f,0x01e,
    0x01d,0x01c,0x01b,0x01a,0x019,0x018,0x017,0x017,0x016,0x015,0x014,0x014,0x013,0x012,0x011,0x011,
    0x010,0x00f,0x00f,0x00e,0x00d,0x00d,0x00c,0x00c,0x00b,0x00a,0x00a,0x009,0x009,0x008,0x008,0x007,
    0x007,0x007,0x006,0x006,0x005,0x005,0x005,0x004,0x004,0x004,0x003,0x003,0x003,0x002,0x002,0x002,
    0x002,0x001,0x001,0x001,0x001,0x001,0x001,0x001,0x000,0x000,0x000,0x000,0x000,0x000,0x000,0x000,
];

fn abs_sin_attenuation(input: u32) -> u32 {
    let input = if bit(input, 8) != 0 { !input } else { input };
    u32::from(SIN_TABLE[(input & 0xff) as usize])
}

/// The chip's exponent ROM, each entry `(x | 0x400) << 2` as ymfm writes it.
#[rustfmt::skip]
const POWER_RAW: [u16; 256] = [
    0x3fa,0x3f5,0x3ef,0x3ea,0x3e4,0x3df,0x3da,0x3d4,0x3cf,0x3c9,0x3c4,0x3bf,0x3b9,0x3b4,0x3ae,0x3a9,
    0x3a4,0x39f,0x399,0x394,0x38f,0x38a,0x384,0x37f,0x37a,0x375,0x370,0x36a,0x365,0x360,0x35b,0x356,
    0x351,0x34c,0x347,0x342,0x33d,0x338,0x333,0x32e,0x329,0x324,0x31f,0x31a,0x315,0x310,0x30b,0x306,
    0x302,0x2fd,0x2f8,0x2f3,0x2ee,0x2e9,0x2e5,0x2e0,0x2db,0x2d6,0x2d2,0x2cd,0x2c8,0x2c4,0x2bf,0x2ba,
    0x2b5,0x2b1,0x2ac,0x2a8,0x2a3,0x29e,0x29a,0x295,0x291,0x28c,0x288,0x283,0x27f,0x27a,0x276,0x271,
    0x26d,0x268,0x264,0x25f,0x25b,0x257,0x252,0x24e,0x249,0x245,0x241,0x23c,0x238,0x234,0x230,0x22b,
    0x227,0x223,0x21e,0x21a,0x216,0x212,0x20e,0x209,0x205,0x201,0x1fd,0x1f9,0x1f5,0x1f0,0x1ec,0x1e8,
    0x1e4,0x1e0,0x1dc,0x1d8,0x1d4,0x1d0,0x1cc,0x1c8,0x1c4,0x1c0,0x1bc,0x1b8,0x1b4,0x1b0,0x1ac,0x1a8,
    0x1a4,0x1a0,0x19c,0x199,0x195,0x191,0x18d,0x189,0x185,0x181,0x17e,0x17a,0x176,0x172,0x16f,0x16b,
    0x167,0x163,0x160,0x15c,0x158,0x154,0x151,0x14d,0x149,0x146,0x142,0x13e,0x13b,0x137,0x134,0x130,
    0x12c,0x129,0x125,0x122,0x11e,0x11b,0x117,0x114,0x110,0x10c,0x109,0x106,0x102,0x0ff,0x0fb,0x0f8,
    0x0f4,0x0f1,0x0ed,0x0ea,0x0e7,0x0e3,0x0e0,0x0dc,0x0d9,0x0d6,0x0d2,0x0cf,0x0cc,0x0c8,0x0c5,0x0c2,
    0x0be,0x0bb,0x0b8,0x0b5,0x0b1,0x0ae,0x0ab,0x0a8,0x0a4,0x0a1,0x09e,0x09b,0x098,0x094,0x091,0x08e,
    0x08b,0x088,0x085,0x082,0x07e,0x07b,0x078,0x075,0x072,0x06f,0x06c,0x069,0x066,0x063,0x060,0x05d,
    0x05a,0x057,0x054,0x051,0x04e,0x04b,0x048,0x045,0x042,0x03f,0x03c,0x039,0x036,0x033,0x030,0x02d,
    0x02a,0x028,0x025,0x022,0x01f,0x01c,0x019,0x016,0x014,0x011,0x00e,0x00b,0x008,0x006,0x003,0x000,
];

fn attenuation_to_volume(input: u32) -> u32 {
    let entry = (u32::from(POWER_RAW[(input & 0xff) as usize]) | 0x400) << 2;
    entry.checked_shr(input >> 8).unwrap_or(0)
}

#[rustfmt::skip]
const INCREMENT_TABLE: [u32; 64] = [
    0x00000000, 0x00000000, 0x10101010, 0x10101010,
    0x10101010, 0x10101010, 0x11101110, 0x11101110,
    0x10101010, 0x10111010, 0x11101110, 0x11111110,
    0x10101010, 0x10111010, 0x11101110, 0x11111110,
    0x10101010, 0x10111010, 0x11101110, 0x11111110,
    0x10101010, 0x10111010, 0x11101110, 0x11111110,
    0x10101010, 0x10111010, 0x11101110, 0x11111110,
    0x10101010, 0x10111010, 0x11101110, 0x11111110,
    0x10101010, 0x10111010, 0x11101110, 0x11111110,
    0x10101010, 0x10111010, 0x11101110, 0x11111110,
    0x10101010, 0x10111010, 0x11101110, 0x11111110,
    0x10101010, 0x10111010, 0x11101110, 0x11111110,
    0x11111111, 0x21112111, 0x21212121, 0x22212221,
    0x22222222, 0x42224222, 0x42424242, 0x44424442,
    0x44444444, 0x84448444, 0x84848484, 0x88848884,
    0x88888888, 0x88888888, 0x88888888, 0x88888888,
];

fn attenuation_increment(rate: u32, index: u32) -> u32 {
    bitfield(INCREMENT_TABLE[rate as usize], 4 * index, 4)
}

fn effective_rate(rawrate: u32, ksr: u32) -> u32 {
    if rawrate == 0 { 0 } else { (rawrate + ksr).min(63) }
}

fn opl_key_scale_atten(block: u32, fnum_4msb: u32) -> u32 {
    const FNUM_TO_ATTEN: [i32; 16] = [0, 24, 32, 37, 40, 43, 45, 47, 48, 50, 51, 52, 53, 54, 55, 56];
    let result = FNUM_TO_ATTEN[fnum_4msb as usize] - 8 * (block ^ 7) as i32;
    result.max(0) as u32
}

fn opl_compute_phase_step(block_freq: u32, multiple: u32, lfo_raw_pm: i32) -> u32 {
    let mut fnum = bitfield(block_freq, 0, 10) << 2;
    fnum = fnum.wrapping_add(((lfo_raw_pm * bitfield(block_freq, 7, 3) as i32) >> 1) as u32);
    fnum &= 0xfff;
    let block = bitfield(block_freq, 10, 3);
    let phase_step = (fnum << block) >> 2;
    (phase_step * multiple) >> 1
}

/// The eight waveforms, made once: the OPL2 has the first four (when register 1's bit 5 allows), the OPL3 all.
fn waveforms() -> &'static [[u16; WAVEFORM_LENGTH]; 8] {
    static MADE: std::sync::OnceLock<Box<[[u16; WAVEFORM_LENGTH]; 8]>> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let mut wf = Box::new([[0u16; WAVEFORM_LENGTH]; 8]);
        for (i, slot) in (0u32..).zip(wf[0].iter_mut()) {
            *slot = (abs_sin_attenuation(i) | (bit(i, 9) << 15)) as u16;
        }
        let zeroval = wf[0][0];
        for index in 0..WAVEFORM_LENGTH {
            let i = index as u32;
            let w0 = wf[0][index];
            wf[1][index] = if bit(i, 9) != 0 { zeroval } else { w0 };
            wf[2][index] = w0 & 0x7fff;
            wf[3][index] = if bit(i, 8) != 0 { zeroval } else { w0 & 0x7fff };
            // ymfm reads past the end of waveform 0 here for the second half, but only where bit 9 is clear, so
            // `index * 2` stays inside it.
            wf[4][index] = if bit(i, 9) != 0 { zeroval } else { wf[0][(index * 2) % WAVEFORM_LENGTH] };
            wf[5][index] = if bit(i, 9) != 0 { zeroval } else { wf[0][(index * 2) & 0x1ff] };
            wf[6][index] = (bit(i, 9) << 15) as u16;
            wf[7][index] = ((if bit(i, 9) != 0 { i ^ 0x13ff } else { i }) << 3) as u16;
        }
        wf
    })
}

/// What an operator works out from the registers when they change (ymfm's `opdata_cache`).
#[derive(Clone, Copy, Debug, Default)]
struct Cache {
    waveform: usize,
    phase_step: u32,
    total_level: u32,
    block_freq: u32,
    multiple: u32,
    eg_sustain: u32,
    eg_rate: [u8; EG_STATES],
}

/// Which chip: the YM3812 (OPL2) or the YMF262 (OPL3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Revision {
    Opl2,
    Opl3,
}

/// The registers and the noise and LFO counters (ymfm's `opl_registers_base`).
#[derive(Clone)]
struct Regs {
    opl3: bool,
    lfo_am_counter: u16,
    lfo_pm_counter: u16,
    noise_lfsr: u32,
    lfo_am: u8,
    data: Vec<u8>,
}

impl Regs {
    fn new(opl3: bool) -> Regs {
        Regs { opl3, lfo_am_counter: 0, lfo_pm_counter: 0, noise_lfsr: 1, lfo_am: 0, data: vec![0; if opl3 { 0x200 } else { 0x100 }] }
    }

    fn reset(&mut self) {
        self.data.fill(0);
    }

    fn channels(&self) -> usize {
        if self.opl3 { 18 } else { 9 }
    }

    fn channel_offset(&self, chnum: usize) -> u32 {
        if self.opl3 { (chnum % 9) as u32 + 0x100 * (chnum / 9) as u32 } else { chnum as u32 }
    }

    fn operator_offset(&self, opnum: usize) -> u32 {
        let o = opnum as u32;
        if self.opl3 { (o % 18) + 2 * ((o % 18) / 6) + 0x100 * (o / 18) } else { o + 2 * (o / 6) }
    }

    fn byte(&self, offset: u32, start: u32, count: u32, extra: u32) -> u32 {
        bitfield(u32::from(self.data[(offset + extra) as usize]), start, count)
    }

    fn waveform_enable(&self) -> u32 {
        if self.opl3 { 1 } else { self.byte(0x01, 5, 1, 0) }
    }
    fn timer_a_value(&self) -> u32 {
        self.byte(0x02, 0, 8, 0) * 4
    }
    fn timer_b_value(&self) -> u32 {
        self.byte(0x03, 0, 8, 0)
    }
    fn status_mask(&self) -> u8 {
        (self.byte(0x04, 0, 8, 0) & 0x78) as u8
    }
    fn irq_reset(&self) -> u32 {
        self.byte(0x04, 7, 1, 0)
    }
    fn reset_timer_b(&self) -> u32 {
        self.byte(0x04, 7, 1, 0) | self.byte(0x04, 5, 1, 0)
    }
    fn reset_timer_a(&self) -> u32 {
        self.byte(0x04, 7, 1, 0) | self.byte(0x04, 6, 1, 0)
    }
    fn load_timer_b(&self) -> u32 {
        self.byte(0x04, 1, 1, 0)
    }
    fn load_timer_a(&self) -> u32 {
        self.byte(0x04, 0, 1, 0)
    }
    fn csm(&self) -> u32 {
        if self.opl3 { 0 } else { self.byte(0x08, 7, 1, 0) }
    }
    fn note_select(&self) -> u32 {
        self.byte(0x08, 6, 1, 0)
    }
    fn lfo_am_depth(&self) -> u32 {
        self.byte(0xbd, 7, 1, 0)
    }
    fn lfo_pm_depth(&self) -> u32 {
        self.byte(0xbd, 6, 1, 0)
    }
    fn rhythm_enable(&self) -> u32 {
        self.byte(0xbd, 5, 1, 0)
    }
    fn newflag(&self) -> u32 {
        if self.opl3 { self.byte(0x105, 0, 1, 0) } else { 0 }
    }
    fn fourop_enable(&self) -> u32 {
        if self.opl3 { self.byte(0x104, 0, 6, 0) } else { 0 }
    }
    fn ch_block_freq(&self, choffs: u32) -> u32 {
        (self.byte(0xb0, 0, 5, choffs) << 8) | self.byte(0xa0, 0, 8, choffs)
    }
    fn ch_feedback(&self, choffs: u32) -> u32 {
        self.byte(0xc0, 1, 3, choffs)
    }
    fn ch_algorithm(&self, choffs: u32) -> u32 {
        self.byte(0xc0, 0, 1, choffs) | if self.opl3 { 8 | (self.byte(0xc3, 0, 1, choffs) << 1) } else { 0 }
    }
    fn ch_output_any(&self, choffs: u32) -> u32 {
        if self.newflag() != 0 { self.byte(0xc0 + choffs, 4, 4, 0) } else { 1 }
    }
    fn ch_output(&self, choffs: u32, which: u32) -> u32 {
        if self.newflag() != 0 {
            self.byte(0xc0 + choffs, 4 + which, 1, 0)
        } else {
            match which {
                0 => 1,
                1 => u32::from(self.opl3),
                _ => 0,
            }
        }
    }
    fn op_lfo_am_enable(&self, opoffs: u32) -> u32 {
        self.byte(0x20, 7, 1, opoffs)
    }
    fn op_lfo_pm_enable(&self, opoffs: u32) -> u32 {
        self.byte(0x20, 6, 1, opoffs)
    }
    fn op_eg_sustain(&self, opoffs: u32) -> u32 {
        self.byte(0x20, 5, 1, opoffs)
    }
    fn op_ksr(&self, opoffs: u32) -> u32 {
        self.byte(0x20, 4, 1, opoffs)
    }
    fn op_multiple(&self, opoffs: u32) -> u32 {
        self.byte(0x20, 0, 4, opoffs)
    }
    fn op_ksl(&self, opoffs: u32) -> u32 {
        let temp = self.byte(0x40, 6, 2, opoffs);
        bit(temp, 1) | (bit(temp, 0) << 1)
    }
    fn op_total_level(&self, opoffs: u32) -> u32 {
        self.byte(0x40, 0, 6, opoffs)
    }
    fn op_attack_rate(&self, opoffs: u32) -> u32 {
        self.byte(0x60, 4, 4, opoffs)
    }
    fn op_decay_rate(&self, opoffs: u32) -> u32 {
        self.byte(0x60, 0, 4, opoffs)
    }
    fn op_sustain_level(&self, opoffs: u32) -> u32 {
        self.byte(0x80, 4, 4, opoffs)
    }
    fn op_release_rate(&self, opoffs: u32) -> u32 {
        self.byte(0x80, 0, 4, opoffs)
    }
    fn op_waveform(&self, opoffs: u32) -> u32 {
        if self.waveform_enable() != 0 { self.byte(0xe0, 0, if self.newflag() != 0 { 3 } else { 2 }, opoffs) } else { 0 }
    }

    /// The operators of each channel, up to four, 0xff for none.
    fn operator_map(&self) -> Vec<[u8; 4]> {
        const N: u8 = 0xff;
        if !self.opl3 {
            return vec![[0, 3, N, N], [1, 4, N, N], [2, 5, N, N], [6, 9, N, N], [7, 10, N, N], [8, 11, N, N], [12, 15, N, N], [13, 16, N, N], [14, 17, N, N]];
        }
        let fourop = self.fourop_enable();
        let pick = |on: u32, four: [u8; 4], two: [u8; 4]| if on != 0 { four } else { two };
        vec![
            pick(bit(fourop, 0), [0, 3, 6, 9], [0, 3, N, N]),
            pick(bit(fourop, 1), [1, 4, 7, 10], [1, 4, N, N]),
            pick(bit(fourop, 2), [2, 5, 8, 11], [2, 5, N, N]),
            pick(bit(fourop, 0), [N; 4], [6, 9, N, N]),
            pick(bit(fourop, 1), [N; 4], [7, 10, N, N]),
            pick(bit(fourop, 2), [N; 4], [8, 11, N, N]),
            [12, 15, N, N],
            [13, 16, N, N],
            [14, 17, N, N],
            pick(bit(fourop, 3), [18, 21, 24, 27], [18, 21, N, N]),
            pick(bit(fourop, 4), [19, 22, 25, 28], [19, 22, N, N]),
            pick(bit(fourop, 5), [20, 23, 26, 29], [20, 23, N, N]),
            pick(bit(fourop, 3), [N; 4], [24, 27, N, N]),
            pick(bit(fourop, 4), [N; 4], [25, 28, N, N]),
            pick(bit(fourop, 5), [N; 4], [26, 29, N, N]),
            [30, 33, N, N],
            [31, 34, N, N],
            [32, 35, N, N],
        ]
    }

    /// A register write; says which channel (or the rhythm "channel") is keyed and with which operators.
    fn write(&mut self, index: u16, data: u8) -> Option<(u32, u32)> {
        let index = usize::from(index) % self.data.len();
        if index == usize::from(REG_MODE) && data & 0x80 != 0 {
            self.data[index] |= 0x80;
        } else {
            self.data[index] = data;
        }
        let data = u32::from(data);
        if index == 0xbd {
            return Some((RHYTHM_CHANNEL, if bit(data, 5) != 0 { bitfield(data, 0, 5) } else { 0 }));
        }
        if index & 0xf0 == 0xb0 {
            let mut channel = (index & 0x0f) as u32;
            if channel < 9 {
                if self.opl3 {
                    channel += 9 * bit(index as u32, 8);
                }
                return Some((channel, if bit(data, 5) != 0 { 15 } else { 0 }));
            }
        }
        None
    }

    fn clock_noise_and_lfo(&mut self) -> i32 {
        let am_depth = self.lfo_am_depth();
        let pm_depth = self.lfo_pm_depth();
        self.noise_lfsr <<= 1;
        self.noise_lfsr |= bit(self.noise_lfsr, 23) ^ bit(self.noise_lfsr, 9) ^ bit(self.noise_lfsr, 8) ^ bit(self.noise_lfsr, 1);
        let am_counter = u32::from(self.lfo_am_counter);
        self.lfo_am_counter = self.lfo_am_counter.wrapping_add(1);
        if am_counter >= 210 * 64 - 1 {
            self.lfo_am_counter = 0;
        }
        let shift = 9 - 2 * am_depth;
        self.lfo_am = ((if am_counter < 105 * 64 { am_counter } else { 210 * 64 + 63 - am_counter }) >> shift) as u8;
        let pm_counter = u32::from(self.lfo_pm_counter);
        self.lfo_pm_counter = self.lfo_pm_counter.wrapping_add(1);
        const PM_SCALE: [i32; 8] = [8, 4, 0, -4, -8, -4, 0, 4];
        PM_SCALE[bitfield(pm_counter, 10, 3) as usize] >> (pm_depth ^ 1)
    }

    fn noise_state(&self) -> u32 {
        self.noise_lfsr >> 23
    }

    fn cache_operator_data(&self, choffs: u32, opoffs: u32) -> Cache {
        let mut cache = Cache { waveform: (self.op_waveform(opoffs) % 8) as usize, ..Cache::default() };
        let block_freq = self.ch_block_freq(choffs);
        cache.block_freq = block_freq;
        let mut keycode = bitfield(block_freq, 10, 3) << 1;
        keycode |= bitfield(block_freq, 9 - self.note_select(), 1);
        let multiple = self.op_multiple(opoffs);
        cache.multiple = ((multiple & 0xe) | bit(0xc2aa, multiple)) * 2;
        if cache.multiple == 0 {
            cache.multiple = 1;
        }
        cache.phase_step = if self.op_lfo_pm_enable(opoffs) == 0 { opl_compute_phase_step(block_freq, cache.multiple, 0) } else { PHASE_STEP_DYNAMIC };
        cache.total_level = self.op_total_level(opoffs) << 3;
        let ksl = self.op_ksl(opoffs);
        if ksl != 0 {
            cache.total_level += opl_key_scale_atten(bitfield(block_freq, 10, 3), bitfield(block_freq, 6, 4)) << ksl;
        }
        cache.eg_sustain = self.op_sustain_level(opoffs);
        cache.eg_sustain |= (cache.eg_sustain + 1) & 0x10;
        cache.eg_sustain <<= 5;
        let ksrval = keycode >> (2 * (self.op_ksr(opoffs) ^ 1));
        cache.eg_rate[EG_ATTACK] = effective_rate(self.op_attack_rate(opoffs) * 4, ksrval) as u8;
        cache.eg_rate[EG_DECAY] = effective_rate(self.op_decay_rate(opoffs) * 4, ksrval) as u8;
        cache.eg_rate[EG_SUSTAIN] = if self.op_eg_sustain(opoffs) != 0 { 0 } else { effective_rate(self.op_release_rate(opoffs) * 4, ksrval) as u8 };
        cache.eg_rate[EG_RELEASE] = effective_rate(self.op_release_rate(opoffs) * 4, ksrval) as u8;
        cache.eg_rate[EG_DEPRESS] = 0x3f;
        cache
    }

    fn compute_phase_step(&self, opoffs: u32, cache: &Cache, lfo_raw_pm: i32) -> u32 {
        opl_compute_phase_step(cache.block_freq, cache.multiple, if self.op_lfo_pm_enable(opoffs) != 0 { lfo_raw_pm } else { 0 })
    }
}

/// One operator (ymfm's `fm_operator`).
#[derive(Clone, Debug)]
struct Operator {
    choffs: u32,
    opoffs: u32,
    phase: u32,
    env_attenuation: u16,
    env_state: usize,
    key_state: u8,
    keyon_live: u8,
    cache: Cache,
}

impl Operator {
    fn new(opoffs: u32) -> Operator {
        Operator { choffs: 0, opoffs, phase: 0, env_attenuation: EG_MAX as u16, env_state: EG_RELEASE, key_state: 0, keyon_live: 0, cache: Cache::default() }
    }

    fn reset(&mut self) {
        self.phase = 0;
        self.env_attenuation = EG_MAX as u16;
        self.env_state = EG_RELEASE;
        self.key_state = 0;
        self.keyon_live = 0;
    }

    fn phase(&self) -> u32 {
        self.phase >> 10
    }

    fn prepare(&mut self, regs: &Regs) -> bool {
        self.cache = regs.cache_operator_data(self.choffs, self.opoffs);
        self.clock_keystate(u8::from(self.keyon_live != 0));
        self.keyon_live &= !(1 << KEYON_CSM);
        self.env_state != EG_RELEASE || u32::from(self.env_attenuation) < EG_QUIET
    }

    fn clock(&mut self, regs: &Regs, env_counter: u32, lfo_raw_pm: i32) {
        if bitfield(env_counter, 0, 2) == 0 {
            self.clock_envelope(env_counter >> 2);
        }
        let mut phase_step = self.cache.phase_step;
        if phase_step == PHASE_STEP_DYNAMIC {
            phase_step = regs.compute_phase_step(self.opoffs, &self.cache, lfo_raw_pm);
        }
        self.phase = self.phase.wrapping_add(phase_step);
    }

    fn compute_volume(&self, regs: &Regs, phase: u32, am_offset: u32) -> i32 {
        if u32::from(self.env_attenuation) > EG_QUIET {
            return 0;
        }
        let sin_attenuation = u32::from(waveforms()[self.cache.waveform][(phase as usize) & (WAVEFORM_LENGTH - 1)]);
        let env_attenuation = self.envelope_attenuation(regs, am_offset) << 2;
        let result = attenuation_to_volume((sin_attenuation & 0x7fff) + env_attenuation) as i32;
        if bit(sin_attenuation, 15) != 0 { -result } else { result }
    }

    fn keyonoff(&mut self, on: u32, kind: u32) {
        self.keyon_live = (self.keyon_live & !(1 << kind)) | ((bit(on, 0) as u8) << kind);
    }

    fn start_attack(&mut self) {
        if self.env_state == EG_ATTACK {
            return;
        }
        self.env_state = EG_ATTACK;
        self.phase = 0;
        if u32::from(self.cache.eg_rate[EG_ATTACK]) >= EG_ATTACK_FULL {
            self.env_attenuation = 0;
        }
    }

    fn start_release(&mut self) {
        if self.env_state >= EG_RELEASE {
            return;
        }
        self.env_state = EG_RELEASE;
    }

    fn clock_keystate(&mut self, keystate: u8) {
        if keystate ^ self.key_state != 0 {
            self.key_state = keystate;
            if keystate != 0 {
                self.start_attack();
            } else {
                self.start_release();
            }
        }
    }

    fn clock_envelope(&mut self, env_counter: u32) {
        if self.env_state == EG_ATTACK && self.env_attenuation == 0 {
            self.env_state = EG_DECAY;
        }
        if self.env_state == EG_DECAY && u32::from(self.env_attenuation) >= self.cache.eg_sustain {
            self.env_state = EG_SUSTAIN;
        }
        let rate = u32::from(self.cache.eg_rate[self.env_state]);
        let rate_shift = rate >> 2;
        let env_counter = env_counter << rate_shift;
        if bitfield(env_counter, 0, 11) != 0 {
            return;
        }
        let relevant_bits = bitfield(env_counter, if rate_shift <= 11 { 11 } else { rate_shift }, 3);
        let increment = attenuation_increment(rate, relevant_bits);
        if self.env_state == EG_ATTACK {
            if rate < EG_ATTACK_FULL {
                // C++'s promotions: the complement is taken as an int and multiplied as unsigned.
                let delta = (!u32::from(self.env_attenuation)).wrapping_mul(increment) >> 4;
                self.env_attenuation = u32::from(self.env_attenuation).wrapping_add(delta) as u16;
            }
        } else {
            self.env_attenuation = self.env_attenuation.wrapping_add(increment as u16);
            if self.env_attenuation >= 0x400 {
                self.env_attenuation = 0x3ff;
            }
        }
    }

    fn envelope_attenuation(&self, regs: &Regs, am_offset: u32) -> u32 {
        let mut result = u32::from(self.env_attenuation);
        if regs.op_lfo_am_enable(self.opoffs) != 0 {
            result += am_offset;
        }
        result += self.cache.total_level;
        result.min(EG_MAX)
    }
}

/// One channel (ymfm's `fm_channel`): its operators, by number, and the feedback it keeps.
#[derive(Clone, Debug)]
struct Channel {
    choffs: u32,
    feedback: [i16; 2],
    feedback_in: i16,
    ops: [Option<usize>; 4],
}

/// The four outputs (the OPL2 uses the first).
type Output = [i32; 4];

fn clamp(value: i32, min: i32, max: i32) -> i32 {
    value.clamp(min, max)
}

/// The chip's engine (ymfm's `fm_engine_base`), with its timers counted here.
#[derive(Clone)]
pub struct Opl {
    revision: Revision,
    regs: Regs,
    channels: Vec<Channel>,
    operators: Vec<Operator>,
    env_counter: u32,
    status: u8,
    irq_mask: u8,
    irq_state: bool,
    timer_running: [bool; 2],
    total_clocks: u8,
    active_channels: u32,
    modified_channels: u32,
    prepare_count: u32,
    /// The address last written, nine bits on the OPL3.
    address: u16,
    /// Input clocks left until each timer runs out, when it's running.
    timers: [Option<i64>; 2],
    /// Crystal ticks into the sample being made.
    into_sample: u64,
    /// Crystal ticks into the input clock being counted (the OPL2's clock is a quarter of the crystal).
    into_clock: u64,
}

impl Opl {
    pub fn new(revision: Revision) -> Opl {
        let opl3 = revision == Revision::Opl3;
        let regs = Regs::new(opl3);
        let channels = (0..regs.channels()).map(|c| Channel { choffs: regs.channel_offset(c), feedback: [0; 2], feedback_in: 0, ops: [None; 4] }).collect();
        let operators = (0..regs.channels() * 2).map(|o| Operator::new(regs.operator_offset(o))).collect();
        let all = (1u32 << regs.channels()) - 1;
        let mut opl = Opl {
            revision,
            regs,
            channels,
            operators,
            env_counter: 0,
            status: 0,
            irq_mask: STATUS_TIMERA | STATUS_TIMERB,
            irq_state: false,
            timer_running: [false; 2],
            total_clocks: 0,
            active_channels: all,
            modified_channels: all,
            prepare_count: 0,
            address: 0,
            timers: [None; 2],
            into_sample: 0,
            into_clock: 0,
        };
        opl.assign_operators();
        opl.reset();
        opl
    }

    pub fn revision(&self) -> Revision {
        self.revision
    }

    fn opl3(&self) -> bool {
        self.revision == Revision::Opl3
    }

    fn all_channels(&self) -> u32 {
        (1u32 << self.channels.len()) - 1
    }

    /// The chip's input clock prescale: input clocks per operator slot.
    fn prescale(&self) -> u32 {
        if self.opl3() { 8 } else { 4 }
    }

    /// Crystal ticks per input clock.
    fn divider(&self) -> u64 {
        if self.opl3() { 1 } else { 4 }
    }

    /// As at power-on (the chip's reset pin).
    pub fn reset(&mut self) {
        self.set_reset_status(0, 0xff);
        self.regs.reset();
        self.engine_write(REG_MODE, 0);
        for c in &mut self.channels {
            c.feedback = [0; 2];
            c.feedback_in = 0;
        }
        for o in &mut self.operators {
            o.reset();
        }
    }

    fn assign_operators(&mut self) {
        let map = self.regs.operator_map();
        for (chnum, ops) in map.iter().enumerate() {
            for (index, &opnum) in ops.iter().enumerate() {
                let assigned = (opnum != 0xff).then_some(usize::from(opnum));
                self.channels[chnum].ops[index] = assigned;
                if let Some(op) = assigned {
                    self.operators[op].choffs = self.channels[chnum].choffs;
                }
            }
        }
    }

    fn set_reset_status(&mut self, set: u8, reset: u8) -> u8 {
        self.status = (self.status | set) & !reset;
        self.check_interrupts();
        self.status & !self.regs.status_mask()
    }

    fn check_interrupts(&mut self) {
        self.irq_state = self.status & self.irq_mask & !self.regs.status_mask() != 0;
        if self.irq_state {
            self.status |= STATUS_IRQ;
        } else {
            self.status &= !STATUS_IRQ;
        }
    }

    /// The chip's IRQ pin (the AdLib leaves it unconnected; some boards wire it).
    pub fn irq(&self) -> bool {
        self.irq_state
    }

    /// The status register as read from the chip's first port: the OPL2 always has bits 1 and 2 set, which the
    /// OPL3 doesn't, and that's how programs tell them apart.
    pub fn read_status(&self) -> u8 {
        let status = self.status & !self.regs.status_mask();
        if self.opl3() { status } else { status | 0x06 }
    }

    /// A read from one of the chip's ports (0 to 1 on the OPL2, 0 to 3 on the OPL3): only the status is there.
    pub fn read(&self, offset: u16) -> u8 {
        if offset & if self.opl3() { 3 } else { 1 } == 0 { self.read_status() } else { 0xff }
    }

    /// A write to one of the chip's ports: even ones take an address (the OPL3's port 2 the upper bank's), odd ones
    /// the data for it.
    pub fn write(&mut self, offset: u16, data: u8) {
        if self.opl3() {
            match offset & 3 {
                0 => self.address = u16::from(data),
                2 => {
                    self.address = u16::from(data) | 0x100;
                    if self.regs.newflag() == 0 && self.address != 0x105 {
                        self.address &= 0xff;
                    }
                }
                _ => self.engine_write(self.address, data),
            }
        } else if offset & 1 == 0 {
            self.address = u16::from(data);
        } else {
            self.engine_write(self.address, data);
        }
    }

    /// Writes a register straight, without the address port: for tests and players.
    pub fn write_register(&mut self, register: u16, data: u8) {
        self.engine_write(register, data);
    }

    /// The register's value as last written.
    pub fn register(&self, register: u16) -> u8 {
        self.regs.data[usize::from(register) % self.regs.data.len()]
    }

    fn engine_write(&mut self, regnum: u16, data: u8) {
        if regnum == REG_MODE {
            self.mode_write(data);
            return;
        }
        self.modified_channels = self.all_channels();
        if let Some((keyon_channel, keyon_opmask)) = self.regs.write(regnum, data) {
            if (keyon_channel as usize) < self.channels.len() {
                self.channel_keyonoff(keyon_channel as usize, keyon_opmask, KEYON_NORMAL);
            } else if keyon_channel == RHYTHM_CHANNEL {
                self.channel_keyonoff(6, if bit(keyon_opmask, 4) != 0 { 3 } else { 0 }, KEYON_RHYTHM);
                self.channel_keyonoff(7, bit(keyon_opmask, 0) | (bit(keyon_opmask, 3) << 1), KEYON_RHYTHM);
                self.channel_keyonoff(8, bit(keyon_opmask, 2) | (bit(keyon_opmask, 1) << 1), KEYON_RHYTHM);
            }
        }
    }

    fn channel_keyonoff(&mut self, chnum: usize, states: u32, kind: u32) {
        for (index, op) in self.channels[chnum].ops.into_iter().enumerate() {
            if let Some(op) = op {
                self.operators[op].keyonoff(bit(states, index as u32), kind);
            }
        }
    }

    fn mode_write(&mut self, data: u8) {
        self.modified_channels = self.all_channels();
        self.regs.write(REG_MODE, data);
        if self.regs.irq_reset() != 0 {
            self.set_reset_status(0, 0x78);
        } else {
            let mut reset_mask = 0;
            if self.regs.reset_timer_b() != 0 {
                reset_mask |= STATUS_TIMERB;
            }
            if self.regs.reset_timer_a() != 0 {
                reset_mask |= STATUS_TIMERA;
            }
            self.set_reset_status(0, reset_mask);
            let delta = -i32::from(self.total_clocks & 15);
            self.update_timer(1, self.regs.load_timer_b(), delta);
            self.update_timer(0, self.regs.load_timer_a(), 0);
        }
    }

    fn update_timer(&mut self, tnum: usize, enable: u32, delta_clocks: i32) {
        if enable != 0 && !self.timer_running[tnum] {
            let period = if tnum == 0 { 1024 - self.regs.timer_a_value() as i32 } else { 16 * (256 - self.regs.timer_b_value() as i32) };
            let period = period + delta_clocks;
            let operators = self.operators.len() as i64;
            self.timers[tnum] = Some(i64::from(period) * operators * i64::from(self.prescale()));
            self.timer_running[tnum] = true;
        } else if enable == 0 {
            self.timers[tnum] = None;
            self.timer_running[tnum] = false;
        }
    }

    fn timer_expired(&mut self, tnum: usize) {
        if tnum == 0 {
            self.set_reset_status(STATUS_TIMERA, 0);
        } else {
            self.set_reset_status(STATUS_TIMERB, 0);
        }
        if tnum == 0 && self.regs.csm() != 0 {
            for chnum in 0..self.channels.len() {
                self.channel_keyonoff(chnum, 0xf, KEYON_CSM);
                self.modified_channels |= 1 << chnum;
            }
        }
        self.timer_running[tnum] = false;
        self.update_timer(tnum, 1, 0);
    }

    /// Counts input clocks for the timers.
    fn clock_timers(&mut self, clocks: i64) {
        for tnum in 0..2 {
            let mut left = clocks;
            while let Some(remaining) = self.timers[tnum] {
                if remaining > left {
                    self.timers[tnum] = Some(remaining - left);
                    break;
                }
                left -= remaining;
                self.timers[tnum] = None;
                self.timer_expired(tnum);
            }
        }
    }

    /// One sample's clock of the whole chip (ymfm's `fm_engine_base::clock`).
    fn clock(&mut self) {
        self.total_clocks = self.total_clocks.wrapping_add(1);
        let prepare = if self.modified_channels != 0 {
            true
        } else {
            let was = self.prepare_count;
            self.prepare_count += 1;
            was >= 4096
        };
        if prepare {
            if self.opl3() {
                self.assign_operators();
            }
            self.active_channels = 0;
            for chnum in 0..self.channels.len() {
                let mut active = false;
                for op in self.channels[chnum].ops.into_iter().flatten() {
                    active |= self.operators[op].prepare(&self.regs);
                }
                if active {
                    self.active_channels |= 1 << chnum;
                }
            }
            self.modified_channels = 0;
            self.prepare_count = 0;
        }
        self.env_counter = self.env_counter.wrapping_add(4);
        let lfo_raw_pm = self.regs.clock_noise_and_lfo();
        for chnum in 0..self.channels.len() {
            let channel = &mut self.channels[chnum];
            channel.feedback[0] = channel.feedback[1];
            channel.feedback[1] = channel.feedback_in;
            for op in channel.ops.into_iter().flatten() {
                self.operators[op].clock(&self.regs, self.env_counter, lfo_raw_pm);
            }
        }
    }

    fn is4op(&self, chnum: usize) -> bool {
        self.opl3() && self.channels[chnum].ops[2].is_some()
    }

    fn add_to_output(&self, choffs: u32, output: &mut Output, value: i32) {
        if !self.opl3() {
            output[0] += value;
            return;
        }
        for (which, slot) in output.iter_mut().enumerate() {
            if self.regs.ch_output(choffs, which as u32) != 0 {
                *slot += value;
            }
        }
    }

    fn op(&self, chnum: usize, index: usize) -> &Operator {
        // A channel asked for an operator always has it (ymfm asserts it).
        &self.operators[self.channels[chnum].ops[index].unwrap_or(0)]
    }

    fn feedback_mod(&self, chnum: usize) -> i32 {
        let channel = &self.channels[chnum];
        let feedback = self.regs.ch_feedback(channel.choffs);
        if feedback != 0 { (i32::from(channel.feedback[0]) + i32::from(channel.feedback[1])) >> (10 - feedback) } else { 0 }
    }

    fn output_2op(&mut self, chnum: usize, output: &mut Output, rshift: u32, clipmax: i32) {
        let choffs = self.channels[chnum].choffs;
        let am_offset = u32::from(self.regs.lfo_am);
        let opmod = self.feedback_mod(chnum);
        let op0 = self.op(chnum, 0);
        let op1value = op0.compute_volume(&self.regs, op0.phase().wrapping_add(opmod as u32), am_offset);
        self.channels[chnum].feedback_in = op1value as i16;
        if self.regs.ch_output_any(choffs) == 0 {
            return;
        }
        // The OPL2 feeds the second operator from the first's output of the sample before.
        let modulator = if self.opl3() { op1value } else { i32::from(self.channels[chnum].feedback[1]) };
        let op1 = self.op(chnum, 1);
        let result = if bit(self.regs.ch_algorithm(choffs), 0) == 0 {
            let opmod = modulator >> 1;
            op1.compute_volume(&self.regs, op1.phase().wrapping_add(opmod as u32), am_offset) >> rshift
        } else {
            let mut result = modulator >> rshift;
            result += op1.compute_volume(&self.regs, op1.phase(), am_offset) >> rshift;
            clamp(result, -clipmax - 1, clipmax)
        };
        self.add_to_output(choffs, output, result);
    }

    fn output_4op(&mut self, chnum: usize, output: &mut Output, rshift: u32, clipmax: i32) {
        const fn algorithm(op2in: u16, op3in: u16, op4in: u16, op1out: u16, op2out: u16, op3out: u16) -> u16 {
            op2in | (op3in << 1) | (op4in << 4) | (op1out << 7) | (op2out << 8) | (op3out << 9)
        }
        const ALGORITHM_OPS: [u16; 12] = [
            algorithm(1, 2, 3, 0, 0, 0),
            algorithm(0, 5, 3, 0, 0, 0),
            algorithm(0, 2, 6, 0, 0, 0),
            algorithm(1, 0, 7, 0, 0, 0),
            algorithm(1, 0, 3, 0, 1, 0),
            algorithm(1, 1, 1, 0, 1, 1),
            algorithm(1, 0, 0, 0, 1, 1),
            algorithm(0, 0, 0, 1, 1, 1),
            algorithm(1, 2, 3, 0, 0, 0),
            algorithm(0, 2, 3, 1, 0, 0),
            algorithm(1, 0, 3, 0, 1, 0),
            algorithm(0, 2, 0, 1, 0, 1),
        ];
        let choffs = self.channels[chnum].choffs;
        let am_offset = u32::from(self.regs.lfo_am);
        let opmod = self.feedback_mod(chnum);
        let op0 = self.op(chnum, 0);
        let op1value = op0.compute_volume(&self.regs, op0.phase().wrapping_add(opmod as u32), am_offset);
        self.channels[chnum].feedback_in = op1value as i16;
        if self.regs.ch_output_any(choffs) == 0 {
            return;
        }
        let algorithm_ops = u32::from(ALGORITHM_OPS[self.regs.ch_algorithm(choffs) as usize]);
        let mut opout = [0i16; 8];
        opout[1] = op1value as i16;
        let opmod = i32::from(opout[bitfield(algorithm_ops, 0, 1) as usize]) >> 1;
        let op = self.op(chnum, 1);
        opout[2] = op.compute_volume(&self.regs, op.phase().wrapping_add(opmod as u32), am_offset) as i16;
        opout[5] = opout[1].wrapping_add(opout[2]);
        let opmod = i32::from(opout[bitfield(algorithm_ops, 1, 3) as usize]) >> 1;
        let op = self.op(chnum, 2);
        opout[3] = op.compute_volume(&self.regs, op.phase().wrapping_add(opmod as u32), am_offset) as i16;
        opout[6] = opout[1].wrapping_add(opout[3]);
        opout[7] = opout[2].wrapping_add(opout[3]);
        let opmod = i32::from(opout[bitfield(algorithm_ops, 4, 3) as usize]) >> 1;
        let op = self.op(chnum, 3);
        let mut result = op.compute_volume(&self.regs, op.phase().wrapping_add(opmod as u32), am_offset);
        result >>= rshift;
        let clipmin = -clipmax - 1;
        if bit(algorithm_ops, 7) != 0 {
            result = clamp(result + (i32::from(opout[1]) >> rshift), clipmin, clipmax);
        }
        if bit(algorithm_ops, 8) != 0 {
            result = clamp(result + (i32::from(opout[2]) >> rshift), clipmin, clipmax);
        }
        if bit(algorithm_ops, 9) != 0 {
            result = clamp(result + (i32::from(opout[3]) >> rshift), clipmin, clipmax);
        }
        self.add_to_output(choffs, output, result);
    }

    fn output_rhythm_ch6(&mut self, output: &mut Output, rshift: u32) {
        let chnum = 6;
        let choffs = self.channels[chnum].choffs;
        let am_offset = u32::from(self.regs.lfo_am);
        let opmod = self.feedback_mod(chnum);
        let op0 = self.op(chnum, 0);
        let opout1 = op0.compute_volume(&self.regs, op0.phase().wrapping_add(opmod as u32), am_offset);
        self.channels[chnum].feedback_in = opout1 as i16;
        let opmod = if bit(self.regs.ch_algorithm(choffs), 0) != 0 { 0 } else { opout1 >> 1 };
        let op1 = self.op(chnum, 1);
        let result = op1.compute_volume(&self.regs, op1.phase().wrapping_add(opmod as u32), am_offset) >> rshift;
        self.add_to_output(choffs, output, result * 2);
    }

    fn output_rhythm_ch7(&self, phase_select: u32, output: &mut Output, rshift: u32, clipmax: i32) {
        let chnum = 7;
        let choffs = self.channels[chnum].choffs;
        let am_offset = u32::from(self.regs.lfo_am);
        let noise_state = bit(self.regs.noise_state(), 0);
        let phase = (phase_select << 9) | (0xd0 >> (2 * (noise_state ^ phase_select)));
        let op0 = self.op(chnum, 0);
        let mut result = op0.compute_volume(&self.regs, phase, am_offset) >> rshift;
        let op13phase = op0.phase();
        let phase = (0x100 << bit(op13phase, 8)) ^ (noise_state << 8);
        result += self.op(chnum, 1).compute_volume(&self.regs, phase, am_offset) >> rshift;
        let result = clamp(result, -clipmax - 1, clipmax);
        self.add_to_output(choffs, output, result * 2);
    }

    fn output_rhythm_ch8(&self, phase_select: u32, output: &mut Output, rshift: u32, clipmax: i32) {
        let chnum = 8;
        let choffs = self.channels[chnum].choffs;
        let am_offset = u32::from(self.regs.lfo_am);
        let op0 = self.op(chnum, 0);
        let mut result = op0.compute_volume(&self.regs, op0.phase(), am_offset) >> rshift;
        let phase = 0x100 | (phase_select << 9);
        result += self.op(chnum, 1).compute_volume(&self.regs, phase, am_offset) >> rshift;
        let result = clamp(result, -clipmax - 1, clipmax);
        self.add_to_output(choffs, output, result * 2);
    }

    fn output(&mut self, output: &mut Output, rshift: u32, clipmax: i32) {
        let chanmask = self.all_channels() & self.active_channels;
        if self.regs.rhythm_enable() != 0 {
            let op13phase = self.operators[13].phase();
            let op17phase = self.operators[17].phase();
            let phase_select = (bit(op13phase, 2) ^ bit(op13phase, 7)) | bit(op13phase, 3) | (bit(op17phase, 5) ^ bit(op17phase, 3));
            for chnum in 0..self.channels.len() {
                if bit(chanmask, chnum as u32) == 0 {
                    continue;
                }
                match chnum {
                    6 => self.output_rhythm_ch6(output, rshift),
                    7 => self.output_rhythm_ch7(phase_select, output, rshift, clipmax),
                    8 => self.output_rhythm_ch8(phase_select, output, rshift, clipmax),
                    _ if self.is4op(chnum) => self.output_4op(chnum, output, rshift, clipmax),
                    _ => self.output_2op(chnum, output, rshift, clipmax),
                }
            }
        } else {
            for chnum in 0..self.channels.len() {
                if bit(chanmask, chnum as u32) == 0 {
                    continue;
                }
                if self.is4op(chnum) {
                    self.output_4op(chnum, output, rshift, clipmax);
                } else {
                    self.output_2op(chnum, output, rshift, clipmax);
                }
            }
        }
    }

    /// Makes the chip's next sample (ymfm's `generate` for one sample): the OPL2's one output, or the OPL3's four
    /// (A and C go to the left on PC cards, B and D to the right).
    pub fn generate(&mut self) -> [i32; 4] {
        self.clock();
        let mut output = [0; 4];
        if self.opl3() {
            self.output(&mut output, 0, 32767);
            for v in &mut output {
                *v = (*v).clamp(-32768, 32767);
            }
        } else {
            self.output(&mut output, 1, 32767);
            output[0] = roundtrip_fp(output[0]);
        }
        output
    }

    /// Runs the chip on by crystal ticks: its timers, and a sample made every 288 ticks, each given to `sample` as
    /// (left, right) in -1 to 1, with the ticks into the run it came at.
    pub fn run(&mut self, ticks: u64, mut sample: impl FnMut(u64, f32, f32)) {
        let mut done = 0;
        while done < ticks {
            let to_sample = TICKS_PER_SAMPLE - self.into_sample;
            let step = to_sample.min(ticks - done);
            // The timers count input clocks.
            let divider = self.divider();
            let clocks = (self.into_clock + step) / divider;
            self.into_clock = (self.into_clock + step) % divider;
            if clocks > 0 {
                self.clock_timers(clocks as i64);
            }
            done += step;
            self.into_sample += step;
            if self.into_sample == TICKS_PER_SAMPLE {
                self.into_sample = 0;
                let out = self.generate();
                let (left, right) = if self.opl3() { (out[0] + out[2], out[1] + out[3]) } else { (out[0], out[0]) };
                sample(done, left as f32 / 32768.0, right as f32 / 32768.0);
            }
        }
    }

    /// Whether any channel is making sound, so a quiet chip costs little to mix.
    pub fn sounding(&self) -> bool {
        self.active_channels != 0
    }
}

#[cfg(test)]
mod tests;
