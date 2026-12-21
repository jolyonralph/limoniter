//! Getting back sectors that no single reading has right. A flux image holds several revolutions of each track,
//! and a second read of the same disk holds more: each is a reading of the same bits, and a weak spot on the disk
//! gives a different wrong bit here and there each time. So the readings are compared bit by bit and the majority
//! taken; if that passes the sector's own check (the Amiga's checksum, IBM's CRC), it's the sector. If it doesn't,
//! and the readings disagree on only a few bits, every way those bits could be is tried against the check, and taken
//! only if exactly one passes, so a weak checksum can't let a wrong guess through.
//!
//! This works on the Amiga's MFM and IBM's MFM, whose sectors are found by their headers however their data reads.

use super::mfm::Copy;
use std::collections::{BTreeMap, BTreeSet};

/// The most bits in doubt whose every combination is tried: 2^12 tries of a sector's check.
pub const MOST_DOUBTFUL: usize = 12;

/// A sector got back, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Got {
    pub cylinder: u8,
    pub head: u8,
    pub id: u8,
    pub size: usize,
    pub data: Vec<u8>,
    pub how: String,
}

/// The sectors that can be got back from these readings, leaving out those `good` already has (by cylinder, head
/// and number as their headers give them).
pub fn get_back(copies: &[Copy], good: &BTreeSet<(u8, u8, u8)>) -> Vec<Got> {
    let mut groups: BTreeMap<(u8, u8, u8, usize, super::mfm::Check), Vec<&Copy>> = BTreeMap::new();
    for copy in copies {
        if !good.contains(&(copy.cylinder, copy.head, copy.id)) {
            groups.entry((copy.cylinder, copy.head, copy.id, copy.size, copy.check)).or_default().push(copy);
        }
    }
    let mut got: Vec<Got> = Vec::new();
    for ((cylinder, head, id, size, check), group) in groups {
        if got.iter().any(|g| (g.cylinder, g.head, g.id) == (cylinder, head, id)) {
            continue;
        }
        if let Some((payload, how)) = vote(&group, check) {
            got.push(Got { cylinder, head, id, size, data: group[0].data(&payload), how });
        }
    }
    got
}

/// The one set of bytes the readings agree on, by majority or by trying the bits in doubt, and how it was found.
fn vote(group: &[&Copy], check: super::mfm::Check) -> Option<(Vec<u8>, String)> {
    let n = group.len();
    let length = group[0].payload.len();
    let group: Vec<&&Copy> = group.iter().filter(|c| c.payload.len() == length).collect();
    if let Some(good) = group.iter().find(|c| Copy::passes(check, &c.payload)) {
        return Some((good.payload.clone(), crate::i18n::tr("read cleanly once its header was found").to_string()));
    }
    if n < 2 {
        return None;
    }
    let mut majority = vec![0u8; length];
    let mut doubtful = Vec::new();
    let mut ties = false;
    for bit in 0..length * 8 {
        let (byte, mask) = (bit / 8, 0x80u8 >> (bit % 8));
        let ones = group.iter().filter(|c| c.payload[byte] & mask != 0).count();
        if ones * 2 > n {
            majority[byte] |= mask;
        }
        if ones > 0 && ones < n {
            doubtful.push((byte, mask));
        }
        ties |= ones * 2 == n && ones > 0;
    }
    // A tie is no majority: those bits are only guesses, so they're tried every way, the majority's way among them.
    if !ties && Copy::passes(check, &majority) {
        return Some((majority, crate::i18n::tf!("by a bit-by-bit majority of {n} readings")));
    }
    if doubtful.is_empty() || doubtful.len() > MOST_DOUBTFUL {
        return None;
    }
    let mut passing = None;
    let mut count = 0;
    let mut trial = majority.clone();
    for combination in 0u32..(1 << doubtful.len()) {
        trial.copy_from_slice(&majority);
        for (i, (byte, mask)) in doubtful.iter().enumerate() {
            if combination & (1 << i) != 0 {
                trial[*byte] ^= mask;
            }
        }
        if Copy::passes(check, &trial) {
            count += 1;
            passing = Some(trial.clone());
        }
    }
    let k = doubtful.len();
    (count == 1).then(|| (passing.unwrap_or_default(), crate::i18n::tf!("by trying the {} ways its {k} doubtful bits could be, across {n} readings", 1u32 << k)))
}

