//! A Mode 7 teletext page as the BBC Micro holds it (40 by 25 bytes), what the SAA5050 makes of each cell, and the
//! page's files: the 1,000-byte screen (or the 1,024 bytes `*SAVE 7C00 8000` makes), a `.tti` page file with its
//! subpages, and a BBC BASIC program that puts the page on the screen.
//!
//! The control codes' rules are the SAA5050 data sheet's (Mullard, 1982): colours, graphics, flash, concealing
//! and held graphics take hold after their own cell or at it, as `states` follows them.

pub const COLS: usize = 40;
pub const ROWS: usize = 25;
pub const SIZE: usize = COLS * ROWS;

/// What the chip is doing at a cell: the attributes in force when it draws that cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub graphics: bool,
    /// Colours as teletext has them (0 to 7: bit 0 red, bit 1 green, bit 2 blue).
    pub fg: u8,
    pub bg: u8,
    pub hold: bool,
    pub separated: bool,
    pub double: bool,
    pub flash: bool,
    pub conceal: bool,
}

/// The state at each cell of a row, from the start of the row's white alphanumerics on black.
pub fn states(row: &[u8]) -> Vec<State> {
    let mut out = Vec::with_capacity(COLS);
    let mut s = State { fg: 7, ..State::default() };
    for &byte in row.iter().take(COLS) {
        let code = byte & 0x7F;
        // Set-at controls act in their own cell.
        match code {
            0x09 => s.flash = false,
            0x0C => s.double = false,
            0x18 => s.conceal = true,
            0x19 => s.separated = false,
            0x1A => s.separated = true,
            0x1C => s.bg = 0,
            0x1D => s.bg = s.fg,
            0x1E => s.hold = true,
            _ => {}
        }
        out.push(s);
        // Set-after controls act from the next cell.
        match code {
            0x01..=0x07 => {
                s.fg = code;
                s.graphics = false;
                s.conceal = false;
            }
            0x11..=0x17 => {
                s.fg = code - 0x10;
                s.graphics = true;
                s.conceal = false;
            }
            0x08 => s.flash = true,
            0x0D => s.double = true,
            0x1F => s.hold = false,
            _ => {}
        }
    }
    out.resize(COLS, s);
    out
}

/// The six blocks of a mosaic (bit 0 top left, 1 top right, 2 and 3 the middle, 4 and 5 the bottom) as the
/// character code that draws them: &20 to &3F and &60 to &7F.
pub fn mosaic_code(sixths: u8) -> u8 {
    0x20 | (sixths & 0x1F) | ((sixths & 0x20) << 1)
}

/// The blocks a mosaic character draws.
pub fn mosaic_sixths(code: u8) -> u8 {
    (code & 0x1F) | ((code & 0x40) >> 1)
}

/// Whether a character code is one a mosaic can be (so draws as blocks where the row is in graphics).
pub fn is_mosaic_code(byte: u8) -> bool {
    let code = byte & 0x7F;
    code & 0x20 != 0
}

/// A page: 25 rows of 40 bytes. A byte's top bit is kept as it was read (the chip ignores it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    bytes: Vec<u8>,
}

impl Default for Page {
    fn default() -> Self {
        Page { bytes: vec![0x20; SIZE] }
    }
}

