//! The Mullard SAA5050 teletext character generator, as the BBC Micro's mode 7 uses it: level 1 teletext's spacing
//! attributes (colours, graphics, flash, double height, conceal, hold, separated mosaics and backgrounds), the
//! English character set, and the character rounding that smooths diagonals by adding half dots between one
//! field's lines and the other's.
//!
//! The attributes and their set-at and set-after rules are the SAA5050's data sheet's (Mullard, 1982) and ETS 300
//! 706's level 1; the rounding is the data sheet's description (a half dot filled in where a dot meets its
//! diagonal neighbour on the next row and the two dots between are clear). The characters were drawn for
//! Limoniter on the chip's 5 by 9 matrix after the data sheet's character set; they're not a dump of its ROM.

/// The English set's characters from &20 to &7F, a row of five dots at a time from the top (`#` lit), rows
/// separated by `/`, missing rows blank. The capitals are seven rows high; descenders take two more.
const GLYPHS: [&str; 96] = [
    "",                                                         // space
    "..#../..#../..#../..#../..#../...../..#..",                // !
    ".#.#./.#.#./.#.#.",                                        // "
    "...##/..#../..#../.###./..#../..#../#####",                // £
    ".###./#.#.#/#.#../.###./..#.#/#.#.#/.###.",                // $
    "##.../##..#/...#./..#../.#.../#..##/...##",                // %
    ".#.../#.#../#.#../.#.../#.#.#/#..#./.##.#",                // &
    "..#../..#../..#..",                                        // '
    "...#./..#../.#.../.#.../.#.../..#../...#.",                // (
    ".#.../..#../...#./...#./...#./..#../.#...",                // )
    "..#../#.#.#/.###./..#../.###./#.#.#/..#..",                // *
    "...../..#../..#../#####/..#../..#..",                      // +
    "...../...../...../...../...../..#../..#../.#...",          // ,
    "...../...../...../.###.",                                  // -
    "...../...../...../...../...../...../..#..",                // .
    "...../....#/...#./..#../.#.../#....",                      // /
    "..#../.#.#./#...#/#...#/#...#/.#.#./..#..",                // 0
    "..#../.##../..#../..#../..#../..#../.###.",                // 1
    ".###./#...#/....#/..##./.#.../#..../#####",                // 2
    "#####/....#/...#./..##./....#/#...#/.###.",                // 3
    "...#./..##./.#.#./#..#./#####/...#./...#.",                // 4
    "#####/#..../####./....#/....#/#...#/.###.",                // 5
    "..##./.#.../#..../####./#...#/#...#/.###.",                // 6
    "#####/....#/...#./..#../.#.../.#.../.#...",                // 7
    ".###./#...#/#...#/.###./#...#/#...#/.###.",                // 8
    ".###./#...#/#...#/.####/....#/...#./.##..",                // 9
    "...../...../..#../...../...../..#..",                      // :
    "...../...../..#../...../...../..#../..#../.#...",          // ;
    "...#./..#../.#.../#..../.#.../..#../...#.",                // <
    "...../...../#####/...../#####",                            // =
    ".#.../..#../...#./....#/...#./..#../.#...",                // >
    ".###./#...#/...#./..#../..#../...../..#..",                // ?
    ".###./#...#/#.###/#.#.#/#.###/#..../.###.",                // @
    "..#../.#.#./#...#/#...#/#####/#...#/#...#",                // A
    "####./#...#/#...#/####./#...#/#...#/####.",                // B
    ".###./#...#/#..../#..../#..../#...#/.###.",                // C
    "####./#...#/#...#/#...#/#...#/#...#/####.",                // D
    "#####/#..../#..../####./#..../#..../#####",                // E
    "#####/#..../#..../####./#..../#..../#....",                // F
    ".###./#...#/#..../#..../#..##/#...#/.####",                // G
    "#...#/#...#/#...#/#####/#...#/#...#/#...#",                // H
    ".###./..#../..#../..#../..#../..#../.###.",                // I
    "....#/....#/....#/....#/....#/#...#/.###.",                // J
    "#...#/#..#./#.#../##.../#.#../#..#./#...#",                // K
    "#..../#..../#..../#..../#..../#..../#####",                // L
    "#...#/##.##/#.#.#/#.#.#/#...#/#...#/#...#",                // M
    "#...#/#...#/##..#/#.#.#/#..##/#...#/#...#",                // N
    ".###./#...#/#...#/#...#/#...#/#...#/.###.",                // O
    "####./#...#/#...#/####./#..../#..../#....",                // P
    ".###./#...#/#...#/#...#/#.#.#/#..#./.##.#",                // Q
    "####./#...#/#...#/####./#.#../#..#./#...#",                // R
    ".###./#...#/#..../.###./....#/#...#/.###.",                // S
    "#####/..#../..#../..#../..#../..#../..#..",                // T
    "#...#/#...#/#...#/#...#/#...#/#...#/.###.",                // U
    "#...#/#...#/#...#/.#.#./.#.#./..#../..#..",                // V
    "#...#/#...#/#...#/#.#.#/#.#.#/#.#.#/.#.#.",                // W
    "#...#/#...#/.#.#./..#../.#.#./#...#/#...#",                // X
    "#...#/#...#/.#.#./..#../..#../..#../..#..",                // Y
    "#####/....#/...#./..#../.#.../#..../#####",                // Z
    "...../..#../.#.../#####/.#.../..#..",                      // left arrow
    "#..../#..../#..../#.##./....#/..##./.#.../.####",          // one half
    "...../..#../...#./#####/...#./..#..",                      // right arrow
    "..#../.###./#.#.#/..#../..#../..#../..#..",                // up arrow
    ".#.#./.#.#./#####/.#.#./#####/.#.#./.#.#.",                // #
    "...../...../...../#####",                                  // long dash
    "...../...../.###./....#/.####/#...#/.####",                // a
    "#..../#..../####./#...#/#...#/#...#/####.",                // b
    "...../...../.####/#..../#..../#..../.####",                // c
    "....#/....#/.####/#...#/#...#/#...#/.####",                // d
    "...../...../.###./#...#/#####/#..../.###.",                // e
    "..##./.#.../.#.../###../.#.../.#.../.#...",                // f
    "...../...../.####/#...#/#...#/#...#/.####/....#/.###.",    // g
    "#..../#..../####./#...#/#...#/#...#/#...#",                // h
    "..#../...../.##../..#../..#../..#../.###.",                // i
    "..#../...../..#../..#../..#../..#../..#../..#../##...",    // j
    ".#.../.#.../.#..#/.#.#./.##../.#.#./.#..#",                // k
    ".##../..#../..#../..#../..#../..#../.###.",                // l
    "...../...../##.#./#.#.#/#.#.#/#.#.#/#.#.#",                // m
    "...../...../####./#...#/#...#/#...#/#...#",                // n
    "...../...../.###./#...#/#...#/#...#/.###.",                // o
    "...../...../####./#...#/#...#/#...#/####./#..../#....",    // p
    "...../...../.####/#...#/#...#/#...#/.####/....#/....#",    // q
    "...../...../#.##./##.../#..../#..../#....",                // r
    "...../...../.####/#..../.###./....#/####.",                // s
    ".#.../.#.../###../.#.../.#.../.#.../..##.",                // t
    "...../...../#...#/#...#/#...#/#...#/.####",                // u
    "...../...../#...#/#...#/.#.#./.#.#./..#..",                // v
    "...../...../#...#/#...#/#.#.#/#.#.#/.#.#.",                // w
    "...../...../#...#/.#.#./..#../.#.#./#...#",                // x
    "...../...../#...#/#...#/#...#/#...#/.####/....#/.###.",    // y
    "...../...../#####/...#./..#../.#.../#####",                // z
    "#..../#..../#..../#...#/...##/..#.#/.####/....#",          // one quarter
    ".#.#./.#.#./.#.#./.#.#./.#.#./.#.#./.#.#.",                // double bar
    "##.../..#../##.../..#.#/##.##/..#.#/.####/....#",          // three quarters
    "...../..#../...../#####/...../..#..",                      // divide
    "#####/#####/#####/#####/#####/#####/#####",                // block
];

