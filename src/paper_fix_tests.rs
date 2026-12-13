use super::*;
use crate::paper_check::join;
use crate::paper_read::tests::{Print, Rng, codes, print, stand_in_chargen};
use crate::paper_read::{Font, Reading, read};

/// Rows read surely: each cell could only be what it is.
fn sure(rows: &[&str]) -> Vec<Vec<Cell>> {
    rows.iter().map(|r| r.chars().map(|c| Cell { read: c, choices: vec![(c, 0.0)], settled: false }).collect()).collect()
}

/// Characters a worn printer and a poor scan confuse, and how much worse the other one fits.
const ALIKE: [(char, char, f32); 16] = [
    ('S', '5', 0.2),
    ('l', '1', 0.3),
    ('O', '0', 0.2),
    ('Q', '0', 0.4),
    ('Q', 'O', 0.5),
    (')', '1', 0.4),
    ('|', '1', 0.3),
    ('\'', ':', 0.3),
    ('W', 'G', 0.8),
    ('W', 'O', 0.8),
    ('9', 'S', 0.6),
    ('B', '8', 0.5),
    ('1', 'I', 0.5),
    ('l', 'I', 0.4),
    ('|', 'I', 0.4),
    (' ', ':', 1.5),
];

/// Rows as such a reader reads them: each cell's own character first, and its look-alikes as choices.
fn misread(rows: &[&str]) -> Vec<Vec<Cell>> {
    rows.iter()
        .map(|r| {
            r.chars()
                .map(|c| {
                    let mut choices = vec![(c, 0.0)];
                    for &(a, b, worse) in &ALIKE {
                        if a == c && !choices.iter().any(|x| x.0 == b) {
                            choices.push((b, worse));
                        } else if b == c && !choices.iter().any(|x| x.0 == a) {
                            choices.push((a, worse));
                        }
                    }
                    Cell { read: c, choices, settled: false }
                })
                .collect()
        })
        .collect()
}

fn texts(corrected: &Corrected) -> Vec<String> {
    corrected.rows.iter().map(|r| r.iter().collect::<String>().trim_end().to_string()).collect()
}

/// Program lines cut into printed rows, as the printer wraps them.
fn wrap(lines: &[&str], width: usize) -> Vec<String> {
    lines.iter().flat_map(|l| l.chars().collect::<Vec<_>>().chunks(width).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>()).collect()
}

/// Lines as the Spectrum's LIST prints them, each kind of statement a type-in has: a space before each keyword but
/// the functions, one after each that ends in a letter (but RND, INKEY$ and PI), `THEN  GO TO` with two.
const SPECTRUM: [&str; 24] = [
    "  10 REM Bouncer: a game for you",
    "  20 BORDER 0: PAPER 0: INK 7: CLS",
    "  30 LET a$=\"hello\": LET b=LEN a$",
    "  40 FOR i=1 TO 10 STEP 2: PRINT AT i,0;\"*\";TAB 8;i: NEXT i",
    "  50 IF INKEY$=\"\" THEN  GO TO 50",
    "  60 IF a<>b AND c<=d OR NOT e THEN  PRINT \"x\"",
    "  70 DIM s(10): DIM n$(5,8): READ s(1),n$(2)",
    "  80 DATA 1,-2,.5,3e2,\"a,b\",BIN 1011",
    "  90 POKE USR \"A\"+n,BIN 01100110: RANDOMIZE USR 32768",
    " 100 LET x=x+(INKEY$=\"p\")-(INKEY$=\"o\"): LET y=INT (RND*6)+1",
    " 110 PRINT #0;AT 0,0; INK 4;\"Press a key\": PAUSE 0",
    " 120 SAVE \"game\" LINE 10: SAVE \"pic\"SCREEN$ : LOAD \"\"CODE : SAVE \"m\"CODE 32768,100",
    " 130 INPUT \"Name? \";n$: INPUT  LINE a$: PRINT ''\"done\"",
    " 140 GO SUB 1000: RETURN",
    " 150 IF SCREEN$ (y,x)=\"\"\"\" THEN  LET t=t+1",
    " 160 PLOT 10,10: DRAW 20,-5: CIRCLE  INK 2;128,88,40",
    " 170 BEEP .1,ATTR (1,2): OUT 254,7: PRINT CHR$ 65;STR$ PI",
    " 180 LET a$=b$( TO 3)+b$(5 TO ): LET c=VAL \"12\"+CODE a$",
    " 190 DEF FN f(x)=x*x: PRINT FN f(3)",
    " 200 STOP",
    "   1 RESTORE : CLS",
    " 210 LIST : LLIST 10: RUN 20: CLEAR 30000: NEW",
    " 220 LET score=score+1: IF score>=hi THEN  LET hi=score",
    " 230 PRINT AT 21,0;\"Score: \";score;\"  Lives: \";lives",
];

