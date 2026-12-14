//! The Oric-1 and Oric Atmos (Tangerine and Oric Products, 1983 and 1984): how their tapes and disks are told from
//! other machines' files. Both machines run the same programs, so Limoniter has one machine for them.

/// The Oric's disk images (Oricutron's .dsk) start with this.
const DISK_SIGNATURE: &[u8] = b"MFM_DISK";

/// Whether these bytes are an Oric tape (.tap): a run of $16 sync bytes, then $24, then the header (two bytes the
/// ROM ignores, the file type, the autorun flag, the end and start addresses, a spare byte and the name ended by a
/// zero). A Spectrum .tap starts with its first block's length instead, never $16 $16 $16.
pub fn is_tape(bytes: &[u8]) -> bool {
    let syncs = bytes.iter().take_while(|b| **b == 0x16).count();
    if syncs < 3 || bytes.get(syncs) != Some(&0x24) {
        return false;
    }
    let header = &bytes[syncs + 1..];
    // The type is $00 for BASIC and $80 for machine code; the autorun flag is $00, $80 or $C7.
    header.len() >= 10 && matches!(header[2], 0x00 | 0x80) && matches!(header[3], 0x00 | 0x80 | 0xC7) && header[4..6] >= header[6..8] && header[9..].contains(&0)
}

/// Whether these bytes are an Oric disk image.
pub fn is_disk(bytes: &[u8]) -> bool {
    bytes.starts_with(DISK_SIGNATURE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tape(kind: u8, autorun: u8) -> Vec<u8> {
        let mut t = vec![0x16, 0x16, 0x16, 0x16, 0x24, 0, 0, kind, autorun, 0x05, 0xFF, 0x05, 0x01, 0];
        t.extend(b"GAME\0");
        t.extend([1, 2, 3]);
        t
    }

    #[test]
    fn oric_tapes_are_known_by_their_sync_and_header() {
        assert!(is_tape(&tape(0x80, 0xC7)));
        assert!(is_tape(&tape(0x00, 0x00)));
        assert!(!is_tape(&tape(0x42, 0x00)));
        // A Spectrum tape starts with a block length (19, for a header).
        assert!(!is_tape(&[0x13, 0x00, 0x00, 0x03, b'A', 0x20, 0x20]));
        assert!(!is_tape(&[0x16, 0x16, 0x24, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn oric_disks_start_with_mfm_disk() {
        assert!(is_disk(b"MFM_DISK\x00\x00"));
        assert!(!is_disk(b"EXTENDED CPC DSK"));
    }
}
