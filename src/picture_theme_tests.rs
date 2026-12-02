use super::*;

fn flat(width: usize, height: usize, mut paint: impl FnMut(usize, usize) -> [u8; 3]) -> Image {
    let mut rgba = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let [r, g, b] = paint(x, y);
            rgba.extend([r, g, b, 255]);
        }
    }
    Image { width, height, rgba }
}

fn noise(seed: u64, size: usize) -> Image {
    let mut state = seed | 1;
    flat(size, size, |_, _| {
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        };
        [next(), next(), next()]
    })
}

#[test]
fn a_two_colour_picture_gives_those_two_colours() {
    let image = flat(64, 64, |x, _| if x < 40 { [10, 30, 90] } else { [240, 200, 60] });
    let found = find_colours(&image);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!((found[0].share - 40.0 / 64.0).abs() < 0.05);
    assert!(found[0].rgb[2] > found[0].rgb[0], "the big one is the blue");
}

#[test]
fn a_gradient_gives_colours_from_dark_to_light() {
    let image = flat(128, 32, |x, _| [(x * 2) as u8; 3]);
    let found = find_colours(&image);
    assert!(found.len() >= 4);
    let lightest = found.iter().map(|s| s.rgb[0]).max().unwrap();
    let darkest = found.iter().map(|s| s.rgb[0]).min().unwrap();
    assert!(lightest > 200 && darkest < 50, "{found:?}");
}

#[test]
fn the_accent_comes_from_the_vivid_patch_in_a_grey_picture() {
    let image = flat(100, 100, |x, y| if x > 85 && y > 85 { [230, 40, 30] } else if x < 50 { [90, 90, 92] } else { [120, 120, 118] });
    let found = find_colours(&image);
    let accent = &found[default_accent(&found)];
    assert!(accent.rgb[0] > 180 && accent.rgb[1] < 90, "{accent:?} from {found:?}");
    let made = make_colours(&found, false, Choice::default());
    assert!(made.accent[0] > made.accent[2], "a red accent, {:?}", made.accent);
}

#[test]
fn background_and_accent_can_be_chosen_by_the_person() {
    let image = flat(64, 64, |x, _| if x < 32 { [200, 30, 30] } else { [30, 30, 200] });
    let found = find_colours(&image);
    let red = found.iter().position(|s| s.rgb[0] > s.rgb[2]).unwrap();
    let blue = 1 - red;
    let made = make_colours(&found, false, Choice { accent: Some(red), background: Some(blue), shuffle: 0 });
    assert!(made.accent[0] > made.accent[2]);
    assert!(made.back[2] >= made.back[0], "the background takes the blue's hue: {:?}", made.back);
}

#[test]
fn text_and_syntax_colours_are_readable_for_many_pictures() {
    for seed in 1..60u64 {
        let image = match seed % 4 {
            0 => noise(seed * 7919, 48),
            1 => flat(40, 40, |x, y| [(x * 6) as u8, (y * 6) as u8, (seed * 4) as u8]),
            2 => flat(40, 40, |_, _| [(seed * 4) as u8; 3]),
            _ => flat(40, 40, |x, _| if x < 20 { [255, 255, 255] } else { [(seed * 3) as u8, 0, 20] }),
        };
        let found = find_colours(&image);
        for light in [false, true] {
            for shuffle in 0..3 {
                let made = make_colours(&found, light, Choice { shuffle, ..Choice::default() });
                assert!(contrast(made.text, made.back) >= 7.0, "seed {seed} light {light}: text {:?} on {:?}", made.text, made.back);
                assert!(contrast(made.text, made.window) >= 7.0, "seed {seed}: text on the window {:?}", made.window);
                for word in made.words.all() {
                    assert!(contrast(word, made.back) >= 4.5, "seed {seed} light {light} shuffle {shuffle}: {word:?} on {:?}", made.back);
                }
                assert!(luminance(made.back) < 0.2 || light, "dark backgrounds are dark");
                assert!(luminance(made.back) > 0.6 || !light, "light backgrounds are light");
            }
        }
    }
}

