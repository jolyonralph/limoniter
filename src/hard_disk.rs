//! Hard disk images for saved machines.
//!
//! - **PC**: a raw image, either blank (as from the factory, for FDISK and FORMAT) or ready formatted, with a master
//!   boot record and one FAT12 or FAT16 partition as the DOS version it's for could use. Every image has 16 heads and
//!   63 sectors a track (what DOSBox and later BIOSes assume), and a whole number of cylinders. The image is made as
//!   a sparse file where the system allows, so a 504 MB disk takes only the room of what's on it.
//! - **Amiga**: an `.hdf`, plain (empty, for the Amiga to partition and format) or with a rigid disk block (RDB), which
//!   has the geometry and one partition for the Amiga to format.
//!
//! [`BlockDisk`] and [`FileDisk`] are what the PC of Limoniter's own opens a disk through.

#![allow(dead_code, reason = "the PC of Limoniter's own will use these disks, settings and locks")]

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Heads and sectors a track of every PC image.
pub const HEADS: u64 = 16;
pub const SECTORS: u64 = 63;
const SECTOR: u64 = 512;
/// A cylinder's bytes.
const CYLINDER: u64 = HEADS * SECTORS * SECTOR;
/// The most cylinders a BIOS without extensions (and DOS before 7) can reach.
pub const MOST_CYLINDERS: u64 = 1024;

/// The sizes offered for a PC disk, in megabytes. The last two are blank only: DOS 7 and Windows 95 can use them.
pub const PC_SIZES: [u32; 12] = [5, 10, 16, 20, 32, 40, 64, 128, 252, 504, 1024, 2048];
/// The sizes for an Amiga disk, in megabytes.
pub const AMIGA_SIZES: [u32; 8] = [16, 32, 64, 128, 256, 512, 1024, 2048];

/// What a PC disk comes with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PcDisk {
    /// Nothing written: FDISK makes the partition and FORMAT the file system.
    Blank,
    /// One partition of FAT12, for DOS 2.0 and later, up to 16 MB.
    Dos2,
    /// One partition of FAT16, for DOS 3.0 and later, up to 32 MB.
    Dos3,
    /// One partition of FAT16, for DOS 3.31 and later, up to 504 MB.
    Dos331,
}

impl PcDisk {
    pub const ALL: [PcDisk; 4] = [PcDisk::Blank, PcDisk::Dos2, PcDisk::Dos3, PcDisk::Dos331];

    pub fn name(self) -> String {
        match self {
            PcDisk::Blank => crate::i18n::tr("Blank, for FDISK and FORMAT").into(),
            PcDisk::Dos2 => crate::i18n::tr("Formatted for DOS 2.0 and later (FAT12, up to 16 MB)").into(),
            PcDisk::Dos3 => crate::i18n::tr("Formatted for DOS 3.0 and later (FAT16, up to 32 MB)").into(),
            PcDisk::Dos331 => crate::i18n::tr("Formatted for DOS 3.31 and later (FAT16, up to 504 MB)").into(),
        }
    }

    /// The most megabytes a disk of this kind can be.
    pub fn most_megabytes(self) -> u32 {
        match self {
            PcDisk::Blank => 2048,
            PcDisk::Dos2 => 16,
            PcDisk::Dos3 => 32,
            PcDisk::Dos331 => 504,
        }
    }

    /// Whether this kind comes in that size.
    pub fn takes(self, megabytes: u32) -> bool {
        megabytes <= self.most_megabytes()
    }
}

/// The cylinders of a disk of about this many megabytes.
pub fn cylinders(megabytes: u32) -> u64 {
    (u64::from(megabytes) * 1024 * 1024 / CYLINDER).clamp(1, 8192)
}

/// A disk's real size in bytes, which is a little under its name's, as it's a whole number of cylinders.
pub fn pc_bytes(megabytes: u32) -> u64 {
    cylinders(megabytes) * CYLINDER
}

/// Which DOS versions can use a PC disk of this size, in words: for the box that makes one.
pub fn dos_words(megabytes: u32) -> String {
    let cylinders = cylinders(megabytes);
    let bytes = cylinders * CYLINDER;
    if bytes <= 16 * 1024 * 1024 {
        crate::i18n::tr("Any DOS from 2.0 on can use all of it.").into()
    } else if bytes <= 32 * 1024 * 1024 {
        crate::i18n::tr("DOS 3.0 and later can use all of it; DOS 2.x can only use the first 16 MB.").into()
    } else if cylinders <= MOST_CYLINDERS {
        crate::i18n::tr("DOS 3.31 and later can use all of it; DOS 3.0 to 3.3 only the first 32 MB, and DOS 2.x only the first 16 MB.").into()
    } else {
        crate::i18n::tr("Only DOS 7 (Windows 95) and later can reach all of it: older ones only see the first 504 MB, and need a BIOS that reaches past it.").into()
    }
}

