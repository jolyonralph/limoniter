use super::*;

#[test]
fn a_screen_goes_to_a_scr_and_back() {
    let mut screen = Screen::default();
    screen.pixels[0] = true;
    screen.pixels[8 * 256 + 1] = true;
    screen.pixels[191 * 256 + 255] = true;
    screen.attributes[0] = 0x47;
    let scr = screen.to_scr();
    assert_eq!(scr.len(), 6912);
    assert_eq!(scr[0], 0x80, "the top left pixel");
    assert_eq!(scr[0x20], 0x40, "pixel row 8 is the second character row's first: 32 bytes on");
    assert_eq!(scr[6143], 0x01, "the bottom right");
    assert_eq!(scr[6144], 0x47);
    assert_eq!(Screen::from_scr(&scr), Some(screen.clone()));
    // As the built-in Spectrum's screen code reads it, the same picture.
    let picture = crate::pictures::decode(crate::pictures::Format::SpectrumScreen, &scr).unwrap();
    assert_eq!(picture.width, 256);
    assert_eq!(row_offset(1), 256);
    assert_eq!(row_offset(64), 2048);
}

#[test]
fn a_picture_is_brought_in_two_colours_a_cell() {
    // Left half red, right half blue, with a white line through the middle of the screen's height.
    let (w, h) = (512, 384);
    let rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let (x, y) = (i % w, i / w);
            if y == 192 || y == 193 { [255, 255, 255, 255] } else if x < 256 { [215, 0, 0, 255] } else { [0, 0, 215, 255] }
        })
        .collect();
    let screen = Screen::from_image(&crate::quantise::Image { width: w, height: h, rgba });
    let colours = |a: u8| [a & 7, (a >> 3) & 7];
    assert!(colours(screen.attributes[0]).contains(&2), "red on the left");
    assert!(colours(screen.attributes[31]).contains(&1), "blue on the right");
    let a = screen.attributes[12 * 32];
    assert!(colours(a).contains(&7), "white in the cells the line goes through: {a:02X}");
}

#[test]
fn the_roms_letters_are_the_spectrums() {
    assert_eq!(glyph('A'), [0x00, 0x3C, 0x42, 0x42, 0x7E, 0x42, 0x42, 0x00]);
    assert_eq!(glyph('£'), [0x00, 0x1C, 0x22, 0x78, 0x20, 0x20, 0x7E, 0x00]);
    assert_eq!(glyph('\u{263A}'), glyph('?'));
}

#[test]
fn a_circles_edge_is_its_radius_from_the_centre() {
    let points = ellipse_points((100, 100), 30, 30);
    assert!(points.iter().all(|&(x, y)| (f64::from((x - 100).pow(2) + (y - 100).pow(2)).sqrt() - 30.0).abs() < 1.0));
    assert!(points.contains(&(130, 100)) && points.contains(&(100, 70)));
    let line = line_points((0, 0), (3, 1));
    assert_eq!((line.len(), line[0], line[3]), (4, (0, 0), (3, 1)));
}
