use super::*;

/// Prints the colours found in each picture, for writing the table above. Run by hand:
/// `cargo test --release --offline print_example_colours -- --ignored --nocapture`.
#[test]
#[ignore = "a tool for writing the table of examples"]
fn print_example_colours() {
    for name in ["aurora", "blue-marble", "earthrise", "great-wave", "wheat-field"] {
        let image = crate::quantise::read_jpeg(picture_bytes(name).unwrap()).unwrap();
        let image = crate::backdrop::limited(&image, 512);
        let found = crate::picture_theme::find_colours(&image);
        println!("{name}: {found:?}");
        for light in [false, true] {
            let m = crate::picture_theme::make_colours(&found, light, Default::default());
            let c = [m.back, m.window, m.text, m.accent, m.words.comment, m.words.string, m.words.keyword, m.words.number, m.words.function, m.words.kind, m.words.constant];
            println!("  light={light} {c:?}");
        }
    }
}