/// The same kind of lines as Limoniter's own listing writes them: a space each side of every keyword.
const LIMONITER_STYLE: [&str; 4] = [
    "  50 IF INKEY$ =\"\" THEN POKE 0, RND : GO TO 50",
    "  60 LET y= INT ( RND *6)+1: LET a=a+ PI /2",
    "  70 PRINT AT 0,0; INK 4;\"x\"; TAB 3; CHR$ 65",
    "  80 IF SCREEN$ (1,2)=\"\" THEN GO SUB 100",
];

const COMMODORE: [&str; 15] = [
    "10 PRINT \"HELLO\";:GOTO 10",
    "20 FORI=1TO10:A(I)=I*2:NEXT",
    "30 IF A$=\"Y\" THEN 10",
    "40 ON X GOTO 100,200,300",
    "50 POKE 53280,0:POKE53281,0",
    "60 DATA 1,2,HELLO,3",
    "70 A=PEEK(197):IFA=64THEN70",
    "80 PRINT TAB(10)\"X\"SPC(2)A$;",
    "90 GET K$:IF K$=\"\" GOTO 90",
    "100 INPUT \"NAME\";N$:END",
    "110 DIM A(10),B$(5):READ X,Y",
    "120 SYS 49152:REM START",
    "130 NEXT I,J",
    "140 X%=X%+1:C=C+1:PRINT LEFT$(A$,2)",
    "150 FOR J=10 TO 1 STEP -1:NEXT J",
];

#[test]
fn listings_as_the_machines_print_them_follow_the_grammar() {
    // And what the Spectrum's check takes, though the types look odd: a comparison is a number.
    for line in ["  10 LET x=a$=\"y\": LET y=(INKEY$=\"p\")-1: IF a$ AND x THEN  PRINT a$+STR$ x", "  20 LET n=VAL a$+CODE b$(2 TO ): PRINT CHR$ (65+n)",
        "   2 : PRINT AT 9,17; INK 7;\"x\"",
        "  30 {INK 7} PRINT AT 15,1;\"{INK 1}x\": LET i$={BRIGHT 1} INKEY$",
        "  40 IF INKEY$=CHR$ 83 OR i$<=CHR$ 31 OR w$(1)=\"y\" THEN  GO TO 1",
    ] {
        assert_eq!(unfollowed(line, Machine::Spectrum), None, "{line}");
    }
    for line in SPECTRUM.iter().chain(&LIMONITER_STYLE) {
        assert_eq!(unfollowed(line, Machine::Spectrum), None, "{line}");
    }
    for line in COMMODORE {
        assert_eq!(unfollowed(line, Machine::C64), None, "{line}");
    }
}

