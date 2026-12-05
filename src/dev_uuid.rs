//! Tools, Developer, UUID: new version 4 and 7 UUIDs, and a UUID read (version, variant, and the time a v1, v6 or v7
//! holds). Random bytes come from the system's generator through `ring`.

use chrono::{DateTime, Utc};

fn random_bytes() -> [u8; 16] {
    let mut bytes = [0u8; 16];
    if ring::rand::SystemRandom::new().fill(&mut bytes).is_err() {
        // The system's generator failing is all but unheard of; the standard library's hashing keys are random too.
        use std::hash::{BuildHasher, Hasher};
        for chunk in bytes.chunks_mut(8) {
            chunk.copy_from_slice(&std::collections::hash_map::RandomState::new().build_hasher().finish().to_le_bytes());
        }
    }
    bytes
}

use ring::rand::SecureRandom;

fn format(bytes: &[u8; 16]) -> String {
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

fn stamp(bytes: &mut [u8; 16], version: u8) {
    bytes[6] = bytes[6] & 0x0F | version << 4;
    bytes[8] = bytes[8] & 0x3F | 0x80;
}

/// A random (version 4) UUID.
pub fn v4() -> String {
    let mut bytes = random_bytes();
    stamp(&mut bytes, 4);
    format(&bytes)
}

/// A version 7 UUID for a time in Unix milliseconds: that time, then random bits, so they sort by when made.
pub fn v7_at(millis: u64) -> String {
    let mut bytes = random_bytes();
    bytes[..6].copy_from_slice(&millis.to_be_bytes()[2..]);
    stamp(&mut bytes, 7);
    format(&bytes)
}

pub fn v7() -> String {
    v7_at(Utc::now().timestamp_millis().max(0) as u64)
}

/// What a UUID is, said line by line, or what's wrong with the text.
pub fn describe(text: &str) -> Result<String, String> {
    let bytes = parse(text)?;
    let version = bytes[6] >> 4;
    let variant_bits = bytes[8] >> 4;
    let variant = match variant_bits {
        0..=7 => crate::i18n::tr("NCS (reserved, old)"),
        8..=0xB => crate::i18n::tr("RFC 9562 (the usual one)"),
        0xC | 0xD => crate::i18n::tr("Microsoft (reserved)"),
        _ => crate::i18n::tr("Reserved for the future"),
    };
    let kind = match version {
        1 => crate::i18n::tr("1: time and node"),
        2 => crate::i18n::tr("2: DCE security"),
        3 => crate::i18n::tr("3: name, hashed with MD5"),
        4 => crate::i18n::tr("4: random"),
        5 => crate::i18n::tr("5: name, hashed with SHA-1"),
        6 => crate::i18n::tr("6: time, sortable"),
        7 => crate::i18n::tr("7: Unix time and random, sortable"),
        8 => crate::i18n::tr("8: custom"),
        _ if bytes.iter().all(|b| *b == 0) => crate::i18n::tr("Nil UUID (all zero)"),
        _ if bytes.iter().all(|b| *b == 0xFF) => crate::i18n::tr("Max UUID (all ones)"),
        _ => crate::i18n::tr("Not a defined version"),
    };
    let mut out = crate::i18n::tf!("UUID: {}\nVersion: {kind}\nVariant: {variant}", format(&bytes));
    let made = match version {
        1 => {
            let low = u64::from(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
            let mid = u64::from(u16::from_be_bytes([bytes[4], bytes[5]]));
            let high = u64::from(u16::from_be_bytes([bytes[6], bytes[7]]) & 0x0FFF);
            Some(gregorian(high << 48 | mid << 32 | low))
        }
        6 => {
            let high = u64::from(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
            let mid = u64::from(u16::from_be_bytes([bytes[4], bytes[5]]));
            let low = u64::from(u16::from_be_bytes([bytes[6], bytes[7]]) & 0x0FFF);
            Some(gregorian(high << 28 | mid << 12 | low))
        }
        7 => {
            let mut millis = [0u8; 8];
            millis[2..].copy_from_slice(&bytes[..6]);
            DateTime::from_timestamp_millis(u64::from_be_bytes(millis) as i64)
        }
        _ => None,
    };
    if let Some(time) = made {
        out += &crate::i18n::tf!("\nMade: {}", time.format("%Y-%m-%d %H:%M:%S%.3f UTC"));
    }
    if version == 1 {
        out += &crate::i18n::tf!("\nNode: {}", bytes[10..].iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":"));
    }
    Ok(out)
}

/// A time counted in 100 nanosecond ticks from 15 October 1582.
fn gregorian(ticks: u64) -> DateTime<Utc> {
    const TO_UNIX: i128 = 122_192_928_000_000_000;
    let unix_ticks = ticks as i128 - TO_UNIX;
    let secs = unix_ticks.div_euclid(10_000_000) as i64;
    let nanos = (unix_ticks.rem_euclid(10_000_000) * 100) as u32;
    DateTime::from_timestamp(secs, nanos).unwrap_or_default()
}

/// A UUID written with or without dashes, braces, `urn:uuid:` or quotes.
pub fn parse(text: &str) -> Result<[u8; 16], String> {
    let t = text.trim().trim_matches(['"', '\'', '{', '}']);
    let t = t.strip_prefix("urn:uuid:").unwrap_or(t);
    let digits: String = t.chars().filter(|c| *c != '-').collect();
    if digits.len() != 32 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(crate::i18n::tf!("That isn't a UUID: it has {} hexadecimal digits where 32 are wanted.", digits.chars().filter(char::is_ascii_hexdigit).count()));
    }
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&digits[i * 2..i * 2 + 2], 16).unwrap_or(0);
    }
    Ok(out)
}