/// Each character's ten rows as six dots (bit 5 the leftmost, which is always clear: the gap between characters),
/// the glyph a row down from the cell's top.
fn font() -> &'static [[u8; 10]; 96] {
    static FONT: std::sync::OnceLock<[[u8; 10]; 96]> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        std::array::from_fn(|c| {
            let mut rows = [0u8; 10];
            for (r, dots) in GLYPHS[c].split('/').filter(|s| !s.is_empty()).enumerate().take(9) {
                rows[r + 1] = dots.bytes().fold(0, |row, d| (row << 1) | u8::from(d == b'#'));
            }
            rows
        })
    })
}

/// A character's rows (as `font` has them, the glyph a row down) by its code in the SAA5050's English set, for
/// other machines' characters drawn the same way.
pub fn glyph(code: u8) -> Option<[u8; 10]> {
    (0x20..0x80).contains(&code).then(|| font()[usize::from(code - 0x20)])
}

/// A row of six dots as twelve half dots, each dot doubled (bit 11 the leftmost).
fn halves(row: u8) -> u16 {
    (0..6).fold(0u16, |out, d| if row & (0x20 >> d) != 0 { out | (0b11 << (10 - 2 * d)) } else { out })
}

/// A glyph row with the SAA5050's rounding against its neighbour (the row above in the first field, below in the
/// second): where a dot and the neighbour's dot beside it on the diagonal have both dots between them clear, the
/// half dot between them is filled.
pub fn rounded(row: u8, neighbour: u8) -> u16 {
    let mut out = halves(row);
    for d in 0..6 {
        let bit = 0x20 >> d;
        if row & bit == 0 || neighbour & bit != 0 {
            continue;
        }
        // To the right: the neighbour has the next dot, this row doesn't.
        if d < 5 && neighbour & (bit >> 1) != 0 && row & (bit >> 1) == 0 {
            out |= 1 << (9 - 2 * d);
        }
        // To the left.
        if d > 0 && neighbour & (bit << 1) != 0 && row & (bit << 1) == 0 {
            out |= 1 << (12 - 2 * d);
        }
    }
    out
}

