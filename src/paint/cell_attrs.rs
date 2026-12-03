//! Each cell's attributes, as the cell machines keep them: which colour is a cell's INK (its set bits) and which its
//! PAPER (its clear bits). A cell's pixels are only colours, so without these the roles would have to be guessed from
//! the pixels every time (the colour that fills most of the cell is the PAPER), and an opened screen saved again could
//! come out with INK and PAPER the other way round, and a cell of one colour would lose the INK it hides.
//!
//! A cell's colours are kept by the value of its bits: for the two-colour cells (the Spectrum's, the C64's hires, the
//! MSX's) the PAPER and the INK; for the C64's multicolour the colours of the bit pairs 01, 10 and 11 (00 is the
//! picture's background, which every cell shares). All plain data, so it is tested without a window.

use super::format::CellRule;

/// A cell's colours by the value of its bits: `[PAPER, INK, INK]` for a cell of two colours, and the colours of the
/// bit pairs 01, 10 and 11 for the C64's multicolour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellAttr(pub [u8; 3]);

impl CellAttr {
    /// A two-colour cell's attributes.
    pub fn two(paper: u8, ink: u8) -> CellAttr {
        CellAttr([paper, ink, ink])
    }

    pub fn paper(self) -> u8 {
        self.0[0]
    }

    pub fn ink(self) -> u8 {
        self.0[1]
    }
}

/// What makes two colours one in a cell: for the Spectrum's kind, a colour and its bright twin are the same.
pub fn key(rule: &CellRule, c: u8) -> u8 {
    if rule.shared_bright { c & 7 } else { c }
}

/// The colours a cell's bits stand for, by their value: PAPER and INK, or the background and the three bit pairs.
pub fn colours(rule: &CellRule, background: u8, a: CellAttr) -> Vec<u8> {
    if rule.background { vec![background, a.0[0], a.0[1], a.0[2]] } else { vec![a.0[0], a.0[1]] }
}

/// The value of the bits that show this colour in the cell (the lowest when two show it), or None when none do.
pub fn bits_of(rule: &CellRule, background: u8, a: CellAttr, c: u8) -> Option<u8> {
    colours(rule, background, a).iter().position(|&m| key(rule, m) == key(rule, c)).map(|p| p as u8)
}

/// The value of all the bits set: 1 for a two-colour cell, 3 (the bit pair 11) for multicolour.
pub fn all_set(rule: &CellRule) -> u8 {
    if rule.background { 3 } else { 1 }
}

/// Whether every pixel of the cell is one of its colours.
pub fn fits(rule: &CellRule, background: u8, a: CellAttr, cell: &[u8]) -> bool {
    let shown = colours(rule, background, a);
    cell.iter().all(|&c| shown.iter().any(|&m| key(rule, m) == key(rule, c)))
}

/// The colours of a run of pixels with how many each has, the most first, then by number.
pub fn most_used(cell: &[u8], skip: Option<u8>) -> Vec<(u8, usize)> {
    let mut counts = [0usize; 256];
    for &c in cell {
        counts[usize::from(c)] += 1;
    }
    let mut used: Vec<(u8, usize)> = (0..=255u8).filter(|&c| counts[usize::from(c)] > 0 && Some(c) != skip).map(|c| (c, counts[usize::from(c)])).collect();
    used.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    used
}

/// The INK given to a cell of one colour, so that its set bits can be told apart from its PAPER: the machine's
/// white or black (the Spectrum's as bright as the PAPER), whichever is further from it.
pub fn hidden_ink(format_id: &str, paper: u8) -> u8 {
    if format_id.starts_with("zx-") {
        let ink = if paper & 7 < 4 { 7 } else { 0 };
        ink | (paper & 8)
    } else if format_id.starts_with("msx") {
        if paper == 15 { 1 } else { 15 }
    } else if paper == 1 {
        0
    } else {
        1
    }
}

/// Whether a Spectrum cell's pixels are BRIGHT: one of its colours other than black is bright, or it is all black and
/// that black is the bright one.
pub fn spectrum_bright(cell: &[u8]) -> bool {
    cell.iter().any(|&c| c >= 9) || (!cell.iter().any(|&c| (1..8).contains(&c)) && cell.contains(&8))
}

/// A cell's attributes worked out from its pixels alone, as they always were: the colour that fills most of the cell
/// is the PAPER (the lower number when two fill the same) and the next the INK; a cell of one colour gets a
/// contrasting INK. For multicolour, the three most used colours besides the background, in number order.
pub fn derive(rule: &CellRule, background: u8, format_id: &str, cell: &[u8]) -> CellAttr {
    if rule.background {
        let mut kept: Vec<u8> = most_used(cell, Some(background)).into_iter().take(3).map(|(c, _)| c).collect();
        kept.sort_unstable();
        kept.resize(3, background);
        return CellAttr([kept[0], kept[1], kept[2]]);
    }
    if rule.shared_bright {
        let keys: Vec<u8> = cell.iter().map(|&c| c & 7).collect();
        let kept = most_used(&keys, None);
        let bright = if spectrum_bright(cell) { 8 } else { 0 };
        let paper = kept.first().map_or(0, |k| k.0) | bright;
        let ink = kept.get(1).map_or_else(|| hidden_ink(format_id, paper), |k| k.0 | bright);
        return CellAttr::two(paper, ink);
    }
    let kept = most_used(cell, None);
    let paper = kept.first().map_or(0, |k| k.0);
    let ink = kept.get(1).map_or_else(|| hidden_ink(format_id, paper), |k| k.0);
    CellAttr::two(paper, ink)
}

