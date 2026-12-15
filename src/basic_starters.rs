//! What a new BASIC file starts with for each machine (File, New, its kind): a short program of ten to fifteen lines
//! that draws something, each machine something different, rather than a greeting. The machines with graphics draw
//! (a sine wave on the Spectrum, lines from the middle on the Next, a rose of filled triangles on the BBC Micro, a
//! Lissajous figure on the ZX81, a spiral in OpticBASIC); those without make a picture of characters (diamonds of
//! colour in the C64's screen memory, rings of blocks on the ZX80, a diamond of stars in the Jupiter Ace's Forth).
//!
//! Each keeps to what its machine has: the Spectrum's colours change by the 8×8 cell, so the Spectrum's and the
//! Next's pictures give each colour cells of its own; the ZX80 has whole numbers only and no PLOT or PRINT AT; the
//! ZX81 takes one statement a line.

/// The 48K Spectrum: a sine wave drawn with short lines, with stalks down to the middle every eight pixels, in
/// bands of colour six cells wide, so no two colours share a cell.
pub const SPECTRUM: &str = "10 REM A sine wave, in bands of colour
20 BORDER 0: PAPER 0: INK 7: CLS
30 PRINT AT 0,11;\"SINE WAVE\"
40 LET y=88
50 FOR x=0 TO 252 STEP 2
60 INK 2+INT (x/48)
70 PLOT x,88: IF x/8=INT (x/8) THEN DRAW 0,y-88
80 LET n=88+70*SIN ((x+2)*PI/64)
90 PLOT x,y: DRAW 2,n-y: LET y=n
100 NEXT x
110 INK 7: PRINT AT 21,10;\"Press a key\"
120 PAUSE 0";

/// The Spectrum Next: lines from the middle, a colour to each quarter. The lines stop short of the middle and of
/// the quarters' edges, which are on cell boundaries, so each quarter's colour stays in its own cells.
pub const NEXT: &str = "10 REM Lines from the middle, a colour to each quarter
20 BORDER 0: PAPER 0: INK 7: CLS
30 LET cx=128: LET cy=88
40 FOR q=0 TO 3
50 INK 2+q
60 FOR a=q*90+5 TO q*90+85 STEP 5
70 LET r=a*PI/180
80 PLOT cx+12*COS r,cy+12*SIN r: DRAW 74*COS r,74*SIN r
90 NEXT a
100 NEXT q
110 INK 7: PRINT AT 0,0;\"Spectrum Next\"
120 PRINT AT 21,0;\"Press a key\"
130 PAUSE 0";

/// The Commodore 64, whose BASIC has no graphics: diamonds of colour made of reversed spaces, written straight into
/// screen memory (1024) and colour memory (55296).
pub const C64: &str = "10 REM COLOUR DIAMONDS IN SCREEN MEMORY
20 POKE 53280,0:POKE 53281,0
30 PRINT CHR$(147)
40 FOR Y=0 TO 24
50 S=1024+Y*40:C=55296+Y*40
60 DY=ABS(Y-12)
70 FOR X=0 TO 39
80 D=ABS(X-20)+DY
90 POKE S+X,160
100 POKE C+X,(D/2 AND 7)+1
110 NEXT X,Y
120 GET K$:IF K$=\"\" THEN 120";

/// BBC BASIC (the BBC Micro, the Master, the Electron): an eight-petalled rose of filled triangles in MODE 2,
/// each petal its own colour.
pub const BBC: &str = "10 REM A rose of filled triangles, a colour to each petal
20 MODE 2
30 VDU 23,1,0;0;0;0;
40 VDU 29,640;512;
50 X=0:Y=0
60 FOR I=0 TO 360 STEP 2
70 A=RAD(I):R=480*SIN(4*A)
80 NX=R*COS(A):NY=R*SIN(A)
90 GCOL 0,1+(I DIV 45) MOD 7
100 MOVE 0,0:MOVE X,Y:PLOT 85,NX,NY
110 X=NX:Y=NY
120 NEXT
130 COLOUR 7:PRINT TAB(0,0)\"A rose\"
140 A=GET";

/// The ZX81: a Lissajous figure in its block graphics, inside a frame. One statement a line, as the ZX81 has it.
pub const ZX81: &str = "10 REM A LISSAJOUS FIGURE
20 FOR X=0 TO 63
30 PLOT X,0
40 PLOT X,43
50 NEXT X
60 FOR Y=0 TO 43
70 PLOT 0,Y
80 PLOT 63,Y
90 NEXT Y
100 FOR T=0 TO 2*PI STEP PI/60
110 PLOT 32+28*SIN (3*T),22+18*SIN (2*T)
120 NEXT T
130 PRINT AT 10,9;\"LISSAJOUS 3:2\"";

