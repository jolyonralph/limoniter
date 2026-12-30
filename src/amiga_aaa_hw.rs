//! The custom registers AAA added, by name, for the debugger: what `amiga_hw` is to the older chips. They're longwords,
//! from $DFF200 on (`limoniter_amiga::aaa::reg`), and the names are the document's.

use std::sync::LazyLock;

/// A register's offset from $DFF000, its name, and what it's for.
pub struct Named {
    pub offset: u16,
    pub name: String,
    pub about: &'static str,
}

/// Which part of the machine: the title, and its registers. Only those that Limoniter has.
type Part = (&'static str, &'static [(u16, &'static str, &'static str)]);
const PARTS: [Part; 6] = [
    ("Control", &[
        (0x204, "VHPOSRX", "Where the beam is: the line, and the pixel along it"),
        (0x428, "VPPOSRN", "The monitor's line, and the pixel along it"),
        (0x290, "DMACONX", "Which DMA is on"),
        (0x294, "INTENAX", "Which interrupts are allowed"),
        (0x29C, "INTREQX", "Which interrupts have been asked for"),
        (0x28C, "ADKCONX", "Sound's and the disk's controls"),
        (0x408, "PRITEST", "Who comes first on the bus"),
        (0x424, "GENERALR", "32 bits of the program's own"),
        (0x400, "RAMATRN", "What RAM there is"),
    ]),
    ("Copper", &[
        (0x280, "COP1LCX", "Its first list"),
        (0x284, "COP2LCX", "Its second list"),
        (0x540, "COP3LC", "Its third list"),
        (0x544, "COP4LC", "Its fourth list"),
        (0x548, "COPBLITLC", "The list it does when the blitter's finished"),
        (0x404, "COINTRER", "Bit 0: the blitter's end starts it. Bit 16: that has been asked for"),
    ]),
    ("Blitter", &[
        (0x278, "BLTFUNCX", "What it's to do, which starts it"),
        (0x268, "BLTSIZEX", "The height, and the width in pixels"),
        (0x24C, "BLTASRCPTX", "A's address, in bits"),
        (0x25C, "BLTASRCWDX", "A's width"),
        (0x26C, "BLTAORGX", "Where in A: across, and down"),
        (0x250, "BLTBSRCPTX", "B's address, in bits"),
        (0x260, "BLTBSRCWDX", "B's width"),
        (0x270, "BLTBORGX", "Where in B: across, and down"),
        (0x258, "BLTDSRCPTX", "D's address, in bits"),
        (0x264, "BLTDSRCWDX", "D's width"),
        (0x274, "BLTDORGX", "Where in D: across, and down"),
        (0x244, "BLTPMSKX", "The bits that may change"),
        (0x468, "BLTADATX", "A's bits, when it isn't read"),
        (0x46C, "BLTBDATX", "B's bits, when it isn't read"),
        (0x470, "BLTCDATX", "C's bits, when it isn't read"),
        (0x464, "BLTLFUNCX", "What sort of line, which starts it"),
        (0x45C, "BLTLEND1X", "A line's first end: across, and down"),
        (0x460, "BLTLEND2X", "A line's other end: across, and down"),
        (0x43C, "BLTLCLPAX", "The clip's one corner: across, and down"),
        (0x440, "BLTLCLPBX", "The clip's other corner: across, and down"),
        (0x444, "BLTLCOLORX", "The line's colour"),
        (0x448, "BLTLPATRNX", "The line's pattern"),
        (0x450, "BLTLPMSKX", "The bits that a line may change"),
        (0x454, "BLTLMAPPTX", "The address a line's drawn at, in bits"),
        (0x458, "BLTLMAPWDX", "The width of what a line's drawn in"),
    ]),
    ("Display", &[
        (0x3C4, "DIWSTRTX", "The window's first line, and its first pixel"),
        (0x3C8, "DIWSTOPX", "The line after the window's last, and the pixel after"),
        (0x3C0, "HTOTALX", "Pixels in a line, less one"),
        (0x3D0, "HBSTRTX", "Where the blank at a line's end begins"),
        (0x3CC, "HBSTOPX", "Where it ends"),
        (0x3DC, "HSSTRTX", "Where the monitor's sync begins"),
        (0x3D8, "HSSTOPX", "Where that ends"),
        (0x490, "BPLOFFR", "What's added to the pens: even sprites, odd sprites, even planes, odd planes"),
    ]),
    ("Sprites", &[
        (0x298, "CLXCONX", "Planes that count in a collision, and what they must be"),
        (0x494, "CLXCONOEN", "The bits of a chunky pixel that count"),
        (0x498, "CLXCONODN", "What they must be"),
    ]),
    ("Disk and serial", &[
        (0x234, "DSKPTX", "The disk's address"),
        (0x27C, "DSKSYNCX", "The disk's sync word"),
        (0x598, "DSKLENN", "The disk's length, for a CD's sound"),
        (0x594, "DSKGAP", "The disk's gap, for a CD's sound"),
        (0x5A0, "DSKBKPT", "The disk's second address, for a CD's sound"),
        (0x41C, "SERDATR2N", "The second serial port"),
        (0x48C, "SERPERN", "The second serial port's speed"),
    ]),
];