impl Page {
    /// A page from bytes: shorter is filled out with spaces, longer cut.
    pub fn from_bytes(bytes: &[u8]) -> Page {
        let mut page = Page::default();
        let n = bytes.len().min(SIZE);
        page.bytes[..n].copy_from_slice(&bytes[..n]);
        page
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn get(&self, row: usize, col: usize) -> u8 {
        self.bytes[row * COLS + col]
    }

    pub fn set(&mut self, row: usize, col: usize, byte: u8) {
        self.bytes[row * COLS + col] = byte;
    }

    pub fn row(&self, row: usize) -> &[u8] {
        &self.bytes[row * COLS..(row + 1) * COLS]
    }

    pub fn row_mut(&mut self, row: usize) -> &mut [u8] {
        &mut self.bytes[row * COLS..(row + 1) * COLS]
    }

    /// Whether the chip draws a row's characters at double height.
    pub fn is_double(&self, row: usize) -> bool {
        states(self.row(row)).iter().any(|s| s.double)
    }

    /// For each row, whether it shows the bottom halves of the row above's double-height characters. The chip
    /// does that for the row after a double-height one; the row after that is normal again.
    pub fn lower_rows(&self) -> [bool; ROWS] {
        let mut lower = [false; ROWS];
        let mut row = 0;
        while row < ROWS {
            if self.is_double(row) && row + 1 < ROWS {
                lower[row + 1] = true;
                row += 2;
            } else {
                row += 1;
            }
        }
        lower
    }

    /// The BBC draws the second row of a double-height pair from that row's own bytes, so they must repeat the
    /// first's. Makes it so, and blanks a row that was a repeat of one that's no longer double height. `before`
    /// is the page as it was before the change.
    pub fn mend_double_rows(&mut self, before: &Page) {
        let lower_before = before.lower_rows();
        let lower_now = self.lower_rows();
        for row in 0..ROWS - 1 {
            if lower_now[row + 1] {
                let copy = self.row(row).to_vec();
                self.row_mut(row + 1).copy_from_slice(&copy);
            } else if lower_before[row + 1] && before.row(row + 1) == before.row(row) {
                self.row_mut(row + 1).fill(0x20);
            }
        }
    }
}

// ---- The raw screen ----

/// A page from screen memory: 1,000 bytes, or the 1,024 that `*SAVE name 7C00 8000` makes (whose last 24 are
/// returned too, to be written back as they were).
pub fn from_screen(bytes: &[u8]) -> Result<(Page, Vec<u8>), String> {
    match bytes.len() {
        SIZE => Ok((Page::from_bytes(bytes), Vec::new())),
        1024 => Ok((Page::from_bytes(bytes), bytes[SIZE..].to_vec())),
        n => Err(crate::i18n::tf!("A Mode 7 screen is 1,000 bytes (or 1,024 as *SAVE makes it), and this file is {n}.")),
    }
}

/// The page as screen memory; with `whole`, the 24 bytes after it too (`tail` as it was, or zeros).
pub fn to_screen(page: &Page, whole: bool, tail: &[u8]) -> Vec<u8> {
    let mut out = page.bytes.clone();
    if whole {
        let mut extra = tail.to_vec();
        extra.resize(24, 0);
        out.extend_from_slice(&extra);
    }
    out
}

// ---- .tti pages ----

/// One subpage of a `.tti` file: the header lines kept as they were (PN, SC, PS and the rest) and its page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subpage {
    pub header: Vec<String>,
    pub page: Page,
}

/// A `.tti` file: its description and its subpages (one at least).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tti {
    pub description: String,
    pub subpages: Vec<Subpage>,
}

impl Tti {
    /// A file of one page, numbered 100.
    pub fn of(page: Page, description: &str) -> Tti {
        Tti { description: description.to_string(), subpages: vec![Subpage { header: Self::usual_header(0), page }] }
    }

    fn usual_header(n: usize) -> Vec<String> {
        vec![format!("PN,100{n:02}"), format!("SC,{n:04}"), "PS,8000".to_string()]
    }

    /// Whether bytes look like a `.tti` file.
    pub fn looks_like(bytes: &[u8]) -> bool {
        crate::retro_screens::looks_like_tti(bytes)
    }