// The boot code, in NASM's syntax, assembled by Limoniter's own assembler when an image is made.

/// The master boot record's code: it moves itself out of the way, finds the active partition, reads that partition's
/// boot sector to 7C00h and runs it.
const MBR_CODE: &str = "
        bits 16
        cpu 8086
        org 0600h
start:  cli
        xor ax,ax
        mov ss,ax
        mov sp,7c00h
        mov es,ax
        mov ds,ax
        sti
        mov si,7c00h
        mov di,0600h
        mov cx,256
        cld
        rep movsw
        jmp 0:go
go:     mov si,07beh
        mov cx,4
.find:  cmp byte [si],80h
        je .found
        add si,16
        loop .find
        mov si,nopart
        jmp fail
.found: mov dh,[si+1]
        mov cx,[si+2]
        mov bx,7c00h
        mov ax,0201h
        int 13h
        jc .diskerr
        cmp word [7dfeh],0aa55h
        jne .noos
        jmp 0:7c00h
.diskerr:
        mov si,loaderr
        jmp fail
.noos:  mov si,noos
fail:   lodsb
        or al,al
        jz .stop
        mov ah,0eh
        mov bx,7
        int 10h
        jmp fail
.stop:  hlt
        jmp .stop
nopart: db 'Invalid partition table',0
loaderr: db 'Error loading operating system',0
noos:   db 'Missing operating system',0
";

/// A partition's boot sector's code, which the BPB comes before: with no DOS on the disk it says so and asks for
/// another, as DOS's own does. SYS and FORMAT /S put DOS's in its place.
const BOOT_CODE: &str = "
        bits 16
        cpu 8086
        org 7c3eh
start:  cli
        xor ax,ax
        mov ss,ax
        mov sp,7c00h
        mov ds,ax
        sti
        mov si,message
.next:  lodsb
        or al,al
        jz .key
        mov ah,0eh
        mov bx,7
        int 10h
        jmp .next
.key:   xor ax,ax
        int 16h
        int 19h
message: db 13,10,'Non-system disk or disk error',13,10,'Replace and press any key when ready',13,10,0
";

pub(crate) fn assemble(text: &str, base: i64, length: usize) -> Result<Vec<u8>, String> {
    let isa = crate::asm::x86::X86;
    let made = crate::asm::assemble(&isa, Path::new("boot.asm"), text, &|_| Err(String::new()));
    if !made.ok() {
        return Err(crate::i18n::tf!("The boot code didn't assemble: {:?}", made.problems));
    }
    let code = made.image(base, made.highest().unwrap_or(base));
    if code.len() > length {
        return Err(crate::i18n::tr("The boot code is too long for its place.").into());
    }
    Ok(code)
}

/// The 446 bytes of boot code in a master boot record.
pub fn mbr_code() -> Result<Vec<u8>, String> {
    assemble(MBR_CODE, 0x600, 446)
}

/// The boot sector's code, which starts at byte 62 (3Eh).
pub fn boot_code() -> Result<Vec<u8>, String> {
    assemble(BOOT_CODE, 0x7C3E, 448)
}

/// A partition table's CHS bytes for an LBA, as the BIOS reads them (the maximum where the cylinder is past 1023).
fn chs(lba: u64) -> [u8; 3] {
    let cylinder = lba / (HEADS * SECTORS);
    if cylinder > 1023 {
        return [0xFE, 0xFF, 0xFF];
    }
    let head = (lba / SECTORS) % HEADS;
    let sector = lba % SECTORS + 1;
    [head as u8, (sector | ((cylinder >> 8) << 6)) as u8, (cylinder & 0xFF) as u8]
}

/// How a FAT partition is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub fat16: bool,
    pub per_cluster: u64,
    pub fat_sectors: u64,
    pub root_entries: u64,
    pub total: u64,
}