/// All of them, with their parts' titles, those that come in numbers filled in.
pub fn parts() -> &'static [(&'static str, Vec<Named>)] {
    static ALL: LazyLock<Vec<(&'static str, Vec<Named>)>> = LazyLock::new(|| {
        let mut parts: Vec<(&'static str, Vec<Named>)> = PARTS.iter().map(|(title, registers)| (*title, registers.iter().map(|&(offset, name, about)| Named { offset, name: name.into(), about }).collect())).collect();
        let mut add = |title: &str, offset: u16, name: String, about| {
            if let Some((_, registers)) = parts.iter_mut().find(|(there, _)| *there == title) {
                registers.push(Named { offset, name, about });
            }
        };
        for n in 0..6u16 {
            add("Display", 0x3E0 + n * 4, format!("BPL{}PTX", n + 1), "A plane's address");
        }
        for n in 0..10u16 {
            add("Display", 0x5D8 + n * 4, format!("BPL{}PT", n + 7), "A plane's address");
        }
        for n in 0..8u16 {
            add("Sprites", 0x320 + n * 4, format!("SPR{n}PTX"), "A sprite's address");
            add("Sprites", 0x380 + n * 8, format!("SPR{n}POSX"), "A sprite's place");
            add("Sprites", 0x384 + n * 8, format!("SPR{n}CTLX"), "A sprite's controls");
        }
        let mut sounds = Vec::new();
        for n in 0..8u16 {
            let from = if n < 4 { 0x2A0 + n * 24 } else { 0x4A0 + (n - 4) * 24 };
            let each = [("LCX", "A sound's address"), ("LENX", "A sound's length"), ("PERX", "A sound's period"), ("VOLX", "A sound's volumes"), ("DATX", "A sound's samples"), ("CTL", "A sound's controls")];
            for (at, (name, about)) in (0..).zip(each) {
                sounds.push(Named { offset: from + at * 4, name: format!("AUD{n}{name}"), about });
            }
        }
        parts.push(("Sound", sounds));
        parts
    });
    &ALL
}

/// A register's name, whichever chipset it came with.
pub fn name(offset: u16) -> String {
    if offset >= 0xC00 {
        return format!("COLORNW+${:X}", offset - 0xC00);
    }
    let new = parts().iter().flat_map(|(_, registers)| registers).find(|register| register.offset == offset);
    let written = match offset {
        0x54C => Some("COPRET"),
        0x554 => Some("COPRETC"),
        0x550 => Some("COINTREW"),
        0x538 => Some("COPJMP3"),
        0x53C => Some("COPJMP4"),
        0x430 => Some("PRISET"),
        0x504 => Some("BPLOFFN"),
        0x560 => Some("GENERALW"),
        _ => None,
    };
    new.map(|register| register.name.clone())
        .or_else(|| written.map(str::to_string))
        .or_else(|| crate::amiga_hw::custom(offset.into()).map(|register| register.name.clone()))
        // The other half of a longword, as in BPL1PTL.
        .unwrap_or_else(|| format!("${offset:03X}"))
}

/// An instruction of a copper's of longwords, in words, and how many longwords it is: a MOVE can fill several
/// registers running.
fn long_copper(first: u32, data: &dyn Fn(u32) -> Option<u32>) -> Option<(String, u32)> {
    let register = (first & 0xFFE) as u16;
    if first & 1 == 0 {
        let count = (first >> 16 & 0xFF) + 1;
        let values: Vec<String> = (0..count.min(4)).map(|n| data(n).map(|value| format!("${value:08X}"))).collect::<Option<_>>()?;
        let more = if count > 4 { ",..." } else { "" };
        let named = if count > 1 { format!("{} x{count}", name(register)) } else { name(register) };
        return Some((format!("MOVE  {named},{}{more}", values.join(",")), count + 1));
    }
    let second = data(0)?;
    if first >> 16 & 0x7FF == 0x7FF && second & 0x07FF_0000 == 0x07FF_0000 {
        return Some(("END".into(), 2));
    }
    let what = if second & 1 != 0 { "SKIP" } else { "WAIT" };
    let (line, pixel) = (first >> 16 & 0x7FF, first & 0x7FC);
    let mask = second & 0x07FF_07FC;
    let mut text = format!("{what}  {line},{pixel}");
    if mask != 0x07FF_07FC {
        text += &format!("  mask ${mask:08X}");
    }
    if second >> 31 != 0 {
        text += "  exactly";
    }
    if second & 0x8000 == 0 {
        text += "  and the blitter";
    }
    Some((text, 2))
}

fn short_copper(first: u16, second: u16) -> String {
    use crate::amiga_hw::Copper;
    match Copper::decode(first, second) {
        Copper::Move { register, value } => format!("MOVE  {},${value:04X}", name(register)),
        Copper::End => "END".into(),
        Copper::Wait { line, x, line_mask, x_mask, blitter, skip } => {
            let mask = if (line_mask, x_mask) == (0xFF, 0xFE) { String::new() } else { format!("  mask ${line_mask:02X},${x_mask:02X}") };
            format!("{}  {line},${x:02X}{mask}{}", if skip { "SKIP" } else { "WAIT" }, if blitter { "  and the blitter" } else { "" })
        }
    }
}