#[test]
fn lines_no_basic_would_take_say_where_they_go_wrong() {
    // A line number that isn't one, a statement that isn't one, an apostrophe where a colon goes, LET with a
    // number where its variable goes, digits after BIN that aren't binary, and a keyword without its space.
    let wrong = [
        ("   S BORDER 2", 3),
        ("  10 WW 9UB S20", 5),
        ("   5 BORDER 4' PAPER 7", 13),
        ("  20 LET 1=0", 9),
        ("  30 DATA BIN 10l1", 16),
        ("  40 PRINT x: CL5", 16),
        ("  50 FOR n=1 TO 5' NEXT n", 17),
        ("  60 PRINT a AND b ORc", 21),
        // What the Spectrum's own check refuses: a string compared with a number, one put in a number's variable,
        // LEN of a number, arithmetic on a string.
        ("  70 IF y$<1 THEN  STOP", 13),
        ("  80 LET am=\"Ogre\"", 18),
        ("  90 PRINT LEN am", 17),
        (" 100 LET a$=b$*2", 15),
        (" 110 GO TO a$", 13),
    ];
    for (line, from) in wrong {
        let at = unfollowed(line, Machine::Spectrum);
        assert!(at.is_some(), "{line} should not follow");
        assert!(at.unwrap() <= from, "{line}: lost at {at:?}, the trouble is by {from}");
    }
    assert!(unfollowed("10 PRINT \"A\":GOTO", Machine::C64).is_some());
    assert!(unfollowed("10 FOR I=1:NEXT", Machine::C64).is_some(), "FOR needs its TO");
}

/// The person's own example (13 Dec 2026), told again with lines of our own: line numbers read as letters,
/// keywords with letters misread, colons read as apostrophes or lost, BIN's digits read as l, ) and |.
#[test]
fn what_the_basic_cant_take_is_put_right() {
    let printed = wrap(
        &[
            "   5 BORDER 1: PAPER 6: CLS",
            "  10 GO SUB 900",
            "  15 RESTORE",
            "  20 FOR k=0 TO 15: READ v: POKE USR \"B\"+k,v: NEXT k",
            "  30 DATA BIN 01100110: DATA BIN 10100101: DATA BIN 00111100: DATA BIN 11111111",
            "  40 PRINT AT 5,0; INK 2;\"HELLO\": GO TO 10",
        ],
        32,
    );
    let read = wrap(
        &[
            "   S BORDER 1' PAPER 6' CL5",
            "  l0 WW 9UB 900",
            "  l5 RE5TORE",
            "  20 FWR k=O TW 15' READ v: PWKE USR \"B\"+k,v  NEXT k",
            "  30 DATA B1N O)l00l)0' DATA BlN l0)00l0l' DATA B|N 00lll)Q0: DATA BIN llllllll",
            "  40 PRINT AT S,0; INK 2;\"HELL0\": GO TO 1O",
        ],
        32,
    );
    assert_eq!(printed.len(), read.len());
    let rows: Vec<&str> = read.iter().map(String::as_str).collect();
    let corrected = correct(&misread(&rows), Machine::Spectrum, 32);
    let mut expected: Vec<String> = printed.iter().map(|r| r.trim_end().to_string()).collect();
    // The string is kept as it was read: nothing says what a string should hold.
    for row in &mut expected {
        *row = row.replace("HELLO", "HELL0");
    }
    let got = texts(&corrected);
    for (g, e) in got.iter().zip(&expected) {
        eprintln!("{g:32} | {e}");
    }
    let cells = misread(&rows);
    eprintln!("cost of what was found {:?}, of the truth {:?}", cost_of(&cells, Machine::Spectrum, 32, &got), cost_of(&cells, Machine::Spectrum, 32, &expected));
    let tagged: Vec<(usize, usize, String)> = expected.iter().enumerate().map(|(r, t)| (0, r, t.clone())).collect();
    for line in join(&tagged, Machine::Spectrum, 32) {
        eprintln!("{:?} {}", unfollowed(&line.text, Machine::Spectrum), line.text);
    }
    assert_eq!(got, expected);
    assert!(corrected.unfollowed.is_empty(), "{:?}", corrected.unfollowed);
    assert_eq!(corrected.starts, [0, 1, 2, 3, 5, 8], "the rows that start lines");
    // Each change says why.
    let first = &corrected.changes[0];
    assert_eq!((first.row, first.column, first.was, first.now), (0, 3, 'S', '5'));
    assert!(first.why.contains("line number"), "{}", first.why);
    let go = corrected.changes.iter().find(|c| c.row == 1 && c.column == 5).expect("GO SUB's G");
    assert!(go.why.contains("GO SUB"), "{}", go.why);
    let lost_colon = corrected.changes.iter().find(|c| c.was == ' ' && c.now == ':').expect("the lost colon");
    assert!(lost_colon.why.contains("colon"), "{}", lost_colon.why);
}

