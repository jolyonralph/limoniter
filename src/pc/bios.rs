//! Limoniter's own PC BIOS and hard disk ROM: x86 assembly in `bios/bios.asm` and `bios/disk.asm`, assembled by
//! Limoniter's own assembler the first time a PC is switched on, then finished here: the 8x8 font put in where
//! INT 10h and INT 1Fh look for it, the model byte, the features byte and the checksums. No IBM code: see the
//! sources' own notes.

use super::hdc::HdGeometry;
use super::machine::Model;
use std::path::Path;
use std::sync::OnceLock;

pub const BIOS_SOURCE: &str = include_str!("bios/bios.asm");
pub const DISK_SOURCE: &str = include_str!("bios/disk.asm");

/// Where the fixed parts are, in the F000 segment and in the disk ROM.
const FONT_LO: usize = 0xFA6E;
const FONT_HI: usize = 0xD800;
const FEATURES: usize = 0xFFE0;
const MODEL: usize = 0xFFFE;
/// Where programs look for a Tandy 1000's 21h.
const TANDY: usize = 0xC000;
const DISK_TABLES: usize = 0x20;

/// Assembles a source at `org 0` into `size` bytes.
pub fn assemble(source: &str, name: &str, size: usize) -> Result<Vec<u8>, String> {
    let isa = crate::asm::x86::X86;
    let made = crate::asm::assemble(&isa, Path::new(name), source, &|_| Err(String::new()));
    if !made.ok() {
        let problems: Vec<String> = made.problems.iter().take(8).map(|p| format!("{p:?}")).collect();
        return Err(format!("{name}: {}", problems.join("; ")));
    }
    let image = made.image(0, size as i64);
    if made.highest().unwrap_or(0) as usize > size {
        return Err(format!("{name} is longer than {size} bytes"));
    }
    Ok(image)
}

fn assembled() -> &'static (Vec<u8>, Vec<u8>) {
    static ROMS: OnceLock<(Vec<u8>, Vec<u8>)> = OnceLock::new();
    ROMS.get_or_init(|| {
        let bios = assemble(BIOS_SOURCE, "bios.asm", 0x10000).unwrap_or_else(|e| panic!("Limoniter's PC BIOS: {e}"));
        let disk = assemble(DISK_SOURCE, "disk.asm", 0x2000).unwrap_or_else(|e| panic!("Limoniter's disk ROM: {e}"));
        (bios, disk)
    })
}

/// The 64K BIOS image for F0000h, for a model.
pub fn image(model: Model) -> Vec<u8> {
    let mut rom = assembled().0.clone();
    let font = super::font::own_cga(false);
    rom[FONT_LO..FONT_LO + 1024].copy_from_slice(&font.rows[..1024]);
    rom[FONT_HI..FONT_HI + 1024].copy_from_slice(&font.rows[1024..2048]);
    rom[MODEL] = model.model_byte();
    rom[FEATURES] = u8::from(model.is_amstrad()) | u8::from(model == Model::Pcjr) << 1 | u8::from(model == Model::Tandy1000) << 2;
    if model == Model::Tandy1000 {
        rom[TANDY] = 0x21;
    }
    // The last byte makes the whole sum to zero, as IBM's ROM test expects.
    let sum = rom[..0xFFFF].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    rom[0xFFFF] = 0u8.wrapping_sub(sum);
    rom
}

/// The hard disk ROM for C8000h, with no drives in its tables.
pub fn disk_rom() -> Vec<u8> {
    disk_rom_for(&[None, None])
}

/// The hard disk ROM with the drives' shapes in its tables.
pub fn disk_rom_for(drives: &[Option<HdGeometry>; 2]) -> Vec<u8> {
    let mut rom = assembled().1.clone();
    for (i, g) in drives.iter().enumerate() {
        let at = DISK_TABLES + i * 16;
        let t = &mut rom[at..at + 16];
        t.fill(0);
        if let Some(g) = g {
            t[0..2].copy_from_slice(&g.cylinders.to_le_bytes());
            t[2] = g.heads;
            t[5..7].copy_from_slice(&0xFFFFu16.to_le_bytes());
            t[8] = if g.heads > 8 { 0x08 } else { 0 };
            t[12..14].copy_from_slice(&g.cylinders.to_le_bytes());
            t[14] = g.sectors;
        }
    }
    let sum = rom[..0x1FFF].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    rom[0x1FFF] = 0u8.wrapping_sub(sum);
    rom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bios_and_disk_rom_assemble() {
        let bios = assemble(BIOS_SOURCE, "bios.asm", 0x10000).unwrap();
        assert_eq!(bios.len(), 0x10000);
        // The reset vector: a far jump to F000:E05B.
        assert_eq!(&bios[0xFFF0..0xFFF5], &[0xEA, 0x5B, 0xE0, 0x00, 0xF0]);
        let disk = assemble(DISK_SOURCE, "disk.asm", 0x2000).unwrap();
        assert_eq!(&disk[..3], &[0x55, 0xAA, 16]);
        let rom = image(Model::Ibm5160);
        assert_eq!(rom.iter().fold(0u8, |a, b| a.wrapping_add(*b)), 0);
        assert_eq!(rom[0xFFFE], 0xFE);
        let d = disk_rom_for(&[Some(HdGeometry { cylinders: 615, heads: 4, sectors: 17 }), None]);
        assert_eq!(d.iter().fold(0u8, |a, b| a.wrapping_add(*b)), 0);
    }
}
