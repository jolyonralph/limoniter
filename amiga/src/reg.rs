//! The custom registers, by their nine-bit addresses on the register address bus (RGA): the offset from $DFF000.

pub const DMACONR: u16 = 0x002;
pub const VPOSR: u16 = 0x004;
pub const VHPOSR: u16 = 0x006;
pub const DSKDATR: u16 = 0x008;
pub const CLXDAT: u16 = 0x00E;
pub const JOY0DAT: u16 = 0x00A;
pub const JOY1DAT: u16 = 0x00C;
pub const ADKCONR: u16 = 0x010;
pub const POTGOR: u16 = 0x016;
pub const SERDATR: u16 = 0x018;
pub const DSKBYTR: u16 = 0x01A;
pub const INTENAR: u16 = 0x01C;
pub const INTREQR: u16 = 0x01E;
pub const DSKPTH: u16 = 0x020;
pub const DSKPTL: u16 = 0x022;
pub const DSKLEN: u16 = 0x024;
pub const DSKDAT: u16 = 0x026;
pub const VPOSW: u16 = 0x02A;
pub const VHPOSW: u16 = 0x02C;
pub const COPCON: u16 = 0x02E;
pub const SERDAT: u16 = 0x030;
pub const SERPER: u16 = 0x032;
/// The strobes of a line's first refresh cycle, from which Denise and Paula know where the beam is.
pub const STREQU: u16 = 0x038;
pub const STRVBL: u16 = 0x03A;
pub const STRHOR: u16 = 0x03C;
pub const STRLONG: u16 = 0x03E;
pub const DENISEID: u16 = 0x07C;
pub const BLTCON0: u16 = 0x040;
pub const BLTCON1: u16 = 0x042;
pub const BLTAFWM: u16 = 0x044;
pub const BLTALWM: u16 = 0x046;
/// BLTCPTH, then its low half, then B's, A's and D's.
pub const BLTCPT: u16 = 0x048;
pub const BLTSIZE: u16 = 0x058;
pub const BLTCON0L: u16 = 0x05A;
pub const BLTSIZV: u16 = 0x05C;
pub const BLTSIZH: u16 = 0x05E;
/// C's, then B's, A's and D's.
pub const BLTCMOD: u16 = 0x060;
/// C's, then B's and A's.
pub const BLTCDAT: u16 = 0x070;
pub const DSKSYNC: u16 = 0x07E;
pub const COP1LCH: u16 = 0x080;
pub const COP1LCL: u16 = 0x082;
pub const COP2LCH: u16 = 0x084;
pub const COP2LCL: u16 = 0x086;
pub const COPJMP1: u16 = 0x088;
pub const COPJMP2: u16 = 0x08A;
/// Where the copper's first words go: nothing but the copper listens.
pub const COPINS: u16 = 0x08C;
pub const DIWSTRT: u16 = 0x08E;
pub const DIWSTOP: u16 = 0x090;
pub const DDFSTRT: u16 = 0x092;
pub const DDFSTOP: u16 = 0x094;
pub const DMACON: u16 = 0x096;
pub const CLXCON: u16 = 0x098;
pub const INTENA: u16 = 0x09A;
pub const INTREQ: u16 = 0x09C;
pub const ADKCON: u16 = 0x09E;
/// A channel's AUDxLCH, AUDxLCL, AUDxLEN, AUDxPER, AUDxVOL and AUDxDAT, then the next one's 16 bytes on.
pub const AUD: u16 = 0x0A0;
/// BPL1PTH, then its low half, then the next plane's.
pub const BPLPT: u16 = 0x0E0;
pub const BPLCON0: u16 = 0x100;
pub const BPLCON1: u16 = 0x102;
pub const BPLCON2: u16 = 0x104;
pub const BPLCON3: u16 = 0x106;
pub const BPL1MOD: u16 = 0x108;
pub const BPL2MOD: u16 = 0x10A;
pub const BPL1DAT: u16 = 0x110;
/// SPR0PTH, then its low half, then the next sprite's.
pub const SPRPT: u16 = 0x120;
/// SPR0POS, SPR0CTL, SPR0DATA, SPR0DATB, then the next sprite's.
pub const SPR: u16 = 0x140;
pub const COLOR00: u16 = 0x180;
pub const DIWHIGH: u16 = 0x1E4;
/// ECS's own beam, for monitors other than a television's.
pub const HTOTAL: u16 = 0x1C0;
pub const HBSTRT: u16 = 0x1C4;
pub const HBSTOP: u16 = 0x1C6;
pub const VTOTAL: u16 = 0x1C8;
pub const VBSTRT: u16 = 0x1CC;
pub const VBSTOP: u16 = 0x1CE;
pub const BEAMCON0: u16 = 0x1DC;
/// AA's: how the sprites' and bitplanes' colours are looked up, and how much is fetched at once.
pub const BPLCON4: u16 = 0x10C;
pub const CLXCON2: u16 = 0x10E;
pub const FMODE: u16 = 0x1FC;
/// No register: what the bus shows when nobody uses it.
pub const NONE: u16 = 0x1FE;