#[test]
fn syntax_colours_are_kept_apart_in_hue_and_comments_are_dimmer() {
    let image = flat(64, 64, |x, _| [(x * 4) as u8, 80, 200 - (x * 3) as u8]);
    let found = find_colours(&image);
    for light in [false, true] {
        let made = make_colours(&found, light, Choice::default());
        let w = &made.words;
        let hues: Vec<f32> = [w.string, w.keyword, w.number, w.function, w.kind, w.constant].iter().map(|c| lch(*c)[2]).collect();
        for i in 0..hues.len() {
            for j in i + 1..hues.len() {
                assert!(hue_gap(hues[i], hues[j]) >= 15.0, "{i} and {j} are {} degrees apart in {:?}", hue_gap(hues[i], hues[j]), made.words);
            }
        }
        assert!(hue_gap(lch(w.keyword)[2], lch(w.string)[2]) >= 60.0, "keywords and strings are far apart");
        assert!(contrast(w.comment, made.back) < contrast(made.text, made.back), "comments are dimmer than the text");
    }
}

#[test]
fn shuffling_gives_another_arrangement() {
    let image = flat(64, 64, |x, y| [(x * 4) as u8, (y * 4) as u8, 120]);
    let found = find_colours(&image);
    let first = make_colours(&found, false, Choice::default());
    let other = make_colours(&found, false, Choice { shuffle: 1, ..Choice::default() });
    assert_ne!(first.words, other.words);
    assert_eq!(first.back, other.back);
}

#[test]
fn a_made_theme_carries_its_syntax_colours_in_its_name() {
    let found = find_colours(&noise(5, 32));
    let made = make_colours(&found, false, Choice::default());
    let (window, document) = themes_from("Noise", &made);
    assert_eq!(window.name, "Noise");
    assert_eq!(document.editor_text, Color32::from_rgb(made.text[0], made.text[1], made.text[2]));
    let scheme = scheme_from_name(&document.syntax).expect("a scheme");
    assert_eq!(scheme.scopes.len(), 14);
    assert!(scheme_from_name("Nord").is_none());
    let back = DocumentTheme::from_text(&document.to_text()).unwrap();
    assert_eq!(back, document);
}

#[test]
fn names_come_from_the_file() {
    assert_eq!(name_from_file("/pictures/sunset_over-sea.jpg"), "Sunset over sea");
    assert_eq!(name_from_file("a.png"), "A");
}

#[test]
fn the_closest_window_theme_is_the_same_kind_and_nearest_in_colour() {
    let made = theme::window_from("made", false, Color32::from_rgb(20, 30, 60), Color32::from_rgb(220, 220, 230), Color32::from_rgb(80, 140, 255));
    let navy = theme::window_from("navy", false, Color32::from_rgb(25, 32, 70), Color32::from_rgb(210, 215, 225), Color32::from_rgb(90, 150, 240));
    let brown = theme::window_from("brown", false, Color32::from_rgb(60, 40, 20), Color32::from_rgb(230, 220, 200), Color32::from_rgb(240, 160, 60));
    let pale = theme::window_from("pale", true, Color32::from_rgb(22, 30, 62), Color32::from_rgb(220, 220, 230), Color32::from_rgb(80, 140, 255));
    assert_eq!(nearest_window(&made, [&brown, &pale, &navy]).map(|t| t.name.as_str()), Some("navy"));
    assert_eq!(nearest_window(&made, [&brown, &pale]).map(|t| t.name.as_str()), Some("brown"), "a dark one before a light one, however close");
    assert_eq!(nearest_window(&made, [&pale]).map(|t| t.name.as_str()), Some("pale"), "a light one if there's nothing else");
    assert!(nearest_window(&made, []).is_none());
}