    pub fn read(bytes: &[u8]) -> Result<Tti, String> {
        let mut tti = Tti { description: String::new(), subpages: Vec::new() };
        let mut described = false;
        for line in bytes.split(|b| *b == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if line.len() < 3 || line[2] != b',' || !line[..2].iter().all(u8::is_ascii_uppercase) {
                continue;
            }
            let (command, rest) = (&line[..2], &line[3..]);
            if command == b"OL" {
                let comma = rest.iter().position(|b| *b == b',').unwrap_or(rest.len());
                let Some(row) = std::str::from_utf8(&rest[..comma]).ok().and_then(|n| n.trim().parse::<usize>().ok()).filter(|n| *n < ROWS) else {
                    continue;
                };
                if tti.subpages.is_empty() {
                    tti.subpages.push(Subpage { header: Vec::new(), page: Page::default() });
                }
                let page = &mut tti.subpages.last_mut().expect("one was made").page;
                let text = rest.get(comma + 1..).unwrap_or(&[]);
                let (mut i, mut col) = (0, 0);
                while i < text.len() && col < COLS {
                    let mut ch = text[i] & 0x7F;
                    if text[i] == 0x1B {
                        i += 1;
                        ch = text.get(i).map_or(0x20, |b| b & 0x3F);
                    } else if text[i] < 0x20 {
                        break;
                    }
                    page.set(row, col, ch);
                    col += 1;
                    i += 1;
                }
                // A row cut short is spaces to its end.
                for c in col..COLS {
                    page.set(row, c, 0x20);
                }
            } else if command == b"DE" && !described {
                described = true;
                tti.description = String::from_utf8_lossy(rest).trim().to_string();
            } else if command == b"DE" {
                continue;
            } else {
                // PN starts a subpage; the other header lines belong to the one it began.
                if command == b"PN" || tti.subpages.is_empty() {
                    tti.subpages.push(Subpage { header: Vec::new(), page: Page::default() });
                }
                // A header line after rows began (a PS after the OLs) still belongs to the page it's in.
                tti.subpages.last_mut().expect("one was made").header.push(String::from_utf8_lossy(line).to_string());
            }
        }
        if tti.subpages.is_empty() {
            return Err(crate::i18n::tr("There's no page in this file: a .tti page has OL lines of text.").into());
        }
        Ok(tti)
    }

    /// The file's bytes: lines ending in CR and LF, each row written out whole, controls as ESC and the code plus &40.
    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut line = |bytes: &[u8]| {
            out.extend_from_slice(bytes);
            out.extend_from_slice(b"\r\n");
        };
        if !self.description.is_empty() {
            line(format!("DE,{}", self.description).as_bytes());
        }
        for sub in &self.subpages {
            for header in &sub.header {
                line(header.as_bytes());
            }
            for row in 0..ROWS {
                let mut text = format!("OL,{row},").into_bytes();
                for &byte in sub.page.row(row) {
                    let code = byte & 0x7F;
                    if code < 0x20 {
                        text.push(0x1B);
                        text.push(code + 0x40);
                    } else {
                        text.push(code);
                    }
                }
                line(&text);
            }
        }
        out
    }
}

// ---- A BBC BASIC program ----

/// A BBC BASIC listing that puts the page on a Mode 7 screen, from its DATA lines.
pub fn to_basic(page: &Page) -> Vec<String> {
    let mut lines = vec![
        "10 REM A Mode 7 page made in Limoniter".to_string(),
        "20 MODE 7".to_string(),
        "30 VDU 23,1,0;0;0;0;".to_string(),
        "40 FOR I%=0 TO 999".to_string(),
        "50 READ A%".to_string(),
        "60 ?(&7C00+I%)=A%".to_string(),
        "70 NEXT".to_string(),
        "80 A=GET".to_string(),
    ];
    for row in 0..ROWS {
        let numbers: Vec<String> = page.row(row).iter().map(u8::to_string).collect();
        lines.push(format!("{} DATA {}", 100 + row * 10, numbers.join(",")));
    }
    lines
}

/// The page back from a listing `to_basic` made: its DATA numbers.
pub fn from_basic(text: &str) -> Result<Page, String> {
    let mut bytes = Vec::with_capacity(SIZE);
    for line in text.lines() {
        let line = line.trim_start();
        let rest = line.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start();
        if let Some(data) = rest.strip_prefix("DATA") {
            for part in data.split(',') {
                bytes.push(part.trim().parse::<u8>().map_err(|_| crate::i18n::tf!("{} isn't a byte in the DATA lines.", part.trim()))?);
            }
        }
    }
    if bytes.len() != SIZE {
        return Err(crate::i18n::tf!("The DATA lines hold {} bytes, and a Mode 7 page is 1,000.", bytes.len()));
    }
    Ok(Page::from_bytes(&bytes))
}

