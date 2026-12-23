//! Limoniter's own option ROM for its EGA and VGA: the x86 source in `video_bios.asm`, assembled by Limoniter's
//! own assembler when a card wants it, with the mode tables (`video_modes`), the DAC's colours and the fonts
//! (Limoniter's own, from `font`) put in at the labels the source leaves for them, the size byte set and the
//! checksum made good, so the board's BIOS finds it at C0000h and calls it as it would IBM's.

use super::ega::{Model, Monitor};
use super::video_modes::{self, ModeSet};
use std::path::Path;

pub const SOURCE: &str = include_str!("video_bios.asm");

/// Where the ROM goes.
pub const ADDRESS: u32 = 0xC0000;

/// Which modes a card and monitor give.
pub fn mode_set(model: Model, monitor: Monitor) -> ModeSet {
    match (model, monitor) {
        (Model::Vga, _) => ModeSet::Vga,
        (_, Monitor::Enhanced) => ModeSet::Ega350,
        (_, Monitor::Colour) => ModeSet::Ega200,
        (_, Monitor::Mono) => ModeSet::EgaMono,
    }
}

/// The assembled source, or what the assembler said was wrong.
pub fn assemble() -> Result<crate::asm::Assembly, String> {
    let assembly = crate::asm::assemble(&crate::asm::x86::X86, Path::new("video_bios.asm"), SOURCE, &|p| Err(format!("no {}", p.display())));
    if !assembly.ok() {
        let problems: Vec<String> = assembly.problems.iter().map(|p| format!("{p:?}")).collect();
        return Err(problems.join("\n"));
    }
    Ok(assembly)
}

fn symbol(assembly: &crate::asm::Assembly, name: &str) -> usize {
    assembly
        .symbols
        .get(name)
        .or_else(|| assembly.symbols.get(&name.to_ascii_uppercase()))
        .or_else(|| assembly.symbols.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v))
        .copied()
        .unwrap_or_else(|| panic!("the video BIOS has no {name}")) as usize
}

/// The ROM for a card and monitor.
pub fn build(model: Model, monitor: Monitor) -> Vec<u8> {
    let assembly = assemble().expect("Limoniter's video BIOS assembles");
    let end = symbol(&assembly, "rom_end");
    // Whole 2K blocks, as the BIOS's scan steps.
    let size = end.div_ceil(2048) * 2048;
    let mut rom = assembly.image(0, size as i64);
    let put = |rom: &mut Vec<u8>, name: &str, bytes: &[u8]| {
        let at = symbol(&assembly, name);
        rom[at..at + bytes.len()].copy_from_slice(bytes);
    };
    rom[2] = (size / 512) as u8;
    let vga = model == Model::Vga;
    put(&mut rom, "card_vga", &[u8::from(vga)]);
    put(&mut rom, "monitor", &[match monitor {
        Monitor::Enhanced => 0,
        Monitor::Colour => 1,
        Monitor::Mono => 2,
    }]);
    let kilobytes = match model {
        Model::Ega { kilobytes } => kilobytes,
        Model::Vga => 256,
    };
    put(&mut rom, "memory_code", &[(kilobytes.clamp(64, 256) / 64 - 1) as u8]);
    // The EGA's switches: an Enhanced Colour Display in its 350-line mode (1001), a 200-line colour monitor (1000),
    // or a monochrome one (1011).
    put(&mut rom, "switches", &[match monitor {
        Monitor::Enhanced => 0x09,
        Monitor::Colour => 0x08,
        Monitor::Mono => 0x0B,
    }]);
    put(&mut rom, "mode_table", &video_modes::table(mode_set(model, monitor)));
    put(&mut rom, "dac_ega", &video_modes::dac_ega());
    put(&mut rom, "dac_cga", &video_modes::dac_cga());
    put(&mut rom, "dac_mono", &video_modes::dac_mono());
    put(&mut rom, "dac_256", &video_modes::dac_256());
    put(&mut rom, "font8", &super::font::own_cga(false).rows);
    put(&mut rom, "font14", &super::font::own_mda().rows);
    put(&mut rom, "font16", &super::font::own_vga().rows);
    let sum = rom.iter().fold(0u8, |a, b| a.wrapping_add(*b));
    let at = symbol(&assembly, "rom_checksum");
    rom[at] = rom[at].wrapping_sub(sum);
    rom
}