#[cfg(test)]
mod tests {
    use super::super::mfm::{Check, Copy};
    use super::*;

    fn amiga_payload(data: &[u8]) -> Vec<u8> {
        const ODD: u32 = 0x5555_5555;
        let sum = data.as_chunks::<4>().0.iter().map(|c| u32::from_be_bytes(*c)).fold(0, |s, l| s ^ ((l >> 1) & ODD) ^ (l & ODD));
        [sum.to_be_bytes().to_vec(), data.to_vec()].concat()
    }

    fn ibm_payload(data: &[u8]) -> Vec<u8> {
        let crc = super::super::mfm::crc16(super::super::mfm::crc16(super::super::mfm::crc16(0xFFFF, &[0xA1; 3]), &[0xFB]), data);
        [data.to_vec(), crc.to_be_bytes().to_vec()].concat()
    }

    fn copy(check: Check, payload: &[u8], flips: &[usize]) -> Copy {
        let mut payload = payload.to_vec();
        for bit in flips {
            payload[bit / 8] ^= 0x80 >> (bit % 8);
        }
        Copy { cylinder: 3, head: 1, id: 4, size: 512, check, payload }
    }

    #[test]
    fn three_readings_wrong_in_different_places_give_the_sector_by_majority() {
        let data: Vec<u8> = (0..512u32).map(|n| (n * 13 + 5) as u8).collect();
        for (check, payload) in [(Check::Amiga, amiga_payload(&data)), (Check::Ibm(0xFB), ibm_payload(&data))] {
            assert!(Copy::passes(check, &payload));
            let copies = [copy(check, &payload, &[100, 2000]), copy(check, &payload, &[101]), copy(check, &payload, &[3000, 4001])];
            assert!(copies.iter().all(|c| !Copy::passes(check, &c.payload)));
            let got = get_back(&copies, &BTreeSet::new());
            assert_eq!(got.len(), 1);
            assert_eq!(got[0].data, data);
            assert_eq!(got[0].how, "by a bit-by-bit majority of 3 readings");
            // One that's already good is left alone.
            assert!(get_back(&copies, &BTreeSet::from([(3, 1, 4)])).is_empty());
        }
    }

    #[test]
    fn two_readings_that_disagree_on_a_few_bits_are_tried_every_way() {
        let data: Vec<u8> = (0..512u32).map(|n| (n * 7 + 1) as u8).collect();
        let payload = ibm_payload(&data);
        // Each wrong in different bits: the majority is no help, but the four bits in doubt make sixteen tries.
        let copies = [copy(Check::Ibm(0xFB), &payload, &[64, 900]), copy(Check::Ibm(0xFB), &payload, &[1500, 2222])];
        let got = get_back(&copies, &BTreeSet::new());
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].data, data);
        assert_eq!(got[0].how, "by trying the 16 ways its 4 doubtful bits could be, across 2 readings");
        // Both wrong in the same bit: nothing is in doubt, so nothing can be got back.
        let same = [copy(Check::Ibm(0xFB), &payload, &[64]), copy(Check::Ibm(0xFB), &payload, &[64])];
        assert!(get_back(&same, &BTreeSet::new()).is_empty());
        // Too many bits in doubt: not tried.
        let wide: Vec<usize> = (0..14).map(|i| i * 97).collect();
        let many = [copy(Check::Ibm(0xFB), &payload, &wide), copy(Check::Ibm(0xFB), &payload, &[])];
        let got = get_back(&many, &BTreeSet::new());
        assert!(got.iter().all(|g| g.how.starts_with("read cleanly")), "{got:?}");
    }

    #[test]
    fn an_amiga_guess_that_two_ways_pass_is_refused() {
        // The Amiga's checksum is an XOR: two flipped bits in the same place of two longwords' same half cancel out,
        // so with those two in doubt, two of the four ways pass and neither can be trusted.
        let data: Vec<u8> = (0..512u32).map(|n| (n * 3) as u8).collect();
        let payload = amiga_payload(&data);
        let copies = [copy(Check::Amiga, &payload, &[32 + 7]), copy(Check::Amiga, &payload, &[64 + 7])];
        assert!(get_back(&copies, &BTreeSet::new()).is_empty());
    }
}
