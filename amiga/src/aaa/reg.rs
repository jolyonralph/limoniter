//! The registers AAA added, by their offsets from $DFF000. Those below $200 are ECS's, a word each (`crate::reg`);
//! the others are longwords.

pub const HSSTOP: u16 = 0x1C2;
pub const VSSTOP: u16 = 0x1CA;
pub const HSSTRT: u16 = 0x1DE;
pub const VSSTRT: u16 = 0x1E0;
/// AUD4DAT to AUD7DAT, words.
pub const AUD4DAT: u16 = 0x1F0;

pub const VHPOSRX: u16 = 0x204;
pub const DMACONRX: u16 = 0x20C;
pub const ADKCONRX: u16 = 0x210;
pub const DSKDATRX: u16 = 0x208;
pub const DSKBYTRX: u16 = 0x214;
pub const INTREQRX: u16 = 0x218;
pub const INTENARX: u16 = 0x21C;
pub const DSKPLLP: u16 = 0x220;
pub const DSKPLLF: u16 = 0x224;
pub const VHPOSWX: u16 = 0x22C;
pub const DSKPTX: u16 = 0x234;
pub const BLTPATRNR: u16 = 0x238;
pub const BLTLLENX: u16 = 0x23C;
pub const BLTPMSKX: u16 = 0x244;
pub const BLTASRCPTX: u16 = 0x24C;
pub const BLTBSRCPTX: u16 = 0x250;
pub const BLTDSRCPTX: u16 = 0x258;
pub const BLTASRCWDX: u16 = 0x25C;
pub const BLTBSRCWDX: u16 = 0x260;
pub const BLTDSRCWDX: u16 = 0x264;
pub const BLTSIZEX: u16 = 0x268;
pub const BLTAORGX: u16 = 0x26C;
pub const BLTBORGX: u16 = 0x270;
pub const BLTDORGX: u16 = 0x274;
pub const BLTFUNCX: u16 = 0x278;
pub const DSKSYNCX: u16 = 0x27C;
pub const COP1LCX: u16 = 0x280;
pub const COP2LCX: u16 = 0x284;
pub const ADKCONX: u16 = 0x28C;
pub const DMACONX: u16 = 0x290;
pub const INTENAX: u16 = 0x294;
pub const CLXCONX: u16 = 0x298;
pub const INTREQX: u16 = 0x29C;
/// AUD0LCX, LENX, PERX, VOLX, DATX and CTL, then the next channel's 24 bytes on; and channels 4 to 7 the same.
pub const AUDX: u16 = 0x2A0;
pub const AUDN: u16 = 0x4A0;
pub const SPRPTX: u16 = 0x320;
/// SPR0DATAX and DATBX, then the next sprite's.
pub const SPRDATX: u16 = 0x340;
/// SPR0POSX and CTLX, then the next sprite's.
pub const SPRPOSX: u16 = 0x380;
pub const HTOTALX: u16 = 0x3C0;
pub const DIWSTRTX: u16 = 0x3C4;
pub const DIWSTOPX: u16 = 0x3C8;
pub const HBSTOPX: u16 = 0x3CC;
pub const HBSTRTX: u16 = 0x3D0;
pub const HSSTOPX: u16 = 0x3D8;
pub const HSSTRTX: u16 = 0x3DC;
/// BPL1PTX to BPL6PTX; the rest are at `BPL7PT`.
pub const BPLPTX: u16 = 0x3E0;
pub const RAMATRN: u16 = 0x400;
pub const COINTRER: u16 = 0x404;
pub const PRITEST: u16 = 0x408;
pub const SERDATR2N: u16 = 0x41C;
pub const GENERALR: u16 = 0x424;
pub const VPPOSRN: u16 = 0x428;
pub const PRISET: u16 = 0x430;
pub const BLTLCLPAX: u16 = 0x43C;
pub const BLTLCLPBX: u16 = 0x440;
pub const BLTLCOLORX: u16 = 0x444;
pub const BLTLPATRNX: u16 = 0x448;
pub const BLTLPMSKX: u16 = 0x450;
pub const BLTLMAPPTX: u16 = 0x454;
pub const BLTLMAPWDX: u16 = 0x458;
pub const BLTLEND1X: u16 = 0x45C;
pub const BLTLEND2X: u16 = 0x460;
pub const BLTLFUNCX: u16 = 0x464;
pub const BLTADATX: u16 = 0x468;
pub const BLTBDATX: u16 = 0x46C;
pub const BLTCDATX: u16 = 0x470;
pub const SERDAT2N: u16 = 0x484;
pub const MONITORID: u16 = 0x488;
pub const SERPERN: u16 = 0x48C;
pub const BPLOFFR: u16 = 0x490;
pub const CLXCONOEN: u16 = 0x494;
pub const CLXCONODN: u16 = 0x498;
pub const BPLOFFN: u16 = 0x504;
pub const BPLOVRDAT: u16 = 0x530;
pub const COPJMP3: u16 = 0x538;
pub const COPJMP4: u16 = 0x53C;
pub const COP3LC: u16 = 0x540;
pub const COP4LC: u16 = 0x544;
pub const COPBLITLC: u16 = 0x548;
pub const COPRET: u16 = 0x54C;
pub const COINTREW: u16 = 0x550;
pub const COPRETC: u16 = 0x554;
pub const GENERALW: u16 = 0x560;
pub const DSKGAP: u16 = 0x594;
pub const DSKLENN: u16 = 0x598;
pub const DSKBKPT: u16 = 0x5A0;
pub const BPL7PT: u16 = 0x5D8;
/// The 256 colours, 24 bits each: read here, and written `COLORNW`.
pub const COLORNR: u16 = 0x800;
pub const COLORNW: u16 = 0xC00;