/// DMACON's bits.
pub const SETCLR: u16 = 1 << 15;
pub const DMAEN: u16 = 1 << 9;
pub const BPLEN: u16 = 1 << 8;
pub const COPEN: u16 = 1 << 7;
pub const BLTEN: u16 = 1 << 6;
pub const SPREN: u16 = 1 << 5;
pub const DSKEN: u16 = 1 << 4;
/// INTENA's bit that lets any interrupt through.
pub const INTEN: u16 = 1 << 14;
/// The blitter gives the processor no turns while it's at work ("blitter nasty").
pub const BLTPRI: u16 = 1 << 10;

/// BPLCON0's bits.
pub const HIRES: u16 = 1 << 15;
pub const HAM: u16 = 1 << 11;
pub const DUAL: u16 = 1 << 10;
pub const SHRES: u16 = 1 << 6;
/// External sync: the beam waits for a genlock.
pub const ERSY: u16 = 1 << 1;
pub const ECSENA: u16 = 1;

/// BEAMCON0's bits: the hard limits on fetching off, the vertical blank and the beam as programmed, and PAL's lines.
pub const HARDDIS: u16 = 1 << 14;
pub const VARVBEN: u16 = 1 << 12;
pub const VARBEAMEN: u16 = 1 << 7;
pub const PAL: u16 = 1 << 5;

/// FMODE's: every line of the bitplanes or the sprites twice.
pub const BSCAN2: u16 = 1 << 14;
pub const SSCAN2: u16 = 1 << 15;

/// The words AA fetches at once for bitplanes, by FMODE's lowest bits, or for sprites by the two above.
pub fn words(bits: u16) -> u32 {
    [1, 2, 2, 4][usize::from(bits & 3)]
}

/// How far the resolution BPLCON0 asks for is from the lowest, as a shift.
pub fn finer(bplcon0: u16) -> u32 {
    if bplcon0 & SHRES != 0 { 2 } else if bplcon0 & HIRES != 0 { 1 } else { 0 }
}

/// The same as `planes` on AA, which has eight, and fetches as many as there are clocks for.
pub fn planes_aa(bplcon0: u16, fmode: u16) -> u8 {
    let asked = (bplcon0 >> 12 & 7 | bplcon0 >> 1 & 8) as u8;
    let most = ((8 * words(fmode)) >> finer(bplcon0)).min(8) as u8;
    if asked > most { 0 } else { asked }
}

/// The bitplanes BPLCON0 asks for that the resolution can fetch: more than it can count as none.
pub fn planes(bplcon0: u16) -> u8 {
    let asked = (bplcon0 >> 12 & 7) as u8;
    let most = if bplcon0 & SHRES != 0 { 2 } else if bplcon0 & HIRES != 0 { 4 } else { 6 };
    if asked > most { 0 } else { asked }
}
