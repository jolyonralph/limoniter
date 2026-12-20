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

#[cfg(test)]
mod tests {
    use super::*;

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