/// Works out a partition's file system: FAT12 where `fat12`, else FAT16, with the fewest sectors a cluster that fit
/// (DOS 2's hard disks always had 4K clusters, so FAT12 starts at 8).
pub fn layout(total: u64, fat12: bool) -> Result<Layout, String> {
    let root_entries = 512u64;
    let root_sectors = root_entries * 32 / SECTOR;
    let mut per_cluster = if fat12 { 8 } else { 4 };
    loop {
        // The FAT's size depends on the clusters, which depend on its size: settled by going round until it stops.
        let mut fat = 1u64;
        let mut clusters;
        loop {
            clusters = total.saturating_sub(1 + 2 * fat + root_sectors) / per_cluster;
            let bytes = if fat12 { (clusters + 2) * 3 / 2 + 1 } else { (clusters + 2) * 2 };
            let needed = bytes.div_ceil(SECTOR);
            if needed <= fat {
                break;
            }
            fat = needed;
        }
        let fits = if fat12 { clusters <= 4084 } else { (4085..=65524).contains(&clusters) };
        if fits {
            return Ok(Layout { fat16: !fat12, per_cluster, fat_sectors: fat, root_entries, total });
        }
        if fat12 && clusters < 1 || !fat12 && clusters < 4085 || per_cluster >= 64 {
            return Err(crate::i18n::tr("That size doesn't fit the file system.").into());
        }
        per_cluster *= 2;
    }
}

/// A partition's boot sector, with its code and BPB.
fn boot_sector(layout: &Layout, hidden: u64, label: &str) -> Result<[u8; 512], String> {
    let mut b = [0u8; 512];
    b[..3].copy_from_slice(&[0xEB, 0x3C, 0x90]);
    b[3..11].copy_from_slice(b"MSDOS3.3");
    b[11..13].copy_from_slice(&512u16.to_le_bytes());
    b[13] = layout.per_cluster as u8;
    b[14..16].copy_from_slice(&1u16.to_le_bytes());
    b[16] = 2;
    b[17..19].copy_from_slice(&(layout.root_entries as u16).to_le_bytes());
    if layout.total < 65536 {
        b[19..21].copy_from_slice(&(layout.total as u16).to_le_bytes());
    } else {
        b[32..36].copy_from_slice(&(layout.total as u32).to_le_bytes());
    }
    b[21] = 0xF8;
    b[22..24].copy_from_slice(&(layout.fat_sectors as u16).to_le_bytes());
    b[24..26].copy_from_slice(&(SECTORS as u16).to_le_bytes());
    b[26..28].copy_from_slice(&(HEADS as u16).to_le_bytes());
    b[28..32].copy_from_slice(&(hidden as u32).to_le_bytes());
    b[36] = 0x80;
    b[38] = 0x29;
    b[39..43].copy_from_slice(&0x4C49_4D00u32.to_le_bytes());
    let name = label.to_ascii_uppercase();
    let mut shown = [b' '; 11];
    for (slot, c) in shown.iter_mut().zip(name.bytes().filter(|c| c.is_ascii_alphanumeric() || *c == b' ' || *c == b'_')) {
        *slot = c;
    }
    b[43..54].copy_from_slice(if label.trim().is_empty() { b"NO NAME    " } else { &shown });
    b[54..62].copy_from_slice(if layout.fat16 { b"FAT16   " } else { b"FAT12   " });
    let code = boot_code()?;
    b[62..62 + code.len()].copy_from_slice(&code);
    b[510] = 0x55;
    b[511] = 0xAA;
    Ok(b)
}