#[test]
fn a_clean_reading_is_left_alone() {
    let rows = wrap(&SPECTRUM, 32);
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    // Read surely, and read with look-alikes as choices: either way nothing changes.
    for cells in [sure(&rows), misread(&rows)] {
        let corrected = correct(&cells, Machine::Spectrum, 32);
        assert!(corrected.changes.is_empty(), "{:?}", corrected.changes.iter().take(5).collect::<Vec<_>>());
        assert!(corrected.unfollowed.is_empty(), "{:?}", corrected.unfollowed);
    }
    let rows = wrap(&COMMODORE, 40);
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let corrected = correct(&misread(&rows), Machine::C64, 40);
    assert!(corrected.changes.is_empty(), "{:?}", corrected.changes);
}

#[test]
fn what_the_person_settled_strings_and_rems_are_kept() {
    // A settled S stays, though no line number can have one: the line is pointed out instead.
    let mut cells = misread(&["   S BORDER 1"]);
    cells[0][3].settled = true;
    let corrected = correct(&cells, Machine::Spectrum, 32);
    assert_eq!(texts(&corrected), ["   S BORDER 1"]);
    assert!(corrected.starts.is_empty(), "the row can't start a line");
    // Strings and REMs are kept as read, even where a look-alike would make sense.
    let rows = ["  10 PRINT \"HELL0 W0RLD 5\": REM S0ME l0NG"];
    let corrected = correct(&misread(&rows), Machine::Spectrum, 32);
    assert!(corrected.changes.is_empty(), "{:?}", corrected.changes);
}

#[test]
fn a_faint_colon_at_a_rows_end_is_found_and_a_speck_taken_away() {
    // The colon at the end of the first row was too faint to read, so the row ends before it.
    let printed = wrap(&["  10 LET a=1: LET b=22222222222: LET c=3"], 32);
    assert_eq!(printed[0].chars().nth(31), Some(':'));
    let mut cells = misread(&["  10 LET a=1: LET b=22222222222", " LET c=3"]);
    // What the reader saw in the blank cell after it.
    cells[0].push(Cell { read: ' ', choices: vec![(' ', 0.0), ('.', 0.9), (':', 1.2)], settled: false });
    let corrected = correct(&cells, Machine::Spectrum, 32);
    assert_eq!(texts(&corrected), [printed[0].as_str(), printed[1].as_str()]);
    // A speck read as a full stop where nothing can be.
    let mut cells = misread(&["  10 GO SUB 500     ."]);
    cells[0][20].choices = vec![('.', 0.0), (' ', 1.0), ('\'', 1.2)];
    let corrected = correct(&cells, Machine::Spectrum, 32);
    assert_eq!(texts(&corrected), ["  10 GO SUB 500"]);
}

#[test]
fn a_box_starting_part_way_through_a_line_carries_it_on() {
    // What comes before is unknown, so the rest of its statement is kept as read; the next is put right.
    let cells = misread(&["TA BIN 0001l000: DATA BIN 1O", "  20 PRINT a"]);
    let corrected = correct(&cells, Machine::Spectrum, 32);
    assert_eq!(texts(&corrected), ["TA BIN 0001l000: DATA BIN 10", "  20 PRINT a"]);
    assert_eq!(corrected.starts, [1]);
}

#[test]
fn a_commodore_listing_is_put_right_by_its_own_basic() {
    let read = ["1O PRINT \"HELLO\";:GOTO 1O", "2O FORI=1TW10:NEXT", "3O IFA=1THEN1O"];
    let corrected = correct(&misread(&read), Machine::C64, 40);
    assert_eq!(texts(&corrected), ["10 PRINT \"HELLO\";:GOTO 10", "20 FORI=1TO10:NEXT", "30 IFA=1THEN10"].map(String::from));
}