/// The attributes as they are kept when they still fit the cell's pixels, or else worked out from the pixels.
pub fn now(rule: &CellRule, background: u8, format_id: &str, kept: Option<CellAttr>, cell: &[u8]) -> CellAttr {
    match kept {
        Some(a) if fits(rule, background, a, cell) => a,
        _ => derive(rule, background, format_id, cell),
    }
}

/// A cell's attributes after its pixels were changed from `before` to `after` (both made legal). A colour still in
/// the cell keeps its role; a new colour takes the place of the one it replaced (the one whose pixels it most took
/// over); a cell never set before is worked out from its pixels as always. On the Spectrum the hidden colour follows
/// the cell's BRIGHT.
pub fn after_change(rule: &CellRule, background: u8, format_id: &str, kept: Option<CellAttr>, before: &[u8], after: &[u8]) -> CellAttr {
    let Some(old) = kept else { return derive(rule, background, format_id, after) };
    let slots = if rule.background { 3 } else { 2 };
    let mut out = old.0;
    let used = most_used(after, rule.background.then_some(background));
    // The cell's colours as one per key, most used first: the Spectrum's bright and plain black are one colour.
    let mut present: Vec<u8> = Vec::new();
    for (c, _) in used {
        if !present.iter().any(|&m| key(rule, m) == key(rule, c)) {
            present.push(c);
        }
    }
    let mut taken = [false; 3];
    let mut new = Vec::new();
    for &c in &present {
        match (0..slots).find(|&s| !taken[s] && key(rule, out[s]) == key(rule, c) && !(rule.background && out[s] == background)) {
            Some(s) => {
                taken[s] = true;
                out[s] = c;
            }
            None => new.push(c),
        }
    }
    for c in new {
        // The free place whose pixels this colour took most of; the more used of those before if none.
        let took = |s: usize| (0..before.len().min(after.len())).filter(|&i| key(rule, before[i]) == key(rule, old.0[s]) && key(rule, after[i]) == key(rule, c)).count();
        let had = |s: usize| before.iter().filter(|&&b| key(rule, b) == key(rule, old.0[s])).count();
        let Some(s) = (0..slots).filter(|&s| !taken[s]).max_by_key(|&s| (took(s), had(s), std::cmp::Reverse(s))) else {
            // More colours than the cell may have (it wasn't made legal): worked out afresh.
            return derive(rule, background, format_id, after);
        };
        taken[s] = true;
        out[s] = c;
    }
    if !rule.background {
        out[2] = out[1];
    }
    if rule.shared_bright && after.iter().any(|&c| c & 7 != 0) {
        // The colours shown say whether the cell is bright; the hidden one goes with them.
        let bright = if spectrum_bright(after) { 8 } else { 0 };
        for c in &mut out {
            *c = (*c & 7) | bright;
        }
    }
    CellAttr(out)
}

/// The cell's pixels with every bit turned over: INK where PAPER was and PAPER where INK was (in multicolour, the bit
/// pairs 00 and 11, and 01 and 10, change places), the cell's colours left as they are.
pub fn inverted(rule: &CellRule, background: u8, a: CellAttr, cell: &[u8]) -> Vec<u8> {
    let shown = colours(rule, background, a);
    let top = all_set(rule);
    cell.iter().map(|&c| bits_of(rule, background, a, c).map_or(c, |b| shown[usize::from(top - b)])).collect()
}

/// The attributes with INK and PAPER changed round, so that the same pixels are stored with every bit turned over and
/// look the same. None for multicolour, whose background belongs to the whole picture.
pub fn swapped(rule: &CellRule, a: CellAttr) -> Option<CellAttr> {
    (!rule.background).then(|| CellAttr::two(a.ink(), a.paper()))
}

/// A cell's INK and PAPER in colour number order, the lower the PAPER (the Spectrum's bright colours compared as
/// their plain number), returned as (INK, PAPER).
pub fn in_order(rule: &CellRule, ink: u8, paper: u8) -> (u8, u8) {
    if key(rule, paper) > key(rule, ink) { (paper, ink) } else { (ink, paper) }
}

/// The attributes in colour number order: the lower colour the PAPER and the higher the INK; for multicolour the
/// three bit pairs' colours in order. The pixels look the same either way.
pub fn normalised(rule: &CellRule, a: CellAttr) -> CellAttr {
    if rule.background {
        let mut c = a.0;
        c.sort_unstable();
        return CellAttr(c);
    }
    let (ink, paper) = in_order(rule, a.ink(), a.paper());
    CellAttr::two(paper, ink)
}