/// Makes a PC disk image at `path`. A formatted one has its volume label (which may be empty) too.
pub fn make_pc(path: &Path, megabytes: u32, kind: PcDisk, label: &str) -> Result<(), String> {
    if !kind.takes(megabytes) {
        return Err(crate::i18n::tf!("{} can't be as big as {megabytes} MB.", kind.name()));
    }
    let cylinders = cylinders(megabytes);
    let total_sectors = cylinders * HEADS * SECTORS;
    let write_error = |e: std::io::Error| crate::i18n::tf!("{} couldn't be written: {e}", path.display());
    let mut file = std::fs::File::create(path).map_err(write_error)?;
    // Sparse where the file system allows: only the sectors written take room.
    file.set_len(total_sectors * SECTOR).map_err(write_error)?;
    if kind == PcDisk::Blank {
        return Ok(());
    }
    // The partition starts at the second head of the first cylinder, as FDISK puts it, and goes to the disk's end.
    let start = SECTORS;
    let partition = total_sectors - start;
    let layout = layout(partition, kind == PcDisk::Dos2)?;
    let mut mbr = [0u8; 512];
    let code = mbr_code()?;
    mbr[..code.len()].copy_from_slice(&code);
    let entry = &mut mbr[446..462];
    entry[0] = 0x80;
    entry[1..4].copy_from_slice(&chs(start));
    entry[4] = if !layout.fat16 {
        0x01
    } else if partition < 65536 {
        0x04
    } else {
        0x06
    };
    entry[5..8].copy_from_slice(&chs(total_sectors - 1));
    entry[8..12].copy_from_slice(&(start as u32).to_le_bytes());
    entry[12..16].copy_from_slice(&(partition as u32).to_le_bytes());
    mbr[510] = 0x55;
    mbr[511] = 0xAA;
    let at = |sector: u64| SeekFrom::Start(sector * SECTOR);
    file.seek(at(0)).and_then(|_| file.write_all(&mbr)).map_err(write_error)?;
    let boot = boot_sector(&layout, start, label)?;
    file.seek(at(start)).and_then(|_| file.write_all(&boot)).map_err(write_error)?;
    // Each FAT starts with the media byte and the end marks of the two reserved entries; a label is the first root entry.
    let fat_start = start + 1;
    let first = if layout.fat16 { vec![0xF8, 0xFF, 0xFF, 0xFF] } else { vec![0xF8, 0xFF, 0xFF] };
    for copy in 0..2 {
        file.seek(at(fat_start + copy * layout.fat_sectors)).and_then(|_| file.write_all(&first)).map_err(write_error)?;
    }
    if !label.trim().is_empty() {
        let mut entry = [0u8; 32];
        let mut shown = [b' '; 11];
        for (slot, c) in shown.iter_mut().zip(label.to_ascii_uppercase().bytes().filter(|c| c.is_ascii_alphanumeric() || *c == b' ' || *c == b'_')) {
            *slot = c;
        }
        entry[..11].copy_from_slice(&shown);
        entry[11] = 0x08;
        let (date, time) = crate::media::write::fat_now();
        entry[22..24].copy_from_slice(&time.to_le_bytes());
        entry[24..26].copy_from_slice(&date.to_le_bytes());
        file.seek(at(fat_start + 2 * layout.fat_sectors)).and_then(|_| file.write_all(&entry)).map_err(write_error)?;
    }
    file.flush().map_err(write_error)
}

// ---- Amiga ----

const RDSK: u32 = 0x5244_534B;
const PART: u32 = 0x5041_5254;
const NONE: u32 = 0xFFFF_FFFF;

/// A block's longs as bytes, big-endian, with the checksum put in at the third long so that all of them sum to zero.
fn block(mut longs: [u32; 128], summed: usize) -> [u8; 512] {
    longs[1] = summed as u32;
    longs[2] = 0;
    let sum = longs[..summed].iter().fold(0u32, |s, l| s.wrapping_add(*l));
    longs[2] = 0u32.wrapping_sub(sum);
    let mut bytes = [0u8; 512];
    for (i, l) in longs.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&l.to_be_bytes());
    }
    bytes
}

/// A hard disk with nothing on it.
pub fn make_blank(path: &Path, bytes: u64) -> Result<(), String> {
    std::fs::File::create(path).and_then(|file| file.set_len(bytes)).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", path.display()))
}

/// Makes an Amiga hard disk image: with an RDB, a rigid disk block with the geometry and one partition, DH0, which
/// the Amiga formats; or plain, with nothing in it, which the Amiga's own tools partition and format.
pub fn make_hdf(path: &Path, megabytes: u32, rdb: bool, drive_name: &str) -> Result<(), String> {
    let write_error = |e: std::io::Error| crate::i18n::tf!("{} couldn't be written: {e}", path.display());
    let heads = 16u64;
    let sectors = 63u64;
    let cyl_blocks = heads * sectors;
    let cylinders = (u64::from(megabytes) * 1024 * 1024 / (cyl_blocks * SECTOR)).max(2);
    let mut file = std::fs::File::create(path).map_err(write_error)?;
    file.set_len(cylinders * cyl_blocks * SECTOR).map_err(write_error)?;
    if !rdb {
        return Ok(());
    }
    for (n, block) in rigid_disk(cylinders as u32, heads as u32, sectors as u32, drive_name, 0x444F_5301).iter().enumerate() {
        file.seek(SeekFrom::Start(n as u64 * SECTOR)).and_then(|_| file.write_all(block)).map_err(write_error)?;
    }
    file.flush().map_err(write_error)
}