// ---------- Synthetic prints, before and after ----------

/// A printer whose parentheses are small angle brackets and whose `$` is a solid block, as on page 57 of the
/// magazine the person scanned (the glyphs, not its listing).
fn printers_font() -> Font {
    let mut font = Font::spectrum();
    for glyph in &mut font.glyphs {
        glyph.bits = match glyph.ch {
            '(' => [0x00, 0x0C, 0x18, 0x30, 0x30, 0x18, 0x0C, 0x00],
            ')' => [0x00, 0x30, 0x18, 0x0C, 0x0C, 0x18, 0x30, 0x00],
            '$' => [0x00, 0x7C, 0x7C, 0x7C, 0x7C, 0x7C, 0x7C, 0x00],
            _ => glyph.bits,
        };
    }
    font
}

/// A made-up program, as the Spectrum's LIST prints it, with what type-ins are full of: strings with `$`,
/// brackets, colons, BIN, keywords of every kind.
fn program(rng: &mut Rng, lines: usize) -> Vec<String> {
    let words = ["sword", "Ogre", "lamp", "Troll", "hit", "Zap", "gold"];
    let mut out = Vec::new();
    let mut number = 10;
    for _ in 0..lines {
        let v = (b'a' + rng.below(26) as u8) as char;
        let w = (b'a' + rng.below(26) as u8) as char;
        let bits: String = (0..8).map(|_| if rng.below(2) == 0 { '0' } else { '1' }).collect();
        let body = match rng.below(14) {
            0 => format!("LET {v}=INT (RND*{})+1", 2 + rng.below(30)),
            1 => format!("IF INKEY$=\"{}\" THEN  LET {v}={v}+1", (b'a' + rng.below(26) as u8) as char),
            2 => format!("FOR {v}=0 TO 7: READ {w}: POKE USR \"A\"+{v},{w}: NEXT {v}"),
            3 => format!("DATA BIN {bits}: DATA BIN {}", bits.chars().rev().collect::<String>()),
            4 => format!("PRINT AT {},{}; INK {};\"{}\";TAB {};{v}", rng.below(22), rng.below(32), rng.below(8), rng.pick(&words), rng.below(30)),
            5 => format!("IF {v}<{} AND {w}>{} THEN  GO TO {}", rng.below(50), rng.below(50), 10 * (1 + rng.below(90))),
            6 => format!("DIM {v}({}): DIM {w}$({},{})", 1 + rng.below(20), 1 + rng.below(9), 1 + rng.below(20)),
            7 => format!("LET {w}$=\"{}\": LET {v}=LEN {w}$", rng.pick(&words)),
            8 => format!("GO SUB {}: RETURN", 100 * (1 + rng.below(9))),
            9 => format!("BORDER {}: PAPER {}: INK {}: CLS", rng.below(8), rng.below(8), rng.below(8)),
            10 => format!("LET {v}={v}+(INKEY$=\"p\")-(INKEY$=\"o\")"),
            11 => format!("PLOT {},{}: DRAW {},{}: BEEP .{},{}", rng.below(256), rng.below(176), rng.below(50), rng.below(50), 1 + rng.below(9), rng.below(24)),
            12 => format!("INPUT \"{}?\";{w}$: IF {w}$(1)=\"y\" THEN  RUN", rng.pick(&words)),
            _ => format!("IF SCREEN$ ({},{})=\" \" THEN  PRINT AT {v},{w};\"*\"", rng.below(22), rng.below(32)),
        };
        out.push(format!("{number:>4} {body}"));
        number += 10 * (1 + rng.below(3));
    }
    out
}

/// The cells of a reading, for the corrector.
fn cells_of(reading: &Reading) -> Vec<Vec<Cell>> {
    reading.lines.iter().map(|l| l.chars.iter().map(|c| Cell { read: c.ch, choices: c.choices.clone(), settled: false }).collect()).collect()
}