/// Whether text is a program `to_basic` made.
pub fn looks_like_basic(text: &str) -> bool {
    text.contains("MODE 7") && text.contains("&7C00") && text.contains("DATA")
}

/// The text a new `.tti` page starts with: a heading in double height, a line of text and a row of blocks.
pub fn starter() -> String {
    let mut page = Page::default();
    let mut put = |row: usize, col: usize, bytes: &[u8]| {
        for (i, b) in bytes.iter().enumerate() {
            page.set(row, col + i, *b);
        }
    };
    // Double height is written on both rows, as the BBC wants it.
    for row in [1, 2] {
        put(row, 0, &[0x0D, 0x03]);
        put(row, 2, b"A Mode 7 page");
    }
    put(4, 0, &[0x06]);
    put(4, 1, b"Type here, or draw blocks with the mouse.");
    put(6, 0, &[0x12]);
    for (i, sixths) in [0x01u8, 0x07, 0x1F, 0x3F, 0x3E, 0x38, 0x20].iter().enumerate() {
        put(6, 1 + i, &[mosaic_code(*sixths)]);
    }
    String::from_utf8_lossy(&Tti::of(page, "A Mode 7 page").write()).into_owned()
}

// ---- Codes ----

/// A control code a button puts down: its code, a short mark for where it sits in the page, and its name.
pub struct Control {
    pub code: u8,
    pub mark: &'static str,
    pub name: &'static str,
}

/// The control codes the page can hold, in the order of the buttons.
pub const CONTROLS: [Control; 28] = [
    Control { code: 0x01, mark: "R", name: "Red text" },
    Control { code: 0x02, mark: "G", name: "Green text" },
    Control { code: 0x03, mark: "Y", name: "Yellow text" },
    Control { code: 0x04, mark: "B", name: "Blue text" },
    Control { code: 0x05, mark: "M", name: "Magenta text" },
    Control { code: 0x06, mark: "C", name: "Cyan text" },
    Control { code: 0x07, mark: "W", name: "White text" },
    Control { code: 0x11, mark: "r", name: "Red graphics" },
    Control { code: 0x12, mark: "g", name: "Green graphics" },
    Control { code: 0x13, mark: "y", name: "Yellow graphics" },
    Control { code: 0x14, mark: "b", name: "Blue graphics" },
    Control { code: 0x15, mark: "m", name: "Magenta graphics" },
    Control { code: 0x16, mark: "c", name: "Cyan graphics" },
    Control { code: 0x17, mark: "w", name: "White graphics" },
    Control { code: 0x08, mark: "Fl", name: "Flash" },
    Control { code: 0x09, mark: "St", name: "Steady" },
    Control { code: 0x0C, mark: "N", name: "Normal height" },
    Control { code: 0x0D, mark: "D", name: "Double height" },
    Control { code: 0x18, mark: "Cn", name: "Conceal" },
    Control { code: 0x19, mark: "Ct", name: "Contiguous graphics" },
    Control { code: 0x1A, mark: "Sp", name: "Separated graphics" },
    Control { code: 0x1C, mark: "Bk", name: "Black background" },
    Control { code: 0x1D, mark: "Nb", name: "New background (the text's colour)" },
    Control { code: 0x1E, mark: "Hd", name: "Hold graphics" },
    Control { code: 0x1F, mark: "Rl", name: "Release graphics" },
    Control { code: 0x0A, mark: "Eb", name: "End box" },
    Control { code: 0x0B, mark: "Sb", name: "Start box" },
    Control { code: 0x00, mark: "-", name: "Unused (shows as a space)" },
];