/// The SAA5050's state across a row of characters, and from one row to the next for double height.
#[derive(Clone, Debug, Default)]
pub struct Saa5050 {
    fg: u8,
    bg: u8,
    graphics: bool,
    separated: bool,
    hold: bool,
    /// The last mosaic character, with whether it was separated, for hold graphics.
    held: Option<(u8, bool)>,
    flash: bool,
    double: bool,
    conceal: bool,
    /// The attributes that take effect after the character that sets them.
    after_fg: Option<(u8, bool)>,
    after_flash: bool,
    after_double: bool,
    after_release: bool,
    /// The glyph line (0 to 9) and whether this is the second half of it (the rounding's other field).
    line: u8,
    half: bool,
    /// Whether a double-height character has been met on this character row, and whether this row shows the
    /// bottom halves of the one above.
    row_double: bool,
    pub lower: bool,
    /// The character row the line belongs to, to tell when a new one starts.
    row: Option<u8>,
    /// Flashing characters are hidden for this part of the flash's cycle.
    pub flash_hidden: bool,
    /// Conceal shows concealed text (as the reveal key would); off, as on the BBC.
    pub reveal: bool,
}

impl Saa5050 {
    /// The start of a displayed line: the attributes go back to white alphanumerics on black, and a new character
    /// row is noted for double height. `line` is the glyph's row (0 to 9) and `half` which of its two halves.
    pub fn start_line(&mut self, row: u8, line: u8, half: bool) {
        if self.row != Some(row) {
            // The row after one with double height shows the bottom halves; the row after that is normal again.
            self.lower = self.row_double && !self.lower && line < 2;
            self.row_double = false;
            self.row = Some(row);
        }
        self.line = line.min(9);
        self.half = half;
        self.fg = 7;
        self.bg = 0;
        self.graphics = false;
        self.separated = false;
        self.hold = false;
        self.held = None;
        self.flash = false;
        self.double = false;
        self.conceal = false;
        self.after_fg = None;
        self.after_flash = false;
        self.after_double = false;
        self.after_release = false;
    }

    /// A new frame: double height starts again from the top.
    pub fn start_frame(&mut self) {
        self.row = None;
        self.row_double = false;
        self.lower = false;
    }