/// A UUID found in a line of text, if one is there.
pub fn find_in(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len().saturating_sub(35)).find_map(|i| {
        let candidate: String = chars[i..i + 36].iter().collect();
        let dashes_right = [8, 13, 18, 23].iter().all(|d| chars[i + d] == '-');
        (dashes_right && parse(&candidate).is_ok()).then_some(candidate)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_ones_have_their_version_and_variant() {
        let a = v4();
        assert_eq!(a.len(), 36);
        assert!(describe(&a).unwrap().contains("4: random"));
        assert_ne!(a, v4());
        let seven = v7_at(1_700_000_000_123);
        let read = describe(&seven).unwrap();
        assert!(read.contains("7: Unix time") && read.contains("2023-11-14 22:13:20.123 UTC"), "{read}");
        assert!(read.contains("RFC 9562"));
    }

    #[test]
    fn version_one_time_is_read() {
        // From RFC 9562's examples: C232AB00-9414-11EC-B3C8-9F6BDECED846 was made on 2022-02-22 19:22:22 UTC.
        let read = describe("C232AB00-9414-11EC-B3C8-9F6BDECED846").unwrap();
        assert!(read.contains("1: time and node") && read.contains("2022-02-22 19:22:22.000 UTC"), "{read}");
        assert!(read.contains("Node: 9f:6b:de:ce:d8:46"));
    }

    #[test]
    fn version_six_time_is_read() {
        let read = describe("1EC9414C-232A-6B00-B3C8-9F6BDECED846").unwrap();
        assert!(read.contains("2022-02-22 19:22:22.000 UTC"), "{read}");
    }

    #[test]
    fn forms_and_mistakes() {
        assert!(parse("{c232ab00941411ecb3c89f6bdeced846}").is_ok());
        assert!(parse("urn:uuid:C232AB00-9414-11EC-B3C8-9F6BDECED846").is_ok());
        assert!(parse("c232ab00").unwrap_err().contains("8 hexadecimal"));
        assert!(describe("00000000-0000-0000-0000-000000000000").unwrap().contains("Nil"));
        assert_eq!(find_in("id = \"c232ab00-9414-11ec-b3c8-9f6bdeced846\";").as_deref(), Some("c232ab00-9414-11ec-b3c8-9f6bdeced846"));
        assert_eq!(find_in("nothing here"), None);
    }
}