/// The two blocks an Amiga's hard disk begins with: its geometry, and one partition of all but its first cylinder,
/// which the Amiga starts from, with a file system of `kind`.
pub fn rigid_disk(cylinders: u32, heads: u32, sectors: u32, drive_name: &str, kind: u32) -> [[u8; 512]; 2] {
    let cyl_blocks = heads * sectors;
    let mut rdsk = [0u32; 128];
    rdsk[0] = RDSK;
    rdsk[3] = 7;
    rdsk[4] = 512;
    rdsk[5] = 0x12;
    rdsk[6] = NONE;
    rdsk[7] = 1;
    rdsk[8] = NONE;
    rdsk[9] = NONE;
    for l in &mut rdsk[10..16] {
        *l = NONE;
    }
    rdsk[16] = cylinders;
    rdsk[17] = sectors;
    rdsk[18] = heads;
    rdsk[20] = cylinders;
    rdsk[32] = 0;
    rdsk[33] = cyl_blocks - 1;
    rdsk[34] = 1;
    rdsk[35] = cylinders - 1;
    rdsk[36] = cyl_blocks;
    rdsk[38] = 1;
    for (at, text) in [(40, &b"LIMONITR"[..]), (42, b"HARD DISK IMAGE  "), (46, b"1.0 ")] {
        for (i, c) in text.iter().take(if at == 40 { 8 } else if at == 42 { 16 } else { 4 }).enumerate() {
            rdsk[at + i / 4] |= u32::from(*c) << (24 - 8 * (i % 4));
        }
    }
    let mut part = [0u32; 128];
    part[0] = PART;
    part[3] = 7;
    part[4] = NONE;
    part[5] = 1;
    let name: Vec<u8> = drive_name.bytes().filter(|c| c.is_ascii_alphanumeric() || *c == b'_').take(30).collect();
    let name = if name.is_empty() { b"DH0".to_vec() } else { name };
    // The drive name is a BCPL string: its length, then its letters, in the 32 bytes after the device flags.
    let mut bytes = [0u8; 32];
    bytes[0] = name.len() as u8;
    bytes[1..=name.len()].copy_from_slice(&name);
    for i in 0..8 {
        part[9 + i] = u32::from_be_bytes([bytes[i * 4], bytes[i * 4 + 1], bytes[i * 4 + 2], bytes[i * 4 + 3]]);
    }
    let environment = [16, 128, 0, heads, 1, sectors, 2, 0, 0, 1, cylinders - 1, 30, 0, 0x7FFF_FFFF, 0xFFFF_FFFE, 0, kind];
    part[32..49].copy_from_slice(&environment);
    [block(rdsk, 64), block(part, 64)]
}

/// The biggest Amiga disk made ready formatted, in megabytes.
pub const MOST_FORMATTED_AMIGA: u32 = 512;

/// As `make_hdf` with an RDB, its partition formatted too, with the Fast File System that Kickstart 2.0 and later have
/// in ROM, and called `label`.
pub fn make_formatted_hdf(path: &Path, megabytes: u32, drive_name: &str, label: &str) -> Result<(), String> {
    if megabytes > MOST_FORMATTED_AMIGA {
        return Err(crate::i18n::tf!("An Amiga disk made ready formatted can't be bigger than {MOST_FORMATTED_AMIGA} MB."));
    }
    make_hdf(path, megabytes, true, drive_name)?;
    let write_error = |e: std::io::Error| crate::i18n::tf!("{} couldn't be written: {e}", path.display());
    let mut file = std::fs::OpenOptions::new().write(true).open(path).map_err(write_error)?;
    // The partition is every cylinder after the first, which has the RDB.
    let start = CYLINDER;
    let length = file.metadata().map_err(write_error)?.len() - start;
    let volume = crate::media::write::amiga_format((length / SECTOR) as u32, label, true);
    // Only what isn't zeros, so the file stays sparse where it can.
    for (n, piece) in volume.chunks(CYLINDER as usize).enumerate() {
        if piece.iter().any(|b| *b != 0) {
            file.seek(SeekFrom::Start(start + n as u64 * CYLINDER)).and_then(|_| file.write_all(piece)).map_err(write_error)?;
        }
    }
    file.flush().map_err(write_error)
}

// ---- Opening a disk for a machine ----