/// The grey a value of a cell's bits shows as in the bitmap view: set black and clear white, or for multicolour four
/// greys from white (00) to black (11).
pub fn bit_grey(rule: &CellRule, bits: u8) -> u8 {
    if rule.background { 255 - bits.min(3) * 85 } else if bits == 0 { 255 } else { 0 }
}

/// The attributes as kept in a file: four bytes a cell, a 1 when the cell has them and its three colours.
pub fn to_bytes(attrs: &[Option<CellAttr>]) -> Vec<u8> {
    attrs
        .iter()
        .flat_map(|a| match a {
            Some(a) => [1, a.0[0], a.0[1], a.0[2]],
            None => [0; 4],
        })
        .collect()
}

/// The attributes read back from `to_bytes`, if there are `cells` of them.
pub fn from_bytes(bytes: &[u8], cells: usize) -> Option<Vec<Option<CellAttr>>> {
    (bytes.len() == cells * 4).then(|| bytes.as_chunks::<4>().0.iter().map(|c| (c[0] == 1).then_some(CellAttr([c[1], c[2], c[3]]))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::preset;

    fn rule(id: &str) -> CellRule {
        preset(id).unwrap().cells.unwrap()
    }

    #[test]
    fn a_new_colour_takes_the_role_of_the_one_it_replaced() {
        let r = rule("zx-spectrum");
        // PAPER white, INK red; the red pixels become green.
        let mut before = vec![7u8; 64];
        before[..20].fill(2);
        let mut after = before.clone();
        after[..20].fill(4);
        assert_eq!(after_change(&r, 0, "zx-spectrum", Some(CellAttr::two(7, 2)), &before, &after), CellAttr::two(7, 4));
        // The same with red the more used: it stays the INK, though it fills most of the cell.
        let mut before = vec![2u8; 64];
        before[..10].fill(7);
        let mut after = before.clone();
        after[..10].fill(5);
        assert_eq!(after_change(&r, 0, "zx-spectrum", Some(CellAttr::two(7, 2)), &before, &after), CellAttr::two(5, 2), "cyan replaced the white PAPER");
        // A cell never set is worked out as it always was.
        assert_eq!(after_change(&r, 0, "zx-spectrum", None, &before, &after), CellAttr::two(2, 5));
    }

    #[test]
    fn a_cell_painted_all_over_keeps_its_ink_hidden() {
        let r = rule("c64-hires");
        let mut before = vec![6u8; 64];
        before[..8].fill(1);
        let after = vec![2u8; 64];
        // Blue (6) filled most of it, so red takes its place as the PAPER and white stays the INK.
        assert_eq!(after_change(&r, 0, "c64-hires", Some(CellAttr::two(6, 1)), &before, &after), CellAttr::two(2, 1));
    }

    #[test]
    fn the_spectrums_hidden_ink_follows_bright() {
        let r = rule("zx-spectrum");
        let before = vec![7u8; 64];
        let after = vec![15u8; 64];
        assert_eq!(after_change(&r, 0, "zx-spectrum", Some(CellAttr::two(7, 2)), &before, &after), CellAttr::two(15, 10));
    }

    #[test]
    fn inverting_turns_the_bits_over_and_swapping_keeps_the_look() {
        let r = rule("zx-spectrum");
        let a = CellAttr::two(7, 2);
        let mut cell = vec![7u8; 64];
        cell[0] = 2;
        let inv = inverted(&r, 0, a, &cell);
        assert_eq!((inv[0], inv[1]), (7, 2));
        let s = swapped(&r, a).unwrap();
        assert_eq!(s, CellAttr::two(2, 7));
        assert_eq!(bits_of(&r, 0, s, 2), Some(0));
        assert_eq!(bits_of(&r, 0, a, 2), Some(1));
        // Multicolour: 00 and 11 change places, and 01 and 10.
        let m = rule("c64-multicolour");
        let a = CellAttr([3, 4, 5]);
        assert_eq!(inverted(&m, 0, a, &[0, 3, 4, 5]), vec![5, 4, 3, 0]);
        assert!(swapped(&m, a).is_none());
    }

    #[test]
    fn normalising_puts_the_lower_colour_as_paper() {
        let r = rule("zx-spectrum");
        assert_eq!(normalised(&r, CellAttr::two(7, 2)), CellAttr::two(2, 7));
        assert_eq!(normalised(&r, CellAttr::two(9, 6)), CellAttr::two(9, 6), "bright blue is blue, lower than yellow");
        assert_eq!(normalised(&r, CellAttr::two(14, 1)), CellAttr::two(1, 14));
    }

    #[test]
    fn attributes_go_to_bytes_and_back() {
        let attrs = vec![None, Some(CellAttr::two(7, 2)), Some(CellAttr([1, 2, 3]))];
        let bytes = to_bytes(&attrs);
        assert_eq!(from_bytes(&bytes, 3), Some(attrs));
        assert_eq!(from_bytes(&bytes, 4), None);
    }
}
