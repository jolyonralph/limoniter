//! The Motorola MC6847 video display generator, as the Acorn Atom wires it: 32 by 16 characters from its own
//! character set (each byte's bit 6 choosing six-block graphics instead, bit 7 inverse video), and its eight
//! graphics modes, from 64 by 64 in four colours to 256 by 192 in two, with CSS choosing between its two sets of
//! colours.
//!
//! The modes, their sizes and colours, and the semigraphics' layout are Motorola's MC6847 data sheet's; how the
//! Atom feeds it (A/G and GM0 to GM2 from the 8255's port A, CSS from port C, bit 6 to both A/S and INT/EXT, bit 7
//! to INV) is the Atom's technical manual's, checked against MAME's Atom driver. The characters are the
//! SAA5050's drawn for Limoniter (see `bbc_teletext`) where the two sets share a character, as the 6847's are the
//! same five by seven capitals.

pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 240;
/// The 256 by 192 picture's place in the window, with its border round it.
const LEFT: usize = 32;
const TOP: usize = 24;

/// The 6847's colours: green, yellow, blue, red, buff, cyan, magenta, orange; then black, and the dark green and
/// dark orange its text is shown on.
const COLOURS: [[u8; 3]; 11] = [
    [0x30, 0xD2, 0x00],
    [0xC1, 0xE5, 0x00],
    [0x4C, 0x3A, 0xB4],
    [0x9A, 0x32, 0x36],
    [0xBF, 0xC8, 0xAD],
    [0x41, 0xAF, 0x71],
    [0xC8, 0x4E, 0xF0],
    [0xD4, 0x7F, 0x00],
    [0x00, 0x00, 0x00],
    [0x00, 0x40, 0x00],
    [0x40, 0x10, 0x00],
];
const BLACK: usize = 8;
const DARK_GREEN: usize = 9;
const DARK_ORANGE: usize = 10;

/// The three of the 6847's 64 characters the SAA5050 hasn't (it has arrows and fractions where ASCII has
/// brackets): [, \ and ], as rows of five dots.
const BRACKETS: [[u8; 7]; 3] = [[0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110], [0b00000, 0b10000, 0b01000, 0b00100, 0b00010, 0b00001, 0b00000], [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110]];

/// A character's seven rows of five dots, by its 6847 code (0 to 63: @, A to Z, [, \, ], up and left arrows,
/// then space to ?).
pub fn character(code: u8) -> [u8; 7] {
    let code = code & 0x3F;
    let ascii = if code < 0x20 { code + 0x40 } else { code };
    let teletext = match ascii {
        b'[' => return BRACKETS[0],
        b'\\' => return BRACKETS[1],
        b']' => return BRACKETS[2],
        // The SAA5050's arrows are where ASCII's ^ and _ are; its # is &5F, its £ where # is.
        b'^' => 0x5E,
        b'_' => 0x5B,
        b'#' => 0x5F,
        c => c,
    };
    let rows = crate::bbc_teletext::glyph(teletext).unwrap_or([0; 10]);
    std::array::from_fn(|r| rows[r + 1])
}

/// What the 6847 is told to show: the mode lines and CSS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mode {
    pub graphics: bool,
    /// GM2, GM1, GM0 as a number.
    pub gm: u8,
    pub css: bool,
}

impl Mode {
    /// A graphics mode's pixels across, its rows, and whether each pixel is two bits (four colours).
    fn graphics_size(self) -> (usize, usize, bool) {
        match self.gm & 7 {
            0 => (64, 64, true),
            1 => (128, 64, false),
            2 => (128, 64, true),
            3 => (128, 96, false),
            4 => (128, 96, true),
            5 => (128, 192, false),
            6 => (128, 192, true),
            _ => (256, 192, false),
        }
    }

    /// How many bytes of video memory the mode shows.
    #[cfg(test)]
    pub fn bytes(self) -> usize {
        if !self.graphics {
            return 512;
        }
        let (across, rows, four) = self.graphics_size();
        across * rows * if four { 2 } else { 1 } / 8
    }
}

