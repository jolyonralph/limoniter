//! The classic Macintosh (68000 Macs with System 1 to Mac OS 9): how its floppy images are told from other
//! machines' files, by the volume's own markers.

/// The sizes of the Mac's floppies: 400K single-sided, 800K double-sided, 1.44M high-density.
const FLOPPIES: [usize; 3] = [409_600, 819_200, 1_474_560];

/// A DiskCopy 4.2 image has a 84-byte header, ending with $0100 at offset 82.
const DC42_HEADER: usize = 84;

/// Whether these bytes are a Mac floppy image, raw or in DiskCopy 4.2's wrapping: the volume's master directory
/// block, in the third 512-byte sector, starts with "BD" (HFS) or $D2D7 (the older MFS).
pub fn is_floppy(bytes: &[u8]) -> bool {
    let volume_marked = |volume: &[u8]| matches!(volume.get(1024..1026), Some([0x42, 0x44] | [0xD2, 0xD7]));
    if FLOPPIES.contains(&bytes.len()) {
        return volume_marked(bytes);
    }
    // DiskCopy's data follows its header, and its tags (12 bytes a sector) may follow the data.
    bytes.len() > DC42_HEADER && bytes.get(82..84) == Some(&[0x01, 0x00][..]) && volume_marked(&bytes[DC42_HEADER..])
}

/// Whether it's the start of a whole hard disk's image, as a SCSI Mac has it: the block that says which drivers it has ("ER"), and after it
/// the partition map, of the newer sort ("PM") or the older ("TS").
pub fn is_hard_disk(bytes: &[u8]) -> bool {
    bytes.starts_with(b"ER") && matches!(bytes.get(512..514), Some(b"PM" | b"TS"))
}

/// Whether it's a hard disk's volume by itself, as Mini vMac and Basilisk II have one: no driver or partitions, but the HFS volume
/// from the first block. Its third block describes it, and is looked at closely, as it can be of any size.
pub fn is_volume(bytes: &[u8]) -> bool {
    let Some(about) = bytes.get(1024..1536).filter(|about| about.starts_with(b"BD")) else { return false };
    let blocks = u16::from_be_bytes([about[18], about[19]]);
    let block_bytes = u32::from_be_bytes([about[20], about[21], about[22], about[23]]);
    !is_floppy(bytes) && blocks > 0 && block_bytes > 0 && block_bytes.is_multiple_of(512) && (1..=27).contains(&about[36])
}

/// Any disk of a Mac's: a floppy, a whole hard disk or a volume by itself.
pub fn is_disk(bytes: &[u8]) -> bool {
    is_floppy(bytes) || is_hard_disk(bytes) || is_volume(bytes)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A made-up volume by itself, in an image of this many bytes.
    pub fn volume(bytes: usize) -> Vec<u8> {
        let mut image = vec![0u8; bytes];
        image[..2].copy_from_slice(b"LK");
        image[1024..1026].copy_from_slice(b"BD");
        image[1042..1044].copy_from_slice(&100u16.to_be_bytes());
        image[1044..1048].copy_from_slice(&1024u32.to_be_bytes());
        image[1060..1065].copy_from_slice(b"\x04Disk");
        image
    }

    #[test]
    fn a_volume_by_itself_is_known_whatever_its_size() {
        for size in [200_000, 1_000_448, 5_000_000] {
            let image = volume(size);
            assert!(is_volume(&image) && is_disk(&image) && !is_hard_disk(&image) && !is_floppy(&image), "{size}");
        }
        // A floppy is one by its size, and two letters alone don't make a volume.
        assert!(!is_volume(&volume(819_200)) && is_floppy(&volume(819_200)));
        let mut chance = vec![0u8; 5_000_000];
        chance[1024..1026].copy_from_slice(b"BD");
        assert!(!is_disk(&chance) && !is_disk(b"BD"));
    }

    #[test]
    fn mac_floppies_are_known_by_their_volume() {
        let mut disk = vec![0u8; 819_200];
        assert!(!is_floppy(&disk));
        disk[1024..1026].copy_from_slice(b"BD");
        assert!(is_floppy(&disk));
        let mut mfs = vec![0u8; 409_600];
        mfs[1024..1026].copy_from_slice(&[0xD2, 0xD7]);
        assert!(is_floppy(&mfs));
        let mut wrapped = vec![0u8; DC42_HEADER];
        wrapped[82..84].copy_from_slice(&[1, 0]);
        wrapped.extend_from_slice(&disk);
        assert!(is_floppy(&wrapped));
        assert!(!is_floppy(&[0u8; 100]));
    }
}