/// How many characters of rows are right, of how many, cell for cell.
fn right_characters(got: &[String], truth: &[String]) -> (usize, usize) {
    let (mut right, mut total) = (0, 0);
    for (r, t) in truth.iter().enumerate() {
        let (t, g): (Vec<char>, Vec<char>) = (t.trim_end().chars().collect(), got.get(r).map_or(String::new(), |g| g.trim_end().to_string()).chars().collect());
        for k in 0..t.len().max(g.len()) {
            total += 1;
            right += usize::from(t.get(k).unwrap_or(&' ') == g.get(k).unwrap_or(&' '));
        }
    }
    (right, total)
}

/// Program lines made from rows: how many follow the BASIC, how many the BASIC tokenises, and how many are exactly
/// the truth's (their tokenised bytes the same, so spaces Limoniter's listing puts round keywords don't count).
fn line_scores(got: &[String], truth: &[String], machine: Machine, width: usize) -> (usize, usize, usize, usize) {
    let joined = |rows: &[String]| -> Vec<String> {
        let tagged: Vec<(usize, usize, String)> = rows.iter().enumerate().map(|(r, t)| (0, r, t.trim_end().to_string())).collect();
        join(&tagged, machine, width).into_iter().map(|j| j.text).collect()
    };
    let bytes = |line: &str| match machine {
        Machine::Spectrum => crate::basic::tokenise_spectrum(&[line], crate::basic::ZxDialect::Spectrum).ok(),
        Machine::C64 => crate::basic::tokenise_commodore(&[line], crate::basic::CbmMachine::C64).ok(),
    };
    let (ours, theirs) = (joined(got), joined(truth));
    let follows = ours.iter().filter(|l| unfollowed(l, machine).is_none()).count();
    let tokenises = ours.iter().filter(|l| bytes(l).is_some()).count();
    let exact = ours.iter().filter(|l| theirs.iter().any(|t| *t == **l || bytes(t).is_some_and(|b| bytes(l) == Some(b)))).count();
    (follows, tokenises, exact, theirs.len())
}

/// Synthetic listings printed by a printer with its own brackets and `$`, faded and blurred, read with the
/// Spectrum's own font: the corrector puts more right than it puts wrong, and makes more lines exactly right.
#[test]
fn synthetic_prints_read_better_with_the_basic_than_without() {
    let prints = [
        ("faded", Print { dot: [1.6, 1.6], fade: 0.6, patchy: 0.3, noise: 5.0, ..Print::default() }),
        ("blurred", Print { dot: [1.2, 1.4], row_pitch: 9.0, blur: 0.9, noise: 6.0, ..Print::default() }),
        ("small dots", Print { dot: [1.0, 1.0], blur: 0.6, noise: 6.0, ..Print::default() }),
    ];
    let printer = printers_font();
    let rom = Font::spectrum();
    let (mut before, mut after, mut total) = (0, 0, 0);
    let (mut lines_before, mut lines_after, mut lines) = (0, 0, 0);
    for (k, (name, how)) in prints.iter().enumerate() {
        let mut rng = Rng(40 + k as u64);
        let truth = wrap(&program(&mut rng, 16).iter().map(String::as_str).collect::<Vec<_>>(), 32);
        let image = print(&truth.iter().map(|r| codes(r, &printer)).collect::<Vec<_>>(), &printer, 32, how, 7 + k as u64);
        let reading = read(&image, &rom, Some(32));
        assert_eq!(reading.lines.len(), truth.len(), "{name}: rows");
        let was: Vec<String> = reading.lines.iter().map(|l| l.text.clone()).collect();
        let started = std::time::Instant::now();
        let corrected = correct(&cells_of(&reading), Machine::Spectrum, 32);
        let took = started.elapsed();
        let now = texts(&corrected);
        let (b, t) = right_characters(&was, &truth);
        let (a, _) = right_characters(&now, &truth);
        let lb = line_scores(&was, &truth, Machine::Spectrum, 32);
        let la = line_scores(&now, &truth, Machine::Spectrum, 32);
        eprintln!("{name}: characters {b} -> {a} of {t}; lines following the BASIC {} -> {}, exactly right {} -> {} of {} ({took:?})", lb.0, la.0, lb.2, la.2, la.3);
        for ((w, n), t) in was.iter().zip(&now).zip(&truth) {
            if n != t.trim_end() {
                eprintln!("  read  |{w}|\n  fixed |{n}|\n  truth |{}|", t.trim_end());
            }
        }
        (before, after, total) = (before + b, after + a, total + t);
        (lines_before, lines_after, lines) = (lines_before + lb.2, lines_after + la.2, lines + la.3);
    }
    eprintln!("all: characters {before} -> {after} of {total}; lines exactly right {lines_before} -> {lines_after} of {lines}");
    assert!(after > before, "{before} -> {after}");
    assert!(lines_after > lines_before, "{lines_before} -> {lines_after}");
}