/// The mark for a control code, as the page shows it when asked.
pub fn mark(byte: u8) -> Option<&'static str> {
    let code = byte & 0x7F;
    CONTROLS.iter().find(|c| c.code == code).map(|c| c.mark).or((code < 0x20).then_some("?"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(bytes: &[u8]) -> Vec<u8> {
        let mut r = bytes.to_vec();
        r.resize(COLS, 0x20);
        r
    }

    #[test]
    fn colours_take_hold_after_their_own_cell() {
        let s = states(&row(&[0x01, b'A', 0x1D, 0x04, b'B']));
        assert_eq!((s[0].fg, s[0].graphics), (7, false), "the code's own cell is still white");
        assert_eq!(s[1].fg, 1);
        // New background is set at: its own cell already has the red background.
        assert_eq!((s[2].bg, s[2].fg), (1, 1));
        assert_eq!((s[3].fg, s[3].bg), (1, 1));
        assert_eq!((s[4].fg, s[4].bg), (4, 1));
        // The next row starts again white on black.
        let t = states(&row(b"X"));
        assert_eq!((t[0].fg, t[0].bg), (7, 0));
    }

    #[test]
    fn graphics_separation_flash_conceal_and_hold_follow_the_data_sheet() {
        let s = states(&row(&[0x12, 0x7F, 0x1A, 0x7F, 0x19, 0x1E, 0x7F, 0x1F, 0x7F, 0x07, 0x7F]));
        assert!(!s[0].graphics && s[1].graphics);
        assert_eq!(s[1].fg, 2);
        assert!(!s[1].separated && s[2].separated && s[3].separated, "separated is set at its own cell");
        assert!(!s[4].separated, "contiguous too");
        assert!(s[5].hold && s[6].hold, "hold is set at");
        assert!(s[7].hold && !s[8].hold, "release acts after its cell");
        assert!(!s[10].graphics, "an alpha colour ends graphics after its own cell: {:?}", s[10]);
        let f = states(&row(&[0x08, b'A', 0x09, b'B']));
        assert!(!f[0].flash && f[1].flash && !f[2].flash && !f[3].flash, "flash after, steady at");
        let c = states(&row(&[0x18, b'A', 0x02, b'B']));
        assert!(c[0].conceal && c[1].conceal && !c[3].conceal, "a colour code reveals again");
        let d = states(&row(&[0x0D, b'A', 0x0C, b'B']));
        assert!(!d[0].double && d[1].double && !d[2].double, "normal height is set at");
    }

    #[test]
    fn mosaic_codes_and_sixths_are_each_others_inverse() {
        for sixths in 0..64u8 {
            let code = mosaic_code(sixths);
            assert!(code & 0x20 != 0 && code < 0x80);
            assert_eq!(mosaic_sixths(code), sixths);
        }
        assert_eq!(mosaic_code(0x3F), 0x7F);
        assert_eq!(mosaic_code(1), 0x21);
        assert_eq!(mosaic_code(0x20), 0x60);
    }

    #[test]
    fn the_row_after_a_double_height_one_shows_its_lower_halves() {
        let mut page = Page::default();
        page.row_mut(3)[0] = 0x8D;
        page.row_mut(3)[1] = b'H';
        let before = Page::default();
        page.mend_double_rows(&before);
        assert!(page.is_double(3) && page.lower_rows()[4] && !page.lower_rows()[5]);
        assert_eq!(page.row(4), page.row(3), "the BBC wants the second row to repeat the first");
        // Taking the double height away blanks the repeat.
        let was = page.clone();
        page.set(3, 0, 0x20);
        page.mend_double_rows(&was);
        assert_eq!(page.row(4), Page::default().row(4));
        // A row of its own after a double one isn't touched when the double ends.
        let mut page = Page::default();
        page.row_mut(1)[0] = 0x8D;
        page.mend_double_rows(&Page::default());
        page.row_mut(2)[5] = b'Z';
        let was = page.clone();
        page.set(1, 0, 0x20);
        page.mend_double_rows(&was);
        assert_eq!(page.get(2, 5), b'Z', "a row that wasn't a repeat stays");
    }

    #[test]
    fn the_screen_files_round_trip_byte_for_byte() {
        let bytes: Vec<u8> = (0..1024u32).map(|i| (i * 7 + 3) as u8).collect();
        let (page, tail) = from_screen(&bytes).unwrap();
        assert_eq!(to_screen(&page, true, &tail), bytes);
        assert_eq!(to_screen(&page, false, &tail), bytes[..1000]);
        let (page, tail) = from_screen(&bytes[..1000]).unwrap();
        assert!(tail.is_empty());
        assert_eq!(to_screen(&page, false, &tail), bytes[..1000]);
        assert_eq!(to_screen(&page, true, &tail)[1000..], [0; 24]);
        assert!(from_screen(&bytes[..999]).is_err());
    }

    fn sample() -> Page {
        let mut page = Page::default();
        for (c, b) in [0x81u8, b'H', b'i', 0x97, 0x7F, 0x8D, 0x7B, 0x1F].iter().enumerate() {
            page.set(0, c, *b & 0x7F);
            page.set(7, c + 3, *b & 0x7F);
        }
        page.set(24, 39, 0x5F);
        page
    }

    #[test]
    fn a_tti_page_round_trips_with_its_subpages_and_header() {
        let mut tti = Tti::of(sample(), "A test page");
        let mut second = sample();
        second.set(1, 1, b'Q');
        tti.subpages.push(Subpage { header: vec!["PN,10001".into(), "SC,0001".into(), "PS,8000".into()], page: second });
        let bytes = tti.write();
        assert!(bytes.starts_with(b"DE,A test page\r\nPN,10000\r\nSC,0000\r\nPS,8000\r\nOL,0,\x1bA"));
        let back = Tti::read(&bytes).unwrap();
        assert_eq!(back, tti);
        assert_eq!(back.write(), bytes, "byte for byte");
        assert_eq!(back.subpages.len(), 2);
        assert!(Tti::looks_like(&bytes));
        // The preview and the editor read the first page the same way.
        let mut set_rows = Vec::new();
        for r in 0..ROWS {
            set_rows.extend_from_slice(back.subpages[0].page.row(r));
        }
        assert_eq!(set_rows, tti.subpages[0].page.bytes());
        assert!(Tti::read(b"nothing here").is_err());
    }

    #[test]
    fn a_tti_file_from_elsewhere_is_read_with_short_rows_and_lf_endings() {
        let file = b"DE,Elsewhere\nPN,10100\nPS,8000\nOL,0,\x1bAHello\nOL,2,\x1bGab\n";
        let tti = Tti::read(file).unwrap();
        let page = &tti.subpages[0].page;
        assert_eq!(page.row(0)[..6], [0x01, b'H', b'e', b'l', b'l', b'o']);
        assert_eq!(page.get(0, 39), 0x20);
        assert_eq!(page.row(2)[..3], [0x07, b'a', b'b']);
        assert_eq!(page.row(1), Page::default().row(1));
        assert_eq!(tti.subpages[0].header, ["PN,10100", "PS,8000"]);
    }

    #[test]
    fn the_new_page_starter_is_a_page_the_preview_and_editor_read() {
        let text = starter();
        let tti = Tti::read(text.as_bytes()).unwrap();
        assert_eq!(tti.description, "A Mode 7 page");
        assert_eq!(tti.subpages[0].page.row(1), tti.subpages[0].page.row(2));
        assert!(tti.subpages[0].page.is_double(1));
        assert!(crate::retro_screens::looks_like_tti(text.as_bytes()));
    }

    #[test]
    fn the_basic_program_holds_the_page() {
        let page = sample();
        let lines = to_basic(&page);
        assert!(lines.iter().all(|l| l.len() < 250), "short enough for BBC BASIC");
        let text = lines.join("\n");
        assert!(looks_like_basic(&text));
        assert_eq!(from_basic(&text).unwrap(), page);
        assert!(from_basic("10 PRINT 1").is_err());
        assert!(crate::running::Runnable::from_listing(&lines.iter().map(String::as_str).collect::<Vec<_>>(), crate::basic::Machine::Bbc, "mode7").is_ok());
    }
}
