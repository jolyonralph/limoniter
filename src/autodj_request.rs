//! Replay requests: a track that has already played, asked for again from the Auto DJ tab, goes into what's still to
//! come where it fits best, and never last. A request is for this run only: it lives in LimAmp's memory and the
//! player's order, never in the playlist, a DJ set or the settings, and it goes once it has played.

/// A track to play again: its file, the file it plays after, and whether it has started playing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub file: String,
    pub after: String,
    pub started: bool,
}

/// The place a track fits best among what's still to come: the index `j` of the track it should follow, from the one
/// playing (`playing`) to the one before last, so that it never ends the list. Each place costs what putting the
/// track between `files[j]` and `files[j + 1]` adds to how badly the mix flows (`cost(a, b)`, lower is better, None
/// when it isn't known), and the cheapest wins, the sooner of two the same. Places after a track in `taken` (one that
/// already has a request after it) are passed over. None when there's no place (the track playing is the last).
pub fn best_place(files: &[String], playing: usize, file: &str, taken: &[String], cost: &dyn Fn(&str, &str) -> Option<f64>) -> Option<usize> {
    let last = files.len().checked_sub(1)?;
    let places: Vec<usize> = (playing..last).filter(|&j| !taken.contains(&files[j]) && files[j] != file && files[j + 1] != file).collect();
    let added = |j: usize| -> Option<f64> {
        let (a, b) = (files[j].as_str(), files[j + 1].as_str());
        Some(cost(a, file)? + cost(file, b)? - cost(a, b)?)
    };
    let mut best: Option<(usize, f64)> = None;
    for &j in &places {
        if let Some(c) = added(j).filter(|c| c.is_finite())
            && best.is_none_or(|(_, b)| c < b - 1e-9)
        {
            best = Some((j, c));
        }
    }
    // Nothing scored (not analysed yet): the soonest place.
    best.map(|(j, _)| j).or_else(|| places.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    /// Costs from a table of pairs; anything not in it costs 1.
    fn table(pairs: &'static [(&'static str, &'static str, f64)]) -> impl Fn(&str, &str) -> Option<f64> {
        move |a: &str, b: &str| Some(pairs.iter().find(|(x, y, _)| *x == a && *y == b).map_or(1.0, |p| p.2))
    }

    #[test]
    fn a_request_goes_where_it_adds_least_to_the_mix_and_never_last() {
        // A, B played; C playing; D, E, F to come. R (played earlier) fits best between E and F.
        let files = list(&["A", "R", "B", "C", "D", "E", "F"]);
        let cost = table(&[("E", "R", 0.1), ("R", "F", 0.1)]);
        assert_eq!(best_place(&files, 3, "R", &[], &cost), Some(5), "after E, before F");
        // Where it would fit best is after the last track: it goes in the best place before the end instead.
        let cost = table(&[("F", "R", 0.0), ("D", "R", 0.2), ("R", "E", 0.2)]);
        assert_eq!(best_place(&files, 3, "R", &[], &cost), Some(4), "after D, never after F");
    }

    #[test]
    fn the_sooner_of_two_places_alike_and_a_place_already_asked_for_is_passed_over() {
        let files = list(&["R", "A", "B", "C", "D"]);
        let cost = table(&[]);
        assert_eq!(best_place(&files, 1, "R", &[], &cost), Some(1), "all alike: straight after the track playing");
        assert_eq!(best_place(&files, 1, "R", &list(&["A"]), &cost), Some(2), "A already has a request after it");
    }

    #[test]
    fn with_nothing_left_after_the_track_playing_there_is_no_place() {
        let files = list(&["R", "A", "B"]);
        assert_eq!(best_place(&files, 2, "R", &[], &table(&[])), None);
        assert_eq!(best_place(&[], 0, "R", &[], &table(&[])), None);
    }

    #[test]
    fn without_scores_the_soonest_place_is_taken() {
        let files = list(&["R", "A", "B", "C"]);
        assert_eq!(best_place(&files, 1, "R", &[], &|_: &str, _: &str| None), Some(1));
    }
}