/// A disk in sectors of 512 bytes, as a machine's controller sees it.
pub trait BlockDisk {
    /// How many sectors it has.
    fn sectors(&self) -> u64;
    fn read_sector(&mut self, lba: u64, into: &mut [u8; 512]) -> Result<(), String>;
    fn write_sector(&mut self, lba: u64, from: &[u8; 512]) -> Result<(), String>;
    /// The geometry the disk was made with: cylinders, heads, sectors a track.
    fn geometry(&self) -> (u64, u64, u64) {
        let sectors = self.sectors();
        (sectors / (HEADS * SECTORS), HEADS, SECTORS)
    }
}

/// A disk image in a file.
pub struct FileDisk {
    file: std::fs::File,
    sectors: u64,
    pub writable: bool,
}

impl FileDisk {
    pub fn open(path: &Path, writable: bool) -> Result<FileDisk, String> {
        let file = std::fs::OpenOptions::new().read(true).write(writable).open(path).map_err(|e| crate::i18n::tf!("{} couldn't be opened: {e}", path.display()))?;
        let length = file.metadata().map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", path.display()))?.len();
        Ok(FileDisk { file, sectors: length / SECTOR, writable })
    }
}

impl BlockDisk for FileDisk {
    fn sectors(&self) -> u64 {
        self.sectors
    }

    fn read_sector(&mut self, lba: u64, into: &mut [u8; 512]) -> Result<(), String> {
        if lba >= self.sectors {
            return Err(crate::i18n::tf!("Sector {lba} is past the end of the disk."));
        }
        self.file.seek(SeekFrom::Start(lba * SECTOR)).and_then(|_| self.file.read_exact(into)).map_err(|e| crate::i18n::tf!("Sector {lba} couldn't be read: {e}"))
    }

