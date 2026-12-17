use super::*;
use crate::autodj_order::Camelot;
use crate::autodj_pairs::Ends;

fn files(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("/music/swap-{i}.mp3")).collect()
}

fn calm() -> Traits {
    Traits { tempo: Some(120.0), key: Camelot::parse("8A"), energy: Some(-12.0) }
}

/// The odd one out: another tempo, a key that clashes, much louder.
fn odd() -> Traits {
    Traits { tempo: Some(170.0), key: Camelot::parse("2B"), energy: Some(-6.0) }
}

fn scores_of(order: &[String], traits: &[Traits]) -> Scores {
    Scores::from_traits(order, traits)
}

#[test]
fn a_swap_that_takes_the_odd_track_out_of_the_middle_is_green_and_one_that_brings_it_in_is_red() {
    // a0 is the start; the odd track sits at 1, wedged between two calm ones.
    let f = files(5);
    let traits = [calm(), odd(), calm(), calm(), calm()];
    let scores = scores_of(&f, &traits);
    let tints = tints(&scores, &f, 1, &Rules::default());
    assert_eq!(tints[1].kind, Kind::Chosen);
    // Swapping it with the last track leaves it at the end, where it spoils one transition instead of two.
    assert_eq!(tints[4].kind, Kind::Swap);
    assert!(tints[4].delta < -EASY, "{:?}", tints[4]);
    assert_eq!(tints[4].heat, 0.0);
    // Swapping with the first (calm) track puts it at the start, which it can't be, but the damage is a mark away.
    // Swapping with calm neighbours changes nothing worth the name: green too.
    assert!(tints[2].delta < 0.3, "{:?}", tints[2]);
    // Now the odd track is at the end and a calm one is chosen: swapping it into the middle is the worst there is.
    let g = files(5);
    let traits = [calm(), calm(), calm(), calm(), odd()];
    let scores = scores_of(&g, &traits);
    let tints = tints_for(&scores, &g, 2);
    assert!(tints[4].delta > 0.5 && tints[4].heat > 0.3, "{:?}", tints[4]);
    assert!(tints[3].delta.abs() < 1e-9 && tints[3].heat == 0.0, "calm for calm changes nothing: {:?}", tints[3]);
    assert!(tints[4].heat > tints[3].heat);
    assert_ne!(tints[4].colour(), tints[3].colour());
    // A hard swap says so with a mark as well as red, an easy one with another.
    assert_ne!(tints[4].mark(), tints[3].mark());
}

fn tints_for(scores: &Scores, order: &[String], chosen: usize) -> Vec<Tint> {
    tints(scores, order, chosen, &Rules::default())
}

#[test]
fn neighbours_are_handled_and_the_hardest_swap_is_red() {
    // Next-door tracks share a transition: swapping the odd track with its neighbour is judged on three, not four.
    let f = files(6);
    let traits = [calm(), calm(), odd(), calm(), calm(), calm()];
    let scores = scores_of(&f, &traits);
    let t = tints_for(&scores, &f, 2);
    let at = |i: usize| scores.index(&f[i]).unwrap();
    let cost = |a: usize, b: usize| scores.cost(at(a), at(b));
    let by_hand = |i: usize, j: usize| {
        let mut o: Vec<usize> = (0..6).collect();
        let before: f64 = o.windows(2).map(|w| cost(w[0], w[1])).sum();
        o.swap(i, j);
        let after: f64 = o.windows(2).map(|w| cost(w[0], w[1])).sum();
        after - before
    };
    for i in [0, 1, 3, 4, 5] {
        assert!((t[i].delta - by_hand(2, i)).abs() < 1e-6, "swap with {i}: {} against {}", t[i].delta, by_hand(2, i));
    }
    // Putting a calm track where the odd one is, and the odd one in the calm run, goes from two bad transitions to
    // two bad ones: no worse. Moving it next to the end of the list takes one of its two bad edges away: better.
    assert!(t[5].delta < t[1].delta + 1e-9);
}

#[test]
fn the_start_and_end_tracks_are_not_offered_unless_one_of_them_is_the_chosen_track() {
    let f = files(5);
    let traits = [calm(), calm(), odd(), calm(), calm()];
    let scores = scores_of(&f, &traits);
    let ends = Rules { ends: Ends { start: Some(f[0].clone()), end: Some(f[4].clone()) }, ..Rules::default() };
    let t = tints(&scores, &f, 2, &ends);
    assert_eq!((t[0].kind, t[4].kind), (Kind::Fixed, Kind::Fixed));
    assert!(!t[0].offered() && !t[4].offered() && t[0].colour().is_none());
    assert_eq!((t[1].kind, t[3].kind), (Kind::Swap, Kind::Swap));
    // With the start chosen, the others are offered, the end too.
    let t = tints(&scores, &f, 0, &ends);
    assert_eq!(t[0].kind, Kind::Chosen);
    assert!(t[1..].iter().all(|x| x.kind == Kind::Swap), "{t:?}");
    // The Fixed and Chosen say so in words, and a click on them does nothing.
    let show = SwapShow { order: f.clone(), chosen: 2, tints: tints(&scores, &f, 2, &ends), scores: std::sync::Arc::new(scores_of(&f, &traits)), mode: Mode::Swap };
    assert!(show.click(0).is_none() && show.click(2).is_none());
    assert_eq!(show.click(1), Some((f[2].clone(), f[1].clone())));
    assert!(show.words(0).contains("kept in its place"));
}

#[test]
fn tracks_that_could_not_be_analysed_are_neutral_not_green_or_red() {
    let f = files(4);
    let traits = [calm(), calm(), Traits::default(), calm()];
    let scores = scores_of(&f, &traits);
    let t = tints_for(&scores, &f, 1);
    assert_eq!(t[2].kind, Kind::Unknown);
    assert!(t[2].colour().is_none() && t[2].mark().is_empty() && t[2].offered());
    assert_eq!(t[3].kind, Kind::Swap);
    // A chosen track with nothing known makes every other neutral.
    let t = tints_for(&scores, &f, 2);
    assert!(t.iter().enumerate().all(|(i, x)| if i == 2 { x.kind == Kind::Chosen } else { x.kind == Kind::Unknown }), "{t:?}");
    // A playlist the scores don't know (changed since) is all neutral.
    let other = files(4).iter().map(|f| f.replace("swap", "other")).collect::<Vec<_>>();
    assert!(tints_for(&scores, &other, 1).iter().all(|x| x.kind == Kind::Unknown));
}

#[test]
fn hovering_says_in_words_what_the_swap_would_do() {
    let f = files(5);
    let traits = [calm(), calm(), calm(), calm(), odd()];
    let scores = std::sync::Arc::new(scores_of(&f, &traits));
    let show = SwapShow { order: f.clone(), chosen: 1, tints: tints(&scores, &f, 1, &Rules::default()), scores: scores.clone(), mode: Mode::Swap };
    let hard = show.words(4);
    assert!(hard.contains("much worse") && hard.contains("keys clash: 8A into 2B") && hard.contains("(+"), "{hard}");
    let easy = show.words(2);
    assert!(easy.contains("as well or better") && easy.contains("into 8A from 8A") && easy.contains("smooth"), "{easy}");
    assert!(show.words(1).contains("is suggested for"));
}