/// The ZX80: rings of blocks, worked out in whole numbers (all the ZX80 has) and printed a character at a time.
pub const ZX80: &str = "10 REM RINGS OF BLOCKS
20 FOR Y=0 TO 20
30 FOR X=0 TO 30
40 LET D=ABS(X-15)+ABS(Y-10)
50 IF (D/2 AND 1)=0 THEN PRINT \"\u{2588}\";
60 IF (D/2 AND 1)=1 THEN PRINT \" \";
70 NEXT X
80 PRINT
90 NEXT Y
100 PRINT \"RINGS, IN WHOLE NUMBERS\"";

/// OpticBASIC, with no line numbers: a spiral of lines, each turning a little further and growing a little longer.
pub const OPTICBASIC: &str = "' A spiral of lines, each a little longer and turned a little further
BORDER 0: PAPER 0: INK 5: CLS
x = 128: y = 96: a = 0: l = 2
FOR n = 1 TO 110
  x2 = x + l * COS a: y2 = y + l * SIN a
  PLOT x, y: DRAW TO x2, y2
  x = x2: y = y2
  a = a + 1.7: l = l + 0.9
NEXT n
INK 7: PRINT AT 0, 0; \"A spiral in OpticBASIC\"";

/// Jupiter Ace Forth, typed in: a diamond of stars, made of three words.
pub const JUPITER_ACE: &str = ": STARS  0 DO 42 EMIT LOOP ;
: ROW  DUP 12 SWAP - SPACES 2 * 1 - STARS CR ;
: DIAMOND  CLS 12 1 DO I ROW LOOP 11 1 DO 11 I - ROW LOOP ;
DIAMOND";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic;

    fn lines(text: &str) -> Vec<&str> {
        text.lines().collect()
    }

    #[test]
    fn each_is_ten_to_fifteen_lines_and_none_just_says_hello() {
        for (name, text) in [("Spectrum", SPECTRUM), ("Next", NEXT), ("C64", C64), ("BBC", BBC), ("ZX81", ZX81), ("ZX80", ZX80), ("OpticBASIC", OPTICBASIC)] {
            let count = text.lines().count();
            assert!((10..=15).contains(&count), "{name} has {count} lines");
            assert!(!text.to_lowercase().contains("hello"), "{name}");
        }
        let mut all = [SPECTRUM, NEXT, C64, BBC, ZX81, ZX80, OPTICBASIC, JUPITER_ACE].to_vec();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 8, "each machine's is its own");
    }

    #[test]
    fn each_is_made_into_its_machines_program() {
        assert!(crate::running::Runnable::from_listing(&lines(SPECTRUM), basic::Machine::Spectrum, "waves").is_ok());
        assert!(crate::running::Runnable::from_listing(&lines(NEXT), basic::Machine::Next, "lines").is_ok());
        assert!(crate::running::Runnable::from_listing(&lines(C64), basic::Machine::Commodore(basic::CbmMachine::C64), "diamonds").is_ok());
        assert!(crate::running::Runnable::from_listing(&lines(BBC), basic::Machine::Bbc, "rose").is_ok());
        assert!(crate::running::Runnable::from_listing(&lines(ZX81), basic::Machine::Zx81, "lissajous").is_ok());
        assert!(crate::running::Runnable::from_listing(&lines(ZX80), basic::Machine::Zx80, "rings").is_ok());
        assert!(crate::running::Runnable::from_listing(&lines(OPTICBASIC), basic::Machine::OpticOs, "spiral").is_ok());
    }

    /// Runs a Spectrum listing on the built-in Spectrum until it waits at PAUSE 0; what the screen shows. It must
    /// have stopped at no error: ERR_NR (23610) is 255 while a program runs or waits.
    fn run_on_the_spectrum(listing: &str, frames: usize) -> crate::zx_machine::BuiltIn {
        let run = crate::running::Runnable::from_listing(&lines(listing), basic::Machine::Spectrum, "starter").unwrap();
        let mut spectrum = crate::zx_machine::BuiltIn::start(&run).unwrap();
        for _ in 0..frames {
            spectrum.frame().unwrap();
        }
        assert_eq!(spectrum.peek(23610), 255, "stopped with a report: {:?}", spectrum.screen_text());
        spectrum
    }

    #[test]
    fn the_spectrums_waves_draw_and_wait_for_a_key() {
        let spectrum = run_on_the_spectrum(SPECTRUM, 1500);
        let text = spectrum.screen_text();
        assert!(text[0].contains("SINE WAVE") && text[21].contains("Press a key"), "{text:?}");
        // Pixels set along the middle (the line at y=88 is row 87 from the top: char row 10, its last line).
        let row_87 = 0x4000u16 + (1 << 11) + (7 << 8) + (2 << 5);
        assert!((0..32).all(|col| spectrum.peek(row_87 + col) != 0), "the middle line is drawn");
    }

    /// The Next's picture uses only the 48K's BASIC, so it runs on the built-in Spectrum too.
    #[test]
    fn the_nexts_lines_draw_and_wait_for_a_key() {
        let spectrum = run_on_the_spectrum(NEXT, 1500);
        let text = spectrum.screen_text();
        assert!(text[0].contains("Spectrum Next") && text[21].contains("Press a key"), "{text:?}");
        // The four quarters' cells keep their own colours: red, magenta, green, cyan ink on black.
        let ink = |row: u16, col: u16| spectrum.peek(0x5800 + row * 32 + col) & 7;
        assert_eq!([ink(6, 20), ink(6, 11), ink(15, 11), ink(15, 20)], [2, 3, 4, 5]);
    }

    /// OpticOS comes with Limoniter, so its spiral is drawn on the built-in Spectrum: lines over much of the screen,
    /// all in cyan ink, and the title at the top.
    #[test]
    fn the_opticbasic_spiral_is_drawn() {
        let run = crate::running::Runnable::from_listing(&lines(OPTICBASIC), basic::Machine::OpticOs, "spiral").unwrap();
        let mut spectrum = crate::zx_machine::BuiltIn::start(&run).unwrap();
        for _ in 0..3000 {
            spectrum.frame().unwrap();
        }
        let ink = (0x4000..0x5800u16).filter(|a| spectrum.peek(*a) != 0).count();
        assert!(ink > 1000, "the spiral covers the screen ({ink} bytes of the bitmap set)");
        let cyan = (0x5800..0x5B00u16).filter(|a| spectrum.peek(*a) & 7 == 5).count();
        assert!(cyan > 300, "{cyan} cells in cyan ink");
        assert!((0x4000..0x4100u16).any(|a| spectrum.peek(a) != 0), "the title on the top row");
    }

    /// With the real ROM (LIMONITER_ACE_ROM names it), the Ace's Forth is typed in as F9 types it, every line taken
    /// (none refused with a ?), and the diamond drawn: eleven rows of stars growing and ten shrinking.
    #[test]
    fn the_jupiter_aces_diamond_is_typed_in_and_drawn() {
        let Some(Ok(rom)) = crate::micro_roms::rom(crate::micro_roms::Needs::Ace) else {
            return;
        };
        let mut ace = crate::jupiter_ace::Ace::start(rom, true).unwrap();
        ace.type_text(&format!("{JUPITER_ACE}\n")).unwrap();
        for _ in 0..4000 {
            ace.core.frame();
        }
        let text = ace.screen_text();
        assert!(!text.iter().any(|row| row.contains('?')), "a line was refused: {text:#?}");
        let widest = "*".repeat(21);
        assert!(text.iter().any(|row| row.trim() == widest), "{text:#?}");
        assert_eq!(text.iter().filter(|row| row.trim() == "*").count(), 2, "the top and bottom points: {text:#?}");
    }

    /// With the real ROM (LIMONITER_ZX81_ROM names it), the figure is plotted inside its frame and named.
    #[test]
    fn the_zx81s_lissajous_figure_is_plotted_in_its_frame() {
        let Some(Ok(rom)) = crate::micro_roms::rom(crate::micro_roms::Needs::Zx81) else {
            return;
        };
        let program = crate::zx81_program::program(&lines(ZX81)).unwrap();
        let mut zx81 = crate::zx81::Zx81::start(rom, 16, vec![("lissajous".into(), program)]).unwrap();
        let mut text = Vec::new();
        for _ in 0..300 {
            for _ in 0..100 {
                zx81.core.frame();
            }
            text = zx81.screen_text();
            if text.iter().any(|row| row.contains("LISSAJOUS 3:2")) {
                break;
            }
        }
        assert!(text.iter().any(|row| row.contains("LISSAJOUS 3:2")), "{text:#?}");
        let plotted = |row: &str| row.chars().filter(|c| !c.is_whitespace()).count();
        // The frame's top and bottom along the whole width; the figure in the rows between, inside the sides.
        assert!(plotted(&text[0]) >= 32 && plotted(&text[21]) >= 32, "{text:#?}");
        let inside = text[2..20].iter().filter(|row| plotted(row) > 2).count();
        assert!(inside >= 15, "the figure crosses most rows: {text:#?}");
    }

    #[test]
    fn the_zx80s_rings_are_printed() {
        let Some(rom) = crate::zx80::tests::real_rom() else {
            return;
        };
        let program = crate::zx80_program::program(&lines(ZX80)).unwrap();
        let mut zx80 = crate::zx80::Zx80::start(rom, vec![("rings".into(), program)]).unwrap();
        for _ in 0..3000 {
            zx80.core.frame();
        }
        let text = zx80.screen_text();
        assert!(text.iter().any(|row| row.contains("RINGS, IN WHOLE NUMBERS")), "{text:?}");
        use crate::z80_micro::Hardware;
        // The blocks are inverse spaces (&80) in the display file, which the screen's text shows as spaces: about
        // half of the 21 rows of 31 are blocks.
        let hw = &zx80.core.hw;
        let display = u16::from_le_bytes([hw.peek(0x400C), hw.peek(0x400D)]);
        let blocks = (1..=33 * 24).filter(|i| hw.peek(display + i) == 0x80).count();
        assert!((250..=400).contains(&blocks), "{blocks} blocks");
    }
}