/// Draws a whole frame from video memory (starting at its first byte) into an RGBA picture, `WIDTH` by `HEIGHT`.
pub fn draw(mode: Mode, video: &[u8], picture: &mut Vec<u8>) {
    picture.resize(WIDTH * HEIGHT * 4, 255);
    let rgb = |c: usize| [COLOURS[c][0], COLOURS[c][1], COLOURS[c][2], 255];
    // The border: black round text, the mode's background colour round graphics.
    let border = if !mode.graphics { BLACK } else if mode.css { 4 } else { 0 };
    for pixel in picture.chunks_mut(4) {
        pixel.copy_from_slice(&rgb(border));
    }
    let byte = |at: usize| video.get(at).copied().unwrap_or(0);
    let mut put = |x: usize, y: usize, colour: usize| {
        let at = ((TOP + y) * WIDTH + LEFT + x) * 4;
        picture[at..at + 4].copy_from_slice(&rgb(colour));
    };
    if !mode.graphics {
        let (ink, paper) = if mode.css { (7, DARK_ORANGE) } else { (0, DARK_GREEN) };
        for row in 0..16 {
            for column in 0..32 {
                let code = byte(row * 32 + column);
                for line in 0..12 {
                    for dot in 0..8 {
                        let colour = if code & 0x40 != 0 {
                            // Six-block graphics: bits 5 and 4 the top pair, 3 and 2 the middle, 1 and 0 the
                            // bottom; their colour from bits 6 and 7 and CSS.
                            let block = 5 - ((line / 4) * 2 + dot / 4);
                            let colour = usize::from((code >> 6) & 3) | if mode.css { 4 } else { 0 };
                            if code & (1 << block) != 0 { colour } else { BLACK }
                        } else {
                            let rows = character(code);
                            let lit = (3..10).contains(&line) && (1..6).contains(&dot) && rows[line - 3] & (0x10 >> (dot - 1)) != 0;
                            let lit = lit != (code & 0x80 != 0);
                            if lit { ink } else { paper }
                        };
                        put(column * 8 + dot, row * 12 + line, colour);
                    }
                }
            }
        }
        return;
    }
    let (across, rows, four) = mode.graphics_size();
    let set = if mode.css { 4 } else { 0 };
    let per_byte = if four { 4 } else { 8 };
    let bytes_across = across / per_byte;
    let (pixel_width, pixel_height) = (256 / across, 192 / rows);
    for row in 0..rows {
        for b in 0..bytes_across {
            let value = byte(row * bytes_across + b);
            for p in 0..per_byte {
                let colour = if four {
                    set + usize::from((value >> (6 - p * 2)) & 3)
                } else if value & (0x80 >> p) != 0 {
                    set
                } else {
                    BLACK
                };
                for dy in 0..pixel_height {
                    for dx in 0..pixel_width {
                        put((b * per_byte + p) * pixel_width + dx, row * pixel_height + dy, colour);
                    }
                }
            }
        }
    }
}

/// A frame as the VZ200 and VZ300 wire the 6847 (VTech's VZ300 technical reference manual): its text mode with
/// each byte's bit 7 choosing four-block graphics (bits 4 to 6 their colour, 0 to 3 the blocks, the top left
/// first) and bit 6 inverse video, so that BASIC's capitals are dark on green; or, with A/G set, the 128 by 64
/// four-colour mode its GM lines are wired to. CSS chooses the orange text and the second set of colours.
pub fn draw_vz(graphics: bool, css: bool, video: &[u8], picture: &mut Vec<u8>) {
    if graphics {
        return draw(Mode { graphics: true, gm: 2, css }, video, picture);
    }
    picture.resize(WIDTH * HEIGHT * 4, 255);
    let rgb = |c: usize| [COLOURS[c][0], COLOURS[c][1], COLOURS[c][2], 255];
    for pixel in picture.chunks_mut(4) {
        pixel.copy_from_slice(&rgb(BLACK));
    }
    let (ink, paper) = if css { (7, DARK_ORANGE) } else { (0, DARK_GREEN) };
    for row in 0..16 {
        for column in 0..32 {
            let code = video.get(row * 32 + column).copied().unwrap_or(0x20);
            for line in 0..12 {
                for dot in 0..8 {
                    let colour = if code & 0x80 != 0 {
                        let block = 3 - ((line / 6) * 2 + dot / 4);
                        if code & (1 << block) != 0 { usize::from((code >> 4) & 7) } else { BLACK }
                    } else {
                        let rows = character(code);
                        let lit = (3..10).contains(&line) && (1..6).contains(&dot) && rows[line - 3] & (0x10 >> (dot - 1)) != 0;
                        if lit != (code & 0x40 != 0) { ink } else { paper }
                    };
                    let at = ((TOP + row * 12 + line) * WIDTH + LEFT + column * 8 + dot) * 4;
                    picture[at..at + 4].copy_from_slice(&rgb(colour));
                }
            }
        }
    }
}