    /// One character: its twelve half dots (bit 11 leftmost) and the foreground and background colours (0 to 7,
    /// teletext's: bit 0 red, bit 1 green, bit 2 blue).
    pub fn character(&mut self, byte: u8) -> (u16, u8, u8) {
        let code = byte & 0x7F;
        // Set-after attributes from the character before take effect now.
        if let Some((colour, graphics)) = self.after_fg.take() {
            if graphics != self.graphics {
                self.held = None;
            }
            self.fg = colour;
            self.graphics = graphics;
            self.conceal = false;
        }
        if std::mem::take(&mut self.after_flash) {
            self.flash = true;
        }
        if std::mem::take(&mut self.after_double) {
            self.double = true;
            self.held = None;
        }
        if std::mem::take(&mut self.after_release) {
            self.hold = false;
        }
        if code < 0x20 {
            // Set-at attributes change this character's cell.
            match code {
                0x09 => self.flash = false,
                0x0C => {
                    if self.double {
                        self.held = None;
                    }
                    self.double = false;
                }
                0x18 => self.conceal = true,
                0x19 => self.separated = false,
                0x1A => self.separated = true,
                0x1C => self.bg = 0,
                0x1D => self.bg = self.fg,
                0x1E => self.hold = true,
                _ => {}
            }
            match code {
                0x01..=0x07 => self.after_fg = Some((code, false)),
                0x11..=0x17 => self.after_fg = Some((code - 0x10, true)),
                0x08 => self.after_flash = true,
                0x0D => {
                    self.after_double = true;
                    self.row_double = true;
                }
                0x1F => self.after_release = true,
                _ => {}
            }
            // A control character shows as a space, or the held mosaic.
            let dots = match (self.hold, self.held) {
                (true, Some((held, separated))) => self.mosaic(held, separated),
                _ => 0,
            };
            return (dots, self.fg, self.bg);
        }
        if self.double {
            self.row_double = true;
        }
        let mosaic = self.graphics && code & 0x20 != 0;
        if mosaic {
            self.held = Some((code, self.separated));
        }
        let dots = if mosaic { self.mosaic(code, self.separated) } else { self.glyph(code) };
        (dots, self.fg, self.bg)
    }

    /// Whether this character's foreground is hidden: flashing in the off part of its cycle, concealed, or a
    /// normal-height character on a row of bottom halves.
    fn hidden(&self) -> bool {
        (self.flash && self.flash_hidden) || (self.conceal && !self.reveal) || (self.lower && !self.double)
    }

    /// The glyph line to show, for double height: the top or bottom half's rows, each shown twice.
    fn shown_line(&self) -> (u8, bool) {
        if !self.double {
            return (self.line, self.half);
        }
        let line = if self.lower { 5 + self.line / 2 } else { self.line / 2 };
        (line, self.line % 2 == 1)
    }

    fn glyph(&self, code: u8) -> u16 {
        if self.hidden() {
            return 0;
        }
        let font = font();
        let glyph = &font[usize::from(code - 0x20)];
        let (line, half) = self.shown_line();
        let line = usize::from(line);
        let neighbour = if half { glyph.get(line + 1).copied().unwrap_or(0) } else { line.checked_sub(1).map_or(0, |l| glyph[l]) };
        rounded(glyph[line], neighbour)
    }