/// A copper list around the instruction it's at: a few before, found by going through the list from its beginning, and
/// as many after as are asked for.
pub fn copper_list(read: &dyn Fn(u32) -> Option<u8>, now: &limoniter_amiga::debug::CopperNow, lists: &[u32], after: usize) -> Vec<(u32, String)> {
    let word = |at: u32| Some(u16::from_be_bytes([read(at)?, read(at + 1)?]));
    let long = |at: u32| Some(u32::from(word(at)?) << 16 | u32::from(word(at + 2)?));
    let one = |at: u32| -> Option<(String, u32)> {
        if now.long {
            long_copper(long(at)?, &|n| long(at + 4 + n * 4)).map(|(text, longs)| (text, longs * 4))
        } else {
            Some((short_copper(word(at)?, word(at + 2)?), 4))
        }
    };
    let mut before = std::collections::VecDeque::new();
    if let Some(start) = lists.iter().copied().filter(|list| *list <= now.at && now.at - list < 0x1_0000).max() {
        let mut at = start;
        while at < now.at {
            let Some((text, length)) = one(at) else { break };
            before.push_back((at, text));
            if before.len() > 4 {
                before.pop_front();
            }
            at += length;
        }
        if at != now.at {
            before.clear();
        }
    }
    let mut lines: Vec<(u32, String)> = before.into();
    let mut at = now.at;
    for _ in 0..after {
        let Some((text, length)) = one(at) else { break };
        let end = text == "END";
        lines.push((at, text));
        if end {
            break;
        }
        at += length;
    }
    lines
}

/// The kind of screen that's shown, in words.
pub fn screen(chips: &limoniter_amiga::debug::Chips) -> String {
    use crate::i18n::{tf, tr};
    use limoniter_amiga::aaa::reg::Mode;
    let shown = chips.shown;
    if shown == 0 {
        return tr("nothing").into();
    }
    match chips.mode {
        Mode::Planes => tf!("bitplanes: {shown}"),
        Mode::Hybrid => tr("24 bits a pixel, a byte plane each for red, green and blue").into(),
        Mode::Chunky => tr("chunky, 16 bits a pixel").into(),
        Mode::Half2 => tr("chunky, 2 bits a pixel").into(),
        Mode::Half4 => tr("chunky, 4 bits a pixel").into(),
        Mode::Half8 => tr("chunky, 8 bits a pixel").into(),
        Mode::PackLut => tr("PackLut, 256 colours packed").into(),
        Mode::PackHy => tr("PackHy, 24-bit colours packed").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use limoniter_amiga::debug::{CopperNow, Doing};

    #[test]
    fn each_register_has_one_name() {
        let mut offsets = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        for register in parts().iter().flat_map(|(_, registers)| registers) {
            assert!(offsets.insert(register.offset), "{} is somewhere twice", register.name);
            assert!(names.insert(register.name.clone()), "{} twice", register.name);
            assert!(register.offset >= 0x200 && register.offset % 4 == 0 && !register.about.is_empty(), "{}", register.name);
        }
        // Those the core numbers.
        use limoniter_amiga::aaa::reg::*;
        for (offset, wanted) in [(DMACONX, "DMACONX"), (COP3LC, "COP3LC"), (BLTFUNCX, "BLTFUNCX"), (BLTDSRCPTX, "BLTDSRCPTX"), (AUDX, "AUD0LCX"), (AUDN, "AUD4LCX"), (BPLOFFR, "BPLOFFR"), (0x180, "COLOR00")] {
            assert_eq!(name(offset), wanted);
        }
    }

    #[test]
    fn a_long_list_is_read_from_its_beginning() {
        // Two pointers at once, a wait for line 300 and pixel 64, a colour, the end.
        let list: [u32; 10] = [0x0001_03E0, 0x0010_0000, 0x0020_0000, 0x012C_0041, 0x87FF_87FC, 0xC00, 0x00FF_8000, 0x07FF_07FD, 0x07FF_87FC, 0];
        let bytes: Vec<u8> = list.iter().flat_map(|long| long.to_be_bytes()).collect();
        let read = |at: u32| bytes.get(at.checked_sub(0x1000)? as usize).copied();
        let now = CopperNow { doing: Doing::Waiting, at: 0x100C, long: true, level: 0 };
        let lines = copper_list(&read, &now, &[0x1000, 0x8000], 20);
        let texts: Vec<(u32, &str)> = lines.iter().map(|(at, text)| (*at, text.as_str())).collect();
        assert_eq!(texts, [(0x1000, "MOVE  BPL1PTX x2,$00100000,$00200000"), (0x100C, "WAIT  300,64  exactly"), (0x1014, "MOVE  COLORNW+$0,$00FF8000"), (0x101C, "END")]);
    }
}