    fn write_sector(&mut self, lba: u64, from: &[u8; 512]) -> Result<(), String> {
        if !self.writable {
            return Err(crate::i18n::tr("The disk is read-only.").into());
        }
        if lba >= self.sectors {
            return Err(crate::i18n::tf!("Sector {lba} is past the end of the disk."));
        }
        self.file.seek(SeekFrom::Start(lba * SECTOR)).and_then(|_| self.file.write_all(from)).map_err(|e| crate::i18n::tf!("Sector {lba} couldn't be written: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::write::{Addition, writer};
    use std::sync::Arc;

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-hd-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_boot_code_assembles_and_fits() {
        let mbr = mbr_code().unwrap();
        assert!(mbr.len() > 60 && mbr.len() <= 446, "{}", mbr.len());
        let boot = boot_code().unwrap();
        assert!(boot.len() > 30 && boot.len() <= 448, "{}", boot.len());
        assert_eq!(mbr[0], 0xFA, "starts with CLI");
    }

    #[test]
    fn sizes_say_which_dos_can_use_them() {
        assert!(dos_words(10).contains("2.0"));
        assert!(dos_words(32).contains("3.0"));
        assert!(dos_words(504).contains("3.31"));
        assert!(dos_words(1024).contains("DOS 7"));
        assert!(PcDisk::Dos2.takes(16) && !PcDisk::Dos2.takes(20));
        assert!(PcDisk::Dos3.takes(32) && !PcDisk::Dos3.takes(40));
        assert!(PcDisk::Dos331.takes(504) && !PcDisk::Dos331.takes(1024));
        assert!(PcDisk::Blank.takes(2048));
        // The sizes are whole cylinders and no more than a cylinder under their names.
        for mb in PC_SIZES {
            let bytes = pc_bytes(mb);
            assert_eq!(bytes % CYLINDER, 0);
            assert!(bytes <= u64::from(mb) * 1024 * 1024 && bytes + CYLINDER > u64::from(mb) * 1024 * 1024, "{mb}");
        }
    }

    #[test]
    fn a_blank_pc_disk_is_nothing_but_zeros_of_the_right_size() {
        let dir = scratch("blank");
        let path = dir.join("blank.img");
        make_pc(&path, 20, PcDisk::Blank, "").unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len() as u64, pc_bytes(20));
        assert!(bytes.iter().all(|b| *b == 0));
        assert!(make_pc(&dir.join("x.img"), 40, PcDisk::Dos2, "").is_err(), "DOS 2 can't use 40 MB");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The disk's first partition as Limoniter's FAT code reads it: an MBR, a boot sector, a FAT, and files put in
    /// and read back through the writer.
    fn read_back(path: &Path) -> Vec<u8> {
        let bytes = std::fs::read(path).unwrap();
        let mut volume = writer("c.img", bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let program = vec![0xC3; 5000];
        volume.add(None, &Addition { name: "HELLO.COM".into(), bytes: program.clone(), ..Default::default() }).unwrap();
        volume.make_folder(None, "GAMES").unwrap();
        let reopened = crate::media::write::tests::reopened(volume.as_ref(), "c.img");
        let names = crate::media::write::tests::names(reopened.as_ref(), None);
        assert!(names.iter().any(|n| n == "HELLO.COM") && names.iter().any(|n| n == "GAMES"), "{names:?}");
        volume.bytes().to_vec()
    }

    #[test]
    fn every_size_formats_and_reads_back_in_limoniters_fat_code() {
        let dir = scratch("sizes");
        for (kind, sizes, fat16, types) in [
            (PcDisk::Dos2, &[5u32, 10, 16][..], false, &[0x01u8][..]),
            (PcDisk::Dos3, &[5, 10, 16, 20, 32][..], true, &[0x04]),
            (PcDisk::Dos331, &[10, 20, 32, 40, 64, 128, 252, 504][..], true, &[0x04, 0x06]),
        ] {
            for mb in sizes {
                if kind != PcDisk::Dos2 && *mb <= 5 {
                    continue;
                }
                let path = dir.join(format!("c-{mb}.img"));
                make_pc(&path, *mb, kind, "LIMONITER").unwrap_or_else(|e| panic!("{kind:?} {mb}: {e}"));
                let head = std::fs::read(&path).map(|b| b[..512].to_vec()).unwrap();
                assert_eq!(&head[510..], &[0x55, 0xAA]);
                assert_eq!(head[446], 0x80, "active");
                assert!(types.contains(&head[450]), "{kind:?} {mb} MB has type {:#x}", head[450]);
                let (first, count) = (u32::from_le_bytes(head[454..458].try_into().unwrap()), u32::from_le_bytes(head[458..462].try_into().unwrap()));
                assert_eq!(u64::from(first) + u64::from(count), pc_bytes(*mb) / 512, "the partition runs to the disk's end");
                let boot = std::fs::read(&path).map(|b| b[512 * 63..512 * 64].to_vec()).unwrap();
                assert_eq!(boot[54..60], if fat16 { *b"FAT16 " } else { *b"FAT12 " });
                assert_eq!(&boot[43..54], b"LIMONITER  ");
                if mb <= &504 {
                    // Big disks are read whole by the writer: that's its limit, and 504 MB is the biggest it takes.
                    read_back(&path);
                }
                std::fs::remove_file(&path).unwrap();
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_layouts_follow_the_dos_rules() {
        // DOS 2: 4K clusters on a 10 MB disk, FAT12.
        let ten = layout(cylinders(10) * 1008 - 63, true).unwrap();
        assert_eq!((ten.fat16, ten.per_cluster), (false, 8));
        // 32 MB in FAT16 has 2K clusters, and 504 MB has 8K.
        assert_eq!(layout(cylinders(32) * 1008 - 63, false).unwrap().per_cluster, 4);
        let big = layout(cylinders(504) * 1008 - 63, false).unwrap();
        assert_eq!(big.per_cluster, 16);
        assert!(big.fat_sectors * 512 / 2 >= 64_000);
        // The FAT is big enough for its clusters.
        let clusters = (big.total - 1 - 2 * big.fat_sectors - 32) / big.per_cluster;
        assert!(clusters <= 65524 && (clusters + 2) * 2 <= big.fat_sectors * 512);
    }

    #[test]
    fn formatted_images_pass_fsck_and_mtools_when_they_are_installed() {
        let dir = scratch("tools");
        let fsck = crate::media::write::tests::tool("fsck.fat");
        let mdir = crate::media::write::tests::tool("mdir");
        if fsck.is_none() && mdir.is_none() {
            eprintln!("neither fsck.fat nor mtools is installed: not checked");
            return;
        }
        for (kind, mb) in [(PcDisk::Dos2, 10u32), (PcDisk::Dos3, 32), (PcDisk::Dos331, 252)] {
            let path = dir.join(format!("c-{mb}.img"));
            make_pc(&path, mb, kind, "CHECK").unwrap();
            // Files put in by Limoniter's writer, which the tools then have to agree with.
            let bytes = read_back(&path);
            std::fs::write(&path, bytes).unwrap();
            let offset = 63 * 512;
            if let Some(fsck) = &fsck {
                // fsck.fat takes a file system, not a disk: the partition is cut out.
                let part = dir.join("part.img");
                let all = std::fs::read(&path).unwrap();
                std::fs::write(&part, &all[offset..]).unwrap();
                let out = crate::platform::command(fsck).arg("-n").arg(&part).output().unwrap();
                assert!(out.status.success(), "{kind:?} {mb} MB: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            }
            if let Some(mdir) = &mdir {
                let out = crate::platform::command(mdir).arg("-i").arg(format!("{}@@{offset}", path.display())).arg("::").output().unwrap();
                let text = String::from_utf8_lossy(&out.stdout).into_owned();
                assert!(out.status.success() && text.contains("HELLO") && text.contains("CHECK"), "{kind:?} {mb} MB: {text}{}", String::from_utf8_lossy(&out.stderr));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_hdf_with_an_rdb_has_blocks_that_add_up() {
        let dir = scratch("hdf");
        let path = dir.join("dh0.hdf");
        make_hdf(&path, 16, true, "Work").unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let long = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
        assert_eq!(&bytes[..4], b"RDSK");
        for block in [0usize, 512] {
            let sum = (0..long(block + 4) as usize).fold(0u32, |s, i| s.wrapping_add(long(block + i * 4)));
            assert_eq!(sum, 0, "block at {block} sums to zero");
        }
        let (cylinders, sectors, heads) = (long(64), long(68), long(72));
        assert_eq!(u64::from(cylinders) * u64::from(sectors) * u64::from(heads) * 512, bytes.len() as u64);
        assert_eq!(long(28), 1, "the partition list starts at block 1");
        assert_eq!(&bytes[512..516], b"PART");
        assert_eq!((bytes[512 + 36], &bytes[512 + 37..512 + 41]), (4, &b"Work"[..]));
        // The partition: DOS\1, in the cylinders after the one with the RDB, to the last.
        let environment = 512 + 32 * 4;
        assert_eq!((long(environment + 9 * 4), long(environment + 10 * 4)), (1, cylinders - 1));
        assert_eq!(long(environment + 16 * 4), 0x444F_5301);
        assert_eq!(long(512 + 20), 1, "bootable");
        // Limoniter's own reader knows it for an Amiga hard disk.
        let kind = crate::media::open(Arc::new(bytes), "dh0.hdf").map(|v| v.describe());
        assert!(kind.is_ok(), "{kind:?}");
        // Plain: nothing in it but the size.
        let plain = dir.join("plain.hdf");
        make_hdf(&plain, 16, false, "").unwrap();
        let bytes = std::fs::read(&plain).unwrap();
        assert!(bytes.iter().all(|b| *b == 0));
        assert_eq!(bytes.len(), std::fs::metadata(&path).unwrap().len() as usize);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_formatted_hdf_opens_empty_and_takes_files() {
        let dir = scratch("formatted-hdf");
        for megabytes in [16, 256] {
            let path = dir.join("dh0.hdf");
            make_formatted_hdf(&path, megabytes, "DH0", "Work").unwrap();
            let volume = crate::media::open(Arc::new(std::fs::read(&path).unwrap()), "dh0.hdf").unwrap();
            let top = volume.list(None).unwrap();
            // The disk's partition is a folder of its own, or the disk itself where there's only one.
            let inside = match top.first() {
                Some(partition) if partition.is_dir => volume.list(Some(partition)).unwrap(),
                _ => top,
            };
            assert!(inside.is_empty(), "{inside:?}");
            assert!(std::fs::read(&path).unwrap()[CYLINDER as usize..].starts_with(b"DOS\x01"));
        }
        assert!(make_formatted_hdf(&dir.join("big.hdf"), 1024, "DH0", "Work").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_disk_reads_and_writes_sectors() {
        let dir = scratch("file");
        let path = dir.join("c.img");
        make_pc(&path, 10, PcDisk::Dos331, "").unwrap();
        let mut disk = FileDisk::open(&path, true).unwrap();
        assert_eq!(disk.sectors(), pc_bytes(10) / 512);
        let (c, h, s) = disk.geometry();
        assert_eq!((h, s), (16, 63));
        assert_eq!(c * 16 * 63, disk.sectors());
        let mut sector = [0u8; 512];
        disk.read_sector(0, &mut sector).unwrap();
        assert_eq!(&sector[510..], &[0x55, 0xAA]);
        let data = [7u8; 512];
        disk.write_sector(100, &data).unwrap();
        let mut back = [0u8; 512];
        disk.read_sector(100, &mut back).unwrap();
        assert_eq!(back, data);
        assert!(disk.read_sector(disk.sectors(), &mut back).is_err());
        let mut read_only = FileDisk::open(&path, false).unwrap();
        assert!(read_only.write_sector(1, &data).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