    /// A mosaic: six blocks, bits 0 and 1 the top two, 2 and 3 the middle, 4 and 6 the bottom; separated ones have
    /// a gap down their left and along their bottom.
    fn mosaic(&self, code: u8, separated: bool) -> u16 {
        if self.hidden() {
            return 0;
        }
        let (line, _) = self.shown_line();
        // The bands are three, four and three lines; a separated one's last line is its gap.
        let (band, last) = match line {
            0..=2 => (0, 2),
            3..=6 => (1, 6),
            _ => (2, 9),
        };
        if separated && line == last {
            return 0;
        }
        let bits = [code & 0x03, (code >> 2) & 0x03, ((code >> 4) & 0x01) | ((code >> 5) & 0x02)][band];
        let (left, right) = if separated { (0b0011_1100_0000, 0b0000_0000_1111) } else { (0b1111_1100_0000, 0b0000_0011_1111) };
        let mut dots = 0;
        if bits & 1 != 0 {
            dots |= left;
        }
        if bits & 2 != 0 {
            dots |= right;
        }
        dots
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_character_is_drawn_and_space_is_blank() {
        let font = font();
        assert!(font[0].iter().all(|r| *r == 0));
        for (c, glyph) in font.iter().enumerate().skip(1) {
            assert!(glyph.iter().any(|r| *r != 0), "&{:02X} has dots", c + 0x20);
            assert_eq!(glyph[0], 0, "the top row is the gap above");
            assert!(glyph.iter().all(|r| r & 0x20 == 0), "the leftmost column is the gap between characters");
        }
        // A: its apex in the middle of row 1.
        assert_eq!(font[usize::from(b'A' - 0x20)][1], 0b000100);
    }

    #[test]
    fn rounding_fills_half_dots_on_diagonals() {
        // A dot with its diagonal neighbour below-right: the half dot to its right is filled.
        assert_eq!(rounded(0b000100, 0b000010), halves(0b000100) | (1 << (9 - 2 * 3)));
        // Straight lines aren't changed.
        assert_eq!(rounded(0b000100, 0b000100), halves(0b000100));
        // A dot with nothing beside it isn't either.
        assert_eq!(rounded(0b000100, 0), halves(0b000100));
        // And the left.
        assert_eq!(rounded(0b000100, 0b001000), halves(0b000100) | (1 << (12 - 2 * 3)));
    }

    #[test]
    fn attributes_change_colours_set_at_and_set_after() {
        let mut chip = Saa5050::default();
        chip.start_line(0, 4, false);
        // Red: the control character itself is still white on black, the next is red.
        let (_, fg, _) = chip.character(0x01);
        assert_eq!(fg, 7);
        let (dots, fg, _) = chip.character(b'A');
        assert_eq!(fg, 1);
        assert_ne!(dots, 0);
        // New background is set at, from the foreground.
        let (_, _, bg) = chip.character(0x1D);
        assert_eq!(bg, 1);
        // Graphics: a mosaic of all six blocks fills the cell.
        chip.start_line(0, 4, false);
        chip.character(0x17);
        let (dots, fg, _) = chip.character(0x7F);
        assert_eq!((dots, fg), (0xFFF, 7));
        // Separated: gaps.
        chip.character(0x1A);
        let (dots, _, _) = chip.character(0x7F);
        assert_eq!(dots, 0b0011_1100_1111);
        // Capitals are still letters in graphics mode.
        let (dots, _, _) = chip.character(b'A');
        assert_eq!(dots, rounded(font()[33][4], font()[33][3]));
    }

    #[test]
    fn double_height_shows_the_top_then_the_bottom_halves() {
        let mut chip = Saa5050::default();
        chip.start_frame();
        // Row 0: double height, then an H; line 2 of the row shows the H's line 1.
        chip.start_line(0, 2, false);
        chip.character(0x0D);
        let (top, ..) = chip.character(b'H');
        assert_eq!(top, rounded(font()[40][1], font()[40][0]));
        assert!(!chip.lower);
        // Row 1 shows the bottom halves; a normal-height character there is blank.
        chip.start_line(1, 0, false);
        assert!(chip.lower);
        let (plain, ..) = chip.character(b'H');
        assert_eq!(plain, 0);
        chip.character(0x0D);
        let (bottom, ..) = chip.character(b'H');
        assert_eq!(bottom, rounded(font()[40][5], font()[40][4]));
        // Row 2 is normal again.
        chip.start_line(2, 0, false);
        assert!(!chip.lower);
    }

    #[test]
    fn hold_graphics_repeats_the_last_mosaic_over_control_characters() {
        let mut chip = Saa5050::default();
        chip.start_line(0, 0, false);
        chip.character(0x11);
        chip.character(0x1E);
        chip.character(0x7F);
        let (dots, ..) = chip.character(0x12);
        assert_eq!(dots, 0xFFF, "held");
        chip.character(0x1F);
        let (dots, ..) = chip.character(0x13);
        assert_eq!(dots, 0, "released after the release");
    }
}