/// DMACONX's bits, where they aren't DMACON's.
pub const SETCLRX: u32 = 1 << 31;
pub const COPPRI: u32 = 1 << 24;
/// 16-bit fetches for channel 4; 5 to 7 follow. 32-bit ones are four bits lower.
pub const AUD4EN: u32 = 1 << 20;
pub const AUD4ENX: u32 = 1 << 16;
pub const OVRLAYEN: u32 = 1 << 15;
pub const PROPRI: u32 = 1 << 12;
pub const BBRSTENX: u32 = 1 << 11;

/// INTREQX's bits above the old ones.
pub const TBE2: u32 = 1 << 30;
pub const VIDOVR: u32 = 1 << 21;
pub const INT_AUD4: u32 = 1 << 22;
pub const INT_AUD0OVR: u32 = 1 << 15;
pub const INT_AUD4OVR: u32 = 1 << 26;

/// BPLCON0's.
pub const HAM8: u16 = 1 << 7;
pub const ENBPLCN3: u16 = 1;
/// BPLCON2's.
pub const KILLEHB: u16 = 1 << 9;
/// BPLCON3's.
pub const LINERPTEN: u16 = 1 << 15;
pub const BASEN: u16 = 1 << 6;
pub const BRDBLNK: u16 = 1 << 5;

/// The kinds of pixel, as OBPLMODE numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
pub enum Mode {
    #[default]
    Planes,
    /// 24 bits, in a plane of bytes for each of red, green and blue.
    Hybrid,
    /// 16 bits: one for a genlock, five each of red, green and blue.
    Chunky,
    /// Two colours of the 256 and a bit for each pixel, for every four by four.
    PackLut,
    /// Four, eight and two bits, that go through the colour table.
    Half4,
    Half8,
    Half2,
    /// As PackLut, with 24-bit colours.
    PackHy,
}

impl Mode {
    /// BPLCON3 only has a say when BPLCON0 lets it.
    pub fn of(bplcon0: u16, bplcon3: u16) -> Mode {
        use Mode::*;
        if bplcon0 & ENBPLCN3 == 0 { Planes } else { [Planes, Hybrid, Chunky, PackLut, Half4, Half8, Half2, PackHy][usize::from(bplcon3 >> 12 & 7)] }
    }

    pub fn packed(self) -> bool {
        matches!(self, Mode::PackLut | Mode::PackHy)
    }

    /// Bits of memory to a pixel in one of its planes; four lines' worth for the packed ones.
    pub fn bits(self) -> u32 {
        match self {
            Mode::Planes => 1,
            Mode::Half2 => 2,
            Mode::Half4 => 4,
            Mode::Half8 | Mode::Hybrid | Mode::PackLut => 8,
            Mode::Chunky | Mode::PackHy => 16,
        }
    }
}

/// BPLCON0's count of planes, now of five bits.
pub fn plane_count(bplcon0: u16) -> u8 {
    ((bplcon0 >> 12 & 7 | (bplcon0 >> 4 & 3) << 3) as u8).min(16)
}