#[test]
fn a_synthetic_commodore_print_stays_right() {
    let font = Font::c64(&stand_in_chargen()).unwrap();
    let truth: Vec<String> = COMMODORE.iter().map(|l| l.to_string()).collect();
    let how = Print { dot: [1.2, 1.3], blur: 0.5, noise: 4.0, ..Print::default() };
    let image = print(&truth.iter().map(|r| codes(r, &font)).collect::<Vec<_>>(), &font, 40, &how, 5);
    let reading = read(&image, &font, None);
    let corrected = correct(&cells_of(&reading), Machine::C64, 40);
    assert_eq!(texts(&corrected), truth);
}

// ---------- The magazine ----------

/// The magazine the person scanned (`LIMONITER_PAPER`, kept outside the tree): page 8's two full listing columns and
/// page 57's boxes A and C, read, then put right with the BASIC, against transcriptions kept outside the tree too
/// (`LIMONITER_PAPER_TRUTH`: `truth-p8-1.txt`, `truth-p8-2.txt`, `truth-A.txt`, `truth-C.txt`, and
/// `tap-listing.txt`, ZXDB's typed-in tape of page 57's program as Limoniter lists it).
#[test]
#[ignore]
fn the_magazines_listings_read_better_with_the_basic() {
    let (Ok(pdf), Ok(truth)) = (std::env::var("LIMONITER_PAPER"), std::env::var("LIMONITER_PAPER_TRUTH")) else {
        eprintln!("LIMONITER_PAPER and LIMONITER_PAPER_TRUTH aren't set");
        return;
    };
    let pdf = crate::pdf_read::PdfFile::open(std::fs::read(&pdf).expect("the PDF")).expect("a PDF");
    let rom = Font::spectrum();
    let boxes: [(&str, usize, [u32; 4]); 4] = [("p8-1", 7, [72, 918, 340, 1310]), ("p8-2", 7, [336, 918, 612, 1290]), ("A", 56, [334, 132, 603, 712]), ("C", 56, [49, 1018, 320, 1313])];
    let show = std::env::var("LIMONITER_PAPER_SHOW").is_ok();
    let mut all_rows: Vec<(String, Vec<Vec<Cell>>)> = Vec::new();
    for (name, page, rect) in boxes {
        let raster = crate::paper_tab::render_page(&pdf, page).expect("the page");
        let reading = read(&raster.grey.crop(rect), &rom, Some(32));
        all_rows.push((name.to_string(), cells_of(&reading)));
    }
    for (name, cells) in &all_rows {
        let Ok(text) = std::fs::read_to_string(format!("{truth}/truth-{name}.txt")) else { continue };
        let truth: Vec<String> = text.lines().map(str::to_string).collect();
        let was: Vec<String> = cells.iter().map(|r| r.iter().map(|c| c.read).collect::<String>().trim_end().to_string()).collect();
        let started = std::time::Instant::now();
        let corrected = correct(cells, Machine::Spectrum, 32);
        let took = started.elapsed();
        let now = texts(&corrected);
        let (b, t) = right_characters(&was, &truth);
        let (a, _) = right_characters(&now, &truth);
        let lb = line_scores(&was, &truth, Machine::Spectrum, 32);
        let la = line_scores(&now, &truth, Machine::Spectrum, 32);
        eprintln!("box {name}: characters {b} -> {a} of {t} ({:.1}% -> {:.1}%); program lines following the BASIC {} -> {}, tokenising {} -> {}, exactly right {} -> {} of {}; {} changes, {} statements not followed ({took:?})", 100.0 * b as f32 / t as f32, 100.0 * a as f32 / t as f32, lb.0, la.0, lb.1, la.1, lb.2, la.2, la.3, corrected.changes.len(), corrected.unfollowed.len());
        if show {
            for (r, ((w, n), t)) in was.iter().zip(&now).zip(&truth).enumerate() {
                let mark = if n == t { ' ' } else { '*' };
                eprintln!("{mark} read  |{w}|\n{mark} fixed |{n}|\n{mark} truth |{t}|");
                for c in corrected.changes.iter().filter(|c| c.row == r) {
                    eprintln!("      {}: {}", c.column, c.why);
                }
            }
        }
    }
    // Page 57's program lines against the tape someone typed in from the magazine (spaces outside strings left
    // out, as the typist spaced keywords their own way).
    let Ok(tape) = std::fs::read_to_string(format!("{truth}/tap-listing.txt")) else { return };
    let squash = |text: &str| -> String {
        let mut quoted = false;
        text.chars()
            .filter(|&c| {
                quoted ^= c == '"';
                quoted || c != ' '
            })
            .collect()
    };
    let tape: Vec<(u32, String)> = tape.lines().filter_map(|l| Some((l.split_whitespace().next()?.parse().ok()?, squash(l)))).collect();
    for (label, fix) in [("as read", false), ("put right", true)] {
        let (mut same, mut lines) = (0, 0);
        for (name, cells) in all_rows.iter().filter(|(n, _)| n == "A" || n == "C") {
            let rows: Vec<String> = if fix { texts(&correct(cells, Machine::Spectrum, 32)) } else { cells.iter().map(|r| r.iter().map(|c| c.read).collect::<String>().trim_end().to_string()).collect() };
            let tagged: Vec<(usize, usize, String)> = rows.iter().enumerate().map(|(r, t)| (0, r, t.clone())).collect();
            for line in join(&tagged, Machine::Spectrum, 32) {
                let Some(number) = crate::paper_check::line_number(&line.text, Machine::Spectrum) else { continue };
                let Some((_, expected)) = tape.iter().find(|(n, _)| *n == number) else { continue };
                lines += 1;
                same += usize::from(squash(&line.text) == *expected);
            }
            let _ = name;
        }
        eprintln!("page 57, {label}: {same} of {lines} program lines as the tape has them");
    }
}