/// A character on the VZ's screen as text: its 6847 character, or a space for block graphics.
#[cfg(test)]
pub fn vz_char(code: u8) -> char {
    if code & 0x80 != 0 {
        return ' ';
    }
    let code = code & 0x3F;
    char::from(if code < 0x20 { code + 0x40 } else { code })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_character_set_is_the_6847s_order() {
        // @ is code 0, A is 1, a space is &20, 0 is &30.
        assert_eq!(character(0x20), [0; 7]);
        assert_eq!(character(0x01)[0], 0b00100, "A's apex");
        assert_eq!(character(0x00), character(0x40), "only six bits count");
        assert_ne!(character(0x1B), [0; 7], "[ is drawn");
        assert_ne!(character(0x23), character(0x20), "# is drawn");
    }

    #[test]
    fn text_is_drawn_green_on_dark_green_and_inverse_the_other_way() {
        let mut video = vec![0x20u8; 512];
        video[0] = 0x01;
        video[1] = 0x81;
        let mut picture = Vec::new();
        draw(Mode::default(), &video, &mut picture);
        let at = |x: usize, y: usize| picture[((TOP + y) * WIDTH + LEFT + x) * 4..][..3].to_vec();
        assert_eq!(at(3, 3), COLOURS[0].to_vec(), "A's apex lit");
        assert_eq!(at(0, 0), COLOURS[DARK_GREEN].to_vec(), "paper");
        assert_eq!(at(8, 0), COLOURS[0].to_vec(), "inverse: the paper lit");
        assert_eq!(picture[..3].to_vec(), COLOURS[BLACK].to_vec(), "a black border");
    }

    #[test]
    fn graphics_modes_take_their_bytes_and_colours() {
        assert_eq!(Mode { graphics: true, gm: 7, css: false }.bytes(), 6144);
        assert_eq!(Mode { graphics: true, gm: 0, css: false }.bytes(), 1024);
        assert_eq!(Mode::default().bytes(), 512);
        // 256 by 192 in two colours: the first byte's top bit lights the first pixel.
        let mut video = vec![0u8; 6144];
        video[0] = 0x80;
        let mut picture = Vec::new();
        draw(Mode { graphics: true, gm: 7, css: false }, &video, &mut picture);
        let at = |x: usize, y: usize| picture[((TOP + y) * WIDTH + LEFT + x) * 4..][..3].to_vec();
        assert_eq!(at(0, 0), COLOURS[0].to_vec());
        assert_eq!(at(1, 0), COLOURS[BLACK].to_vec());
        // 64 by 64 in four colours: each pixel four wide and three high, colour 3 red.
        video[0] = 0xC0;
        draw(Mode { graphics: true, gm: 0, css: false }, &video, &mut picture);
        let at = |x: usize, y: usize| picture[((TOP + y) * WIDTH + LEFT + x) * 4..][..3].to_vec();
        assert_eq!((at(3, 2), at(4, 0)), (COLOURS[3].to_vec(), COLOURS[0].to_vec()));
    }

    #[test]
    fn the_vz_wiring_draws_inverse_from_bit_6_and_four_blocks_from_bit_7() {
        let mut video = vec![0x60u8; 512];
        video[0] = 0x41;
        video[1] = 0x01;
        video[2] = 0x80 | 0x30 | 0b1000;
        let mut picture = Vec::new();
        draw_vz(false, false, &video, &mut picture);
        let at = |x: usize, y: usize| picture[((TOP + y) * WIDTH + LEFT + x) * 4..][..3].to_vec();
        assert_eq!(at(0, 0), COLOURS[0].to_vec(), "a space with bit 6 set is green");
        assert_eq!(at(3, 3), COLOURS[DARK_GREEN].to_vec(), "A's apex dark on it");
        assert_eq!(at(8, 0), COLOURS[DARK_GREEN].to_vec(), "without bit 6, the other way about");
        assert_eq!(at(11, 3), COLOURS[0].to_vec());
        assert_eq!(at(16, 0), COLOURS[3].to_vec(), "the top-left block, red");
        assert_eq!(at(23, 11), COLOURS[BLACK].to_vec(), "the others off");
        assert_eq!((vz_char(0x41), vz_char(0x01), vz_char(0x31), vz_char(0x8F)), ('A', 'A', '1', ' '));
        draw_vz(true, true, &[0b1110_0100; 2048], &mut picture);
        assert_eq!(picture[((TOP) * WIDTH + LEFT) * 4..][..3].to_vec(), COLOURS[7].to_vec(), "128 by 64 in the second set");
    }
}
