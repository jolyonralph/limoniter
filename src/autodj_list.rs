//! Moving a song of the mix by dragging its line to another place, worked out with nothing drawn: which place the
//! pointer is at, where the song ends up, and whether the rules the person has set (the start and end of the mix,
//! kept places, groups) allow it. `autodj_list_host` draws the list and does what is asked.

use crate::autodj_rules::Rules;

/// The gap between songs the pointer is nearest to, as a number from 0 (above the first song) to the number of songs
/// (below the last): `middles` are the vertical middles of the songs' lines, top to bottom.
pub fn slot_at(middles: &[f32], y: f32) -> usize {
    middles.iter().take_while(|m| **m < y).count()
}

/// Where a song lands in the list when it is taken out of place `from` and put in the gap `slot`.
pub fn lands_at(from: usize, slot: usize) -> usize {
    if slot > from { slot - 1 } else { slot }
}

/// Why the song at `from` can't be moved to `to` (its place in the new order), or None when it can. The rules are the
/// ones a Move suggestion keeps: a song that is tied down isn't moved, and none is shifted along by the move.
pub fn refused(rules: &Rules, order: &[String], from: usize, to: usize) -> Option<String> {
    if from >= order.len() || to >= order.len() || from == to {
        return None;
    }
    let locked = crate::autodj_swap::locked(rules, order);
    if locked[from] {
        return Some(crate::i18n::tr("This song is tied down (it starts or ends the mix, or is kept in its place or with others), so it isn't moved. Let it go first.").to_string());
    }
    if (from.min(to)..=from.max(to)).any(|k| k != from && locked[k]) {
        return Some(crate::i18n::tr("Moving it there would shift a song that is tied down. Let that one go first.").to_string());
    }
    None
}

/// The order with the song at `from` taken out and put at `to` (for the tests: the host moves it with `autodj_move_do`).
#[cfg(test)]
pub fn reordered(order: &[String], from: usize, to: usize) -> Vec<String> {
    let mut out = order.to_vec();
    if from < out.len() {
        let x = out.remove(from);
        out.insert(to.min(out.len()), x);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autodj_pairs::Ends;
    use crate::autodj_rules::Wishes;

    fn names(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("/music/{i}.flac")).collect()
    }

    #[test]
    fn the_gap_nearest_the_pointer_and_where_the_song_lands() {
        let middles = [10.0, 40.0, 70.0, 100.0];
        assert_eq!(slot_at(&middles, 0.0), 0);
        assert_eq!(slot_at(&middles, 25.0), 1);
        assert_eq!(slot_at(&middles, 85.0), 3);
        assert_eq!(slot_at(&middles, 500.0), 4);
        // Taken out of 1 and put in the gap after 2 (slot 3), it is third; in the gap before 0, first.
        assert_eq!(lands_at(1, 3), 2);
        assert_eq!(lands_at(1, 0), 0);
        // The gaps either side of a song are where it already is.
        assert_eq!((lands_at(2, 2), lands_at(2, 3)), (2, 2));
    }

    #[test]
    fn a_song_tied_down_isnt_moved_and_none_is_shifted() {
        let order = names(6);
        let none = Rules { ends: Ends::default(), wishes: Wishes::default(), frozen: 0 };
        assert_eq!(refused(&none, &order, 1, 4), None);
        assert_eq!(refused(&none, &order, 2, 2), None);
        let ends = Ends { start: Some(order[0].clone()), end: Some(order[5].clone()) };
        let rules = Rules { ends, wishes: Wishes::default(), frozen: 0 };
        assert!(refused(&rules, &order, 0, 3).is_some(), "the start of the mix stays");
        assert!(refused(&rules, &order, 5, 2).is_some(), "so does its end");
        assert_eq!(refused(&rules, &order, 1, 4), None, "the ones between are free");
        assert!(refused(&rules, &order, 2, 0).is_some(), "taking one to the start shifts the start along");
        assert!(refused(&rules, &order, 3, 5).is_some(), "and to the end shifts the end");
        let wishes = Wishes { pins: vec![(order[3].clone(), 3)], ..Wishes::default() };
        let rules = Rules { ends: Ends::default(), wishes, frozen: 0 };
        assert!(refused(&rules, &order, 1, 4).is_some(), "a kept place in the way");
        assert_eq!(refused(&rules, &order, 4, 5), None);
    }

    #[test]
    fn the_new_order_has_the_song_where_it_was_put() {
        let order = names(4);
        let after = reordered(&order, 0, 2);
        assert_eq!(after, vec![order[1].clone(), order[2].clone(), order[0].clone(), order[3].clone()]);
        assert_eq!(reordered(&order, 3, 0)[0], order[3]);
        assert_eq!(reordered(&order, 9, 0), order);
    }
}