/// Real programs' listings (`LIMONITER_FIX_TAPES`: tapes, `.tap` or `.tzx`, separated by `;`): every line the
/// grammar doesn't follow is said, so the grammar can be made to know it.
#[test]
#[ignore]
fn real_programs_follow_the_grammar() {
    let Ok(paths) = std::env::var("LIMONITER_FIX_TAPES") else { return };
    let (mut lines, mut odd) = (0, 0);
    for path in paths.split(';').filter(|p| !p.is_empty()) {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let listing = if path.to_lowercase().ends_with(".tzx") { crate::basic::list_tzx(&bytes) } else { crate::basic::list_tap(&bytes) };
        for line in &listing.lines {
            if !line.trim_start().starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            lines += 1;
            if let Some(at) = unfollowed(line, Machine::Spectrum) {
                odd += 1;
                eprintln!("{at:>3}: {line}");
            }
        }
    }
    eprintln!("{odd} of {lines} lines not followed");
}

/// PRINT's items (AT, INK…) start an item: after a value or an operator they're not BASIC the machine would take.
#[test]
fn an_item_only_starts_one_of_prints_items() {
    assert_eq!(unfollowed("  10 PRINT AT 0,0; INK 1;\"x\";AT 1,2;y", Machine::Spectrum), None);
    assert!(unfollowed("  10 PRINT AT 0,10> INK 1;\"x\"", Machine::Spectrum).is_some());
    assert!(unfollowed("  10 PRINT x+ INK 1", Machine::Spectrum).is_some());
}
