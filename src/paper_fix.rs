//! Putting right what the reader misread, with what the machine's BASIC allows in each place. A listing printed by
//! the machine is a program its BASIC took in: every line starts with its number, every statement with a command,
//! statements are separated by colons, numbers are digits, the digits after BIN are 0s and 1s, and on the Spectrum
//! every keyword has a space each side of it. So where the reader can't tell an S from a 5, or a faint colon from an
//! apostrophe or from nothing, the text the BASIC would take that fits the cells best is very likely what was
//! printed.
//!
//! Each cell comes with the characters it could be and how well each fits (`ReadChar::choices`). The corrector goes
//! through the listing cell by cell, keeping the likeliest ways of reading it so far, each with where it is in a
//! small grammar of the machine's BASIC, and chooses the one that follows the grammar and costs least: a character
//! costs how much worse it fits its cell than the best, and each change from what was read a little more, so a
//! clean reading is never touched. Rows start a new line or carry on the one before, whichever reads better. A
//! statement the grammar can't follow costs a lot but is allowed, kept as read and pointed out, so an unusual line
//! is never forced into another. What's in strings and REMs is kept as read: nothing there says what it should be.

use crate::basic::ZxDialect;
use crate::i18n::{tf, tr};
use crate::paper_read::{Machine, choice_limits, knob};
use std::collections::HashMap;

/// One cell of a printed row, as the corrector weighs it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// What the reader read.
    pub read: char,
    /// What it could be, likeliest first, with how much worse each fits (as `ReadChar::choices` has them). Empty
    /// when the reading came without them (the assistant's): then only what the BASIC needs changes it.
    pub choices: Vec<(char, f32)>,
    /// Settled by the person: kept as it is, whatever the BASIC says.
    pub settled: bool,
}

/// A character the corrector changed: where, what was read there, what it is now and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub row: usize,
    pub column: usize,
    pub was: char,
    pub now: char,
    pub why: String,
}

/// What the corrector made of a listing's rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Corrected {
    /// Each row's characters: as many as it was given, or more where a character was found in the blank cells after
    /// its end (a colon printed too faintly to read).
    pub rows: Vec<Vec<char>>,
    pub changes: Vec<Change>,
    /// Where statements that don't follow the BASIC as the corrector knows it start being kept as read: (row,
    /// column), with what made it lose its way.
    pub unfollowed: Vec<(usize, usize)>,
    /// The rows that start a program line.
    pub starts: Vec<usize>,
    /// The last line stops part way through a statement (a box cut short, or a line the BASIC wouldn't take).
    pub unfinished: bool,
    /// For each row's cells (all of them, to the width), what the BASIC made of the character there.
    pub whys: Vec<Vec<Why>>,
}

// ---------- The machines' BASICs ----------

/// What a statement's command takes after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Class {
    /// Nothing: CLS, STOP, RETURN.
    Nothing,
    /// A value or nothing: RUN, RESTORE, RANDOMIZE (Commodore's NEXT, and its LIST's range, take more).
    Optional,
    /// One value: BORDER, GO TO, PAUSE.
    One,
    /// Values separated by commas: POKE, DATA, BEEP.
    List,
    /// LET: a variable, `=`, and a value.
    Let,
    /// READ, DIM, NEXT: variables (each perhaps with a subscript) separated by commas.
    Names,
    /// FOR: a variable, `=`, a value, TO and a value, then STEP and a value if wanted.
    For,
    /// IF: a value, THEN, then a statement.
    If,
    /// PRINT, LPRINT, INPUT: values and items (AT, TAB, the colours) between `;`, `,` and `'`, any left out.
    Print,
    /// LOAD, SAVE, VERIFY, MERGE: a name, then CODE, SCREEN$, LINE or DATA with what each takes.
    Tape,
    /// REM: the rest of the line, as printed.
    Rem,
    /// Commodore's DATA: the rest of the statement as printed, as its items needn't be in quotes.
    Raw,
    /// Commodore's ON: a value, GOTO or GOSUB, then line numbers.
    On,
}

/// What a keyword is where a value may start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Value {
    /// A function or a prefix such as NOT: a value follows.
    Prefix,
    /// A value in itself: PI, RND, INKEY$.
    Constant,
    /// BIN: binary digits follow.
    Bin,
    /// An item of PRINT or PLOT (AT, TAB, INK, PAPER…) or INPUT's LINE: a value follows.
    Item,
    /// TO at the start of a string's slice: `a$( TO 3)`.
    Slice,
    /// Commodore's TAB( and SPC(: a value and a closing bracket follow.
    Bracket,
}

/// What a keyword is after a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum After {
    /// AND, OR.
    Joins,
    To,
    Step,
    Then,
    /// LINE, CODE or DATA after a name on tape: a value follows (after CODE, perhaps nothing).
    TapePart,
    /// SCREEN$ after a name on tape: nothing follows.
    TapeEnd,
    /// Commodore's GOTO or GOSUB after ON's value or IF's condition.
    Jump,
}

struct Word {
    text: Vec<char>,
    command: Option<Class>,
    value: Option<Value>,
    after: Option<After>,
    /// The Spectrum's LIST prints a space before it (all but the functions, RND to BIN) and after it (when it
    /// ends in a letter or `$`, but not RND, INKEY$ or PI).
    lead: bool,
    trail: bool,
    /// A command's values (what each must be); a function's result and what it takes.
    top: Ty,
    result: Ty,
    argument: Ty,
}

/// Where a keyword is being looked for: at a statement's start, where a value may start, or after one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Role {
    Command,
    Value,
    After,
}

/// A machine's BASIC, as much of it as the corrector needs.
struct Basic {
    machine: Machine,
    /// Every keyword, in alphabetical order, so that words beginning alike are side by side.
    words: Vec<Word>,
    /// For each role, the words it can be (indexes into `words`, still in order).
    lists: [Vec<u16>; 3],
    /// Spectrum variables are typed in small letters (keywords being single keys); a capital in a name is unlikely.
    small_names: bool,
    /// Commodore: a statement can be an assignment without LET, PRINT's items can follow one another with nothing
    /// between, and a string can be left open at the line's end.
    commodore: bool,
    /// The index of the word standing for a line number after THEN (Commodore), or of LET (an assignment).
    goto: u16,
    let_: u16,
    /// DATA, whose items are seldom sums or comparisons.
    data: u16,
}

const NONE: u16 = u16::MAX;

impl Basic {
    fn of(machine: Machine) -> &'static Basic {
        static BASICS: std::sync::OnceLock<[Basic; 2]> = std::sync::OnceLock::new();
        let basics = BASICS.get_or_init(|| [Basic::build(Machine::Spectrum), Basic::build(Machine::C64)]);
        &basics[usize::from(machine == Machine::C64)]
    }

    fn build(machine: Machine) -> Basic {
        let spectrum = machine == Machine::Spectrum;
        let mut texts = crate::basic::keywords(if spectrum { Some(ZxDialect::Spectrum) } else { None });
        texts.sort();
        texts.dedup();
        const FUNCTIONS: [&str; 32] = [
            "RND", "INKEY$", "PI", "FN", "POINT", "SCREEN$", "ATTR", "AT", "TAB", "VAL$", "CODE", "VAL", "LEN", "SIN", "COS", "TAN", "ASN", "ACS", "ATN", "LN", "EXP", "INT", "SQR", "SGN", "ABS", "PEEK", "IN", "USR", "STR$", "CHR$",
            "NOT", "BIN",
        ];
        let words: Vec<Word> = texts
            .iter()
            .map(|t| {
                let (command, value, after) = if spectrum { spectrum_word(t) } else { commodore_word(t) };
                let lead = spectrum && !FUNCTIONS.contains(&t.as_str());
                let trail = spectrum && t.ends_with(|c: char| c.is_ascii_alphabetic() || c == '$') && !matches!(t.as_str(), "RND" | "INKEY$" | "PI");
                let (top, result, argument) = types_of(machine, t);
                Word { text: t.chars().collect(), command, value, after, lead, trail, top, result, argument }
            })
            .collect();
        let list = |f: &dyn Fn(&Word) -> bool| -> Vec<u16> { (0..words.len()).filter(|&i| f(&words[i])).map(|i| i as u16).collect() };
        let lists = [list(&|w| w.command.is_some()), list(&|w| w.value.is_some()), list(&|w| w.after.is_some())];
        let find = |name: &str| words.iter().position(|w| w.text.iter().collect::<String>() == name).map_or(NONE, |i| i as u16);
        let (goto, let_, data) = (find(if spectrum { "GO TO" } else { "GOTO" }), find("LET"), find("DATA"));
        Basic { machine, words, lists, small_names: spectrum, commodore: !spectrum, goto, let_, data }
    }

    fn class(&self, command: u16) -> Option<Class> {
        self.words.get(usize::from(command)).and_then(|w| w.command)
    }

    /// Whether a character separates a command's values or items at the top level.
    fn separates(&self, class: Option<Class>, c: char) -> bool {
        match class {
            Some(Class::Print) => c == ';' || c == ',' || (c == '\'' && !self.commodore),
            Some(Class::List | Class::Optional | Class::Tape | Class::On | Class::Names) => c == ',',
            _ => false,
        }
    }
}

/// What a keyword's values are: a command's (as a whole), and a function's result and what it takes.
fn types_of(machine: Machine, word: &str) -> (Ty, Ty, Ty) {
    let spectrum = machine == Machine::Spectrum;
    let top = match word {
        "PRINT" | "LPRINT" | "INPUT" | "PLOT" | "DRAW" | "CIRCLE" | "CAT" | "FORMAT" | "MOVE" | "ERASE" | "OPEN #" | "CLOSE #" | "DATA" | "DEF FN" => Ty::Any,
        "PRINT#" | "INPUT#" | "GET" | "CMD" | "OPEN" | "CLOSE" | "DEF" | "GO" => Ty::Any,
        // What these set is named, and checked where it's set.
        "LET" | "READ" | "DIM" | "NEXT" => Ty::Any,
        "LOAD" | "SAVE" | "VERIFY" | "MERGE" | "PLAY" if spectrum => Ty::Str,
        "LOAD" | "SAVE" | "VERIFY" => Ty::Any,
        _ => Ty::Num,
    };
    let result = match word {
        "VAL$" | "STR$" | "CHR$" | "SCREEN$" | "INKEY$" | "LEFT$" | "RIGHT$" | "MID$" => Ty::Str,
        "FN" => Ty::Any,
        _ => Ty::Num,
    };
    let argument = match word {
        "LEN" | "CODE" | "VAL" | "VAL$" | "ASC" => Ty::Str,
        "USR" | "FN" | "NOT" | "LEFT$" | "RIGHT$" | "MID$" => Ty::Any,
        "LINE" => Ty::Str,
        _ => Ty::Num,
    };
    (top, result, argument)
}

/// What each Spectrum keyword is: a command (and what it takes), a value, a word after a value.
fn spectrum_word(word: &str) -> (Option<Class>, Option<Value>, Option<After>) {
    use {After::*, Class::*, Value::*};
    match word {
        "RND" | "INKEY$" | "PI" => (None, Some(Constant), None),
        "CODE" => (None, Some(Prefix), Some(TapePart)),
        "SCREEN$" => (None, Some(Prefix), Some(TapeEnd)),
        "FN" | "POINT" | "ATTR" | "VAL$" | "VAL" | "LEN" | "SIN" | "COS" | "TAN" | "ASN" | "ACS" | "ATN" | "LN" | "EXP" | "INT" | "SQR" | "SGN" | "ABS" | "PEEK" | "IN" | "USR" | "STR$" | "CHR$" | "NOT" => {
            (None, Some(Prefix), None)
        }
        "BIN" => (None, Some(Bin), None),
        "AT" | "TAB" => (None, Some(Item), None),
        "LINE" => (None, Some(Item), Some(TapePart)),
        "OR" | "AND" => (None, None, Some(Joins)),
        "THEN" => (None, None, Some(Then)),
        "TO" => (None, Some(Slice), Some(To)),
        "STEP" => (None, None, Some(Step)),
        "INK" | "PAPER" | "FLASH" | "BRIGHT" | "INVERSE" | "OVER" => (Some(One), Some(Item), None),
        "DATA" => (Some(List), None, Some(TapePart)),
        "MERGE" | "VERIFY" | "LOAD" | "SAVE" => (Some(Tape), None, None),
        "BEEP" | "OUT" | "POKE" | "PLAY" => (Some(List), None, None),
        "READ" | "DIM" | "NEXT" => (Some(Names), None, None),
        "LET" => (Some(Let), None, None),
        "CIRCLE" | "PLOT" | "DRAW" | "LPRINT" | "PRINT" | "INPUT" => (Some(Print), None, None),
        // The microdrives' and the network's: followed loosely, as PRINT's items are.
        "CAT" | "FORMAT" | "MOVE" | "ERASE" | "OPEN #" | "CLOSE #" => (Some(Print), None, None),
        "LLIST" | "LIST" | "RESTORE" | "RUN" | "RANDOMIZE" | "CLEAR" => (Some(Optional), None, None),
        "STOP" | "NEW" | "CONTINUE" | "CLS" | "RETURN" | "COPY" | "SPECTRUM" => (Some(Nothing), None, None),
        "REM" => (Some(Rem), None, None),
        "FOR" => (Some(For), None, None),
        "IF" => (Some(If), None, None),
        // BORDER, GO TO, GO SUB, PAUSE, DEF FN.
        _ => (Some(One), None, None),
    }
}

/// What each keyword of Commodore's BASIC V2 is.
fn commodore_word(word: &str) -> (Option<Class>, Option<Value>, Option<After>) {
    use {After::*, Class::*, Value::*};
    match word {
        "END" | "STOP" | "RETURN" | "CONT" | "CLR" | "NEW" => (Some(Nothing), None, None),
        "RUN" | "LIST" | "RESTORE" => (Some(Optional), None, None),
        "NEXT" | "READ" | "DIM" => (Some(Names), None, None),
        "LET" => (Some(Let), None, None),
        "FOR" => (Some(For), None, None),
        "IF" => (Some(If), None, None),
        "ON" => (Some(On), None, None),
        "DATA" => (Some(Raw), None, None),
        "REM" => (Some(Rem), None, None),
        "PRINT" | "PRINT#" | "INPUT" | "INPUT#" | "GET" | "CMD" => (Some(Print), None, None),
        "POKE" | "WAIT" | "SYS" | "OPEN" | "CLOSE" | "LOAD" | "SAVE" | "VERIFY" => (Some(List), None, None),
        "GOTO" | "GOSUB" => (Some(One), None, Some(Jump)),
        "TAB(" | "SPC(" => (None, Some(Bracket), None),
        "AND" | "OR" => (None, None, Some(Joins)),
        "TO" => (None, None, Some(To)),
        "STEP" => (None, None, Some(Step)),
        "THEN" => (None, None, Some(Then)),
        "SGN" | "INT" | "ABS" | "USR" | "FRE" | "POS" | "SQR" | "RND" | "LOG" | "EXP" | "COS" | "SIN" | "TAN" | "ATN" | "PEEK" | "LEN" | "STR$" | "VAL" | "ASC" | "CHR$" | "LEFT$" | "RIGHT$" | "MID$" | "NOT" | "FN" => {
            (None, Some(Prefix), None)
        }
        // DEF, and GO (as in GO TO).
        _ => (Some(One), None, None),
    }
}

// ---------- Where in a line the reading is ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum At {
    /// A line's number, `cells` cells of it so far: how many digits (9 for a lone 0, which can't be followed).
    Number { cells: u8, digits: u8 },
    /// Where a statement starts; `first`: the line's first, which can't be left empty.
    Statement { first: bool },
    /// Part way through a keyword: the words of its role's list from `lo` up to `hi` begin with what's been seen,
    /// `len` characters; `spaced`: a space came before it; `changed`: a character of it was read otherwise.
    Word { role: Role, lo: u8, hi: u8, len: u8, spaced: bool, changed: bool },
    /// Where a value may start; `open`: where the statement may also end (or, in PRINT, another separator come).
    Operand { open: bool },
    /// After a value.
    Operator,
    /// After `<` or `>`, where `=` or `>` may follow.
    Compare,
    /// In a number: 0 in its whole part, 1 just after the point it started with, 2 in its fraction, 3 just after
    /// its E, 4 after the exponent's sign, 5 in the exponent.
    Digits(u8),
    /// After BIN: how many binary digits so far (up to 9).
    Binary(u8),
    /// In a variable's name: how many characters so far (1, or 2 for more), and on the Commodore its first letter
    /// (a name there is one or two letters, and can't be a keyword).
    Name(u8, char),
    /// In a string (`true` if its opening quote was read as something else); and just after one's closing quote,
    /// where another quote is a quote inside the string.
    Text(bool),
    Closed,
    /// The rest of the line as printed (REM), or of the statement (Commodore's DATA: whether in quotes); `true` if
    /// the keyword before it was read otherwise.
    Rem(bool),
    Raw(bool, bool),
    /// Only the statement's end may follow.
    End,
    /// A statement the corrector couldn't follow, kept as read up to a colon outside quotes.
    Lost(bool),
}

/// Whether a space is needed, or allowed for a keyword to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Gap {
    /// The last character wasn't a space.
    No,
    /// It was (a keyword may start here).
    Space,
    /// A keyword has just ended: on the Spectrum a space comes next.
    Needed,
}

/// What kind of value: a number or a string, or either (where the grammar can't tell).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Ty {
    Any,
    Num,
    Str,
}

impl Ty {
    fn fits(self, other: Ty) -> bool {
        self == Ty::Any || other == Ty::Any || self == other
    }

    fn bits(self) -> u16 {
        self as u16
    }

    fn from_bits(bits: u16) -> Ty {
        match bits & 3 {
            1 => Ty::Num,
            2 => Ty::Str,
            _ => Ty::Any,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct State {
    at: At,
    /// The statement's command, an index into the words (`NONE` before one).
    command: u16,
    /// How far through LET or FOR: 0 before the `=`, 1 after it; FOR's 2 after TO and 3 after STEP.
    step: u8,
    depth: u8,
    gap: Gap,
    /// The BASIC checks types as a line is entered, as far as it can tell them apart: what the next value must be
    /// (right after a function, `+`, `-` or a comparison), what the last was, what a function waiting for its
    /// value gives, what each open bracket gives when it closes (two bits a bracket), what the statement's value
    /// as a whole must be, and whether a comparison has made it a number.
    want: Ty,
    have: Ty,
    apply: Option<Ty>,
    brackets: u16,
    top: Ty,
    compared: bool,
    /// The last value was a variable or a string, which a bracket may subscript or slice (a number can't be).
    named: bool,
    /// A quote on this line was read as something else, or something else as a quote: every string after it could
    /// be a misread's, so none is taken as printed for nothing.
    requoted: bool,
    /// PRINT's AT has had its line but not yet its comma and column.
    at_comma: bool,
}

impl State {
    fn at(self, at: At) -> State {
        State { at, ..self }
    }

    fn with(self, at: At, gap: Gap) -> State {
        State { at, gap, ..self }
    }

    /// The start of a statement's value (or of the next one): what it must be as a whole.
    fn begin(self, top: Ty) -> State {
        State { top, compared: false, want: if top == Ty::Str { Ty::Str } else { Ty::Any }, have: Ty::Any, apply: None, ..self }
    }

    /// A value of type `t` has just been read (a number, a string, a variable): it must be what was wanted, and a
    /// function waiting for it gives its own result. After it comes what follows a value.
    fn value(self, t: Ty) -> Option<State> {
        self.want.fits(t).then(|| State { at: At::Operator, gap: Gap::No, have: self.apply.unwrap_or(t), apply: None, want: Ty::Any, named: false, ..self })
    }

    /// A variable's or a string's value: as `value`, and a bracket may follow it (it belongs to the variable, even
    /// where a function is waiting for its value: `CODE a$(2)`).
    fn named_value(self, t: Ty) -> Option<State> {
        self.value(t).map(|s| State { named: true, ..s })
    }

    /// Whether the statement's value, as far as it's gone, is the kind it must be.
    fn whole(self) -> bool {
        match self.top {
            Ty::Any => true,
            Ty::Num => self.compared || self.have != Ty::Str,
            Ty::Str => !self.compared && self.have != Ty::Num,
        }
    }

    fn open_bracket(self, gives: Ty) -> Option<State> {
        (self.depth < 7).then(|| State { at: At::Operand { open: false }, depth: self.depth + 1, brackets: (self.brackets << 2) | gives.bits(), want: Ty::Any, apply: None, gap: Gap::No, ..self })
    }

    fn close_bracket(self) -> State {
        // A bracketed string can be sliced: `( STR$ n)(2 TO 3)`.
        let have = Ty::from_bits(self.brackets);
        State { at: At::Operator, depth: self.depth - 1, have, brackets: self.brackets >> 2, gap: Gap::No, named: have != Ty::Num, ..self }
    }
}

/// Why a character is what it is, for saying why one was changed (and for learning a printer's glyphs from the
/// characters the BASIC is surest of).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Number,
    Keyword(u16),
    /// Part of a keyword not yet known (filled in from where it ends).
    Partial,
    Colon,
    /// A separator where the BASIC would take others too (PRINT's `;`, `,` and `'`).
    Choice,
    Binary,
    Digit,
    Name,
    Space,
    Sign,
    Quote,
    /// Kept as read: in a string, a REM, a statement not followed.
    Kept,
    /// Where the corrector lost its way in a statement.
    Lost,
}

/// The costs the corrector weighs, in the same units as a cell's choices (see `ReadChar::choices`). Tests can change
/// them through `LIMONITER_PAPER_KNOBS`.
struct Costs {
    /// How much a choice's worse fit counts.
    evidence: f32,
    /// Each character changed from what was read.
    change: f32,
    /// A statement the grammar can't follow, and each character of it (not its spaces) kept as read.
    lost: f32,
    lost_each: f32,
    /// Each character (not a space) of a string or a REM that was only made one by changing what was read (its
    /// quote, its keyword): anything can be in one, so misreads can't be hidden in one for nothing.
    text_each: f32,
    /// Carrying a line on into a row that looks as if it starts with a line number.
    carry: f32,
    /// The most a look-alike (`LOOK_ALIKE`) is taken to fit worse than what was read, and the share of that which
    /// counts; and how much worse a character the reader didn't keep as a choice is taken to fit (more than any it
    /// kept).
    alike: f32,
    alike_scale: f32,
    unseen: f32,
    /// A capital letter in a Spectrum variable's name; each character of a name after its first (most are short,
    /// and a misread `1` or `0` makes a long name of `l`s and `O`s); a comparison where one is seldom wanted (not in
    /// IF, LET or brackets).
    capital: f32,
    name_each: f32,
    compare: f32,
    /// A comma between PRINT's items (`;` is far more usual); a binary number not eight digits long.
    print_comma: f32,
    binary: f32,
    /// An empty statement (two colons, or one at the line's end).
    empty: f32,
}

impl Costs {
    fn get() -> Costs {
        Costs {
            evidence: knob("fix-evidence", 2.0),
            change: knob("fix-change", 0.5),
            lost: knob("fix-lost", 8.0),
            lost_each: knob("fix-lost-each", 0.8),
            text_each: knob("fix-text-each", 0.8),
            alike: knob("fix-alike", 1.0),
            alike_scale: knob("fix-alike-scale", 0.25),
            unseen: knob("fix-unseen", 6.0),
            carry: knob("fix-carry", 8.0),
            capital: knob("fix-capital", 2.0),
            name_each: knob("fix-name-each", 0.4),
            compare: knob("fix-compare", 0.75),
            print_comma: knob("fix-print-comma", 0.75),
            binary: knob("fix-binary", 2.0),
            empty: knob("fix-empty", 2.0),
        }
    }
}

/// How far behind the best a way of reading may fall and still be kept, and how many are kept at most.
const MARGIN: f32 = 12.0;
const BEAM: usize = 64;

/// Characters a printer's dots and a scan's blur make alike, whatever the font: a `1` printed as `)`, `l` or `|`, a
/// `0` as `O` or `Q`, `5` and `S`, a colon as an apostrophe, the brackets and `$` some printers have (small angles,
/// a solid block read as `c`, `<` or `m`), the open-topped O and G of others (read as U or W). The reader matches the
/// machine's own font, so where a printer's differs it can fit the right character badly: a look-alike is never
/// taken to fit worse than `Costs::alike`.
const LOOK_ALIKE: [&str; 20] = [
    "1lI|)!i][", "0OQDUo", "5S$s", "2Z", "8B&", "6bG", "9gq", ":';", ";,", ".,", "(<c[{", ")>]}", "$m#", "*x+", "GCWU", "OUW", "uvy", "nmh", "rt", "ae",
];

pub(crate) fn alike(a: char, b: char) -> bool {
    LOOK_ALIKE.iter().any(|group| group.contains(a) && group.contains(b))
}

type Next = Vec<(State, f32, Why)>;

impl Basic {
    /// The ways the reading can go on from `s` with the character `c` (where `read` was read): each with what it
    /// costs beyond the cell's own cost, and why the character is there.
    fn step(&self, s: State, c: char, read: char, costs: &Costs, out: &mut Next) {
        // After a keyword the Spectrum's LIST prints a space, whatever follows.
        if s.gap == Gap::Needed && !matches!(s.at, At::Word { .. }) {
            if c == ' ' {
                out.push((State { gap: Gap::Space, ..s }, 0.0, Why::Space));
            }
            return;
        }
        // A quote put in or taken out changes which stretches are strings for the rest of the line.
        let s = if (c == '"') != (read == '"') { State { requoted: true, ..s } } else { s };
        let text = |c: char, made: bool| if c == ' ' || !(made || s.requoted) { 0.0 } else { costs.text_each };
        match s.at {
            At::Number { cells, digits } => self.number(s, cells, digits, c, out),
            At::Statement { first } => self.statement(s, first, c, read, costs, out),
            At::Word { role, lo, hi, len, spaced, changed } => self.word(s, role, (lo, hi, len, spaced), (changed || c != read, c), out),
            At::Operand { open } => self.operand(s, open, c, read, costs, out),
            At::Operator => self.operator(s, c, read, costs, out),
            At::Compare => {
                if c == '=' || c == '>' {
                    out.push((s.with(At::Operand { open: false }, Gap::No), 0.0, Why::Sign));
                } else {
                    self.operand(s.at(At::Operand { open: false }), false, c, read, costs, out);
                }
            }
            At::Digits(part) => match (part, c) {
                (0 | 2, '0'..='9') => out.push((s, 0.0, Why::Digit)),
                (1, '0'..='9') => out.push((s.at(At::Digits(2)), 0.0, Why::Digit)),
                (0, '.') => out.push((s.at(At::Digits(2)), 0.0, Why::Digit)),
                (0 | 2, 'E' | 'e') => out.push((s.at(At::Digits(3)), 0.0, Why::Digit)),
                (3, '+' | '-') => out.push((s.at(At::Digits(4)), 0.0, Why::Digit)),
                (3..=5, '0'..='9') => out.push((s.at(At::Digits(5)), 0.0, Why::Digit)),
                (1 | 3 | 4, _) => {}
                _ => self.after_value(s, Ty::Num, c, read, costs, out),
            },
            At::Binary(digits) => match c {
                '0' | '1' => out.push((s.at(At::Binary((digits + 1).min(9))), 0.0, Why::Binary)),
                _ if digits > 0 => {
                    let from = out.len();
                    self.after_value(s, Ty::Num, c, read, costs, out);
                    for next in &mut out[from..] {
                        next.1 += self.binary_length(digits, costs);
                    }
                }
                _ => {}
            },
            At::Name(len, first) => self.name(s, len, first, (c, read), costs, out),
            At::Text(made) => {
                if c == '"' {
                    out.push((s.at(At::Closed), 0.0, Why::Quote));
                } else if c == read {
                    out.push((s, text(c, made), Why::Kept));
                }
            }
            At::Closed => {
                if c == '"' {
                    out.push((s.at(At::Text(c != read)), 0.0, Why::Quote));
                } else if let Some(s) = s.named_value(Ty::Str) {
                    self.operator(s, c, read, costs, out);
                }
            }
            At::Rem(made) => {
                if c == read {
                    out.push((s, text(c, made), Why::Kept));
                }
            }
            At::Raw(quoted, made) => {
                if c == ':' && !quoted {
                    out.push((s.with(At::Statement { first: false }, Gap::No), 0.0, Why::Colon));
                } else if c == read {
                    out.push((s.at(At::Raw(quoted ^ (c == '"'), made)), text(c, made), Why::Kept));
                }
            }
            At::End => match c {
                ' ' => out.push((s.with(At::End, Gap::Space), 0.0, Why::Space)),
                ':' => out.push((s.with(At::Statement { first: false }, Gap::No), 0.0, Why::Colon)),
                _ => {}
            },
            At::Lost(quoted) => {
                if c == ':' && !quoted {
                    out.push((s.with(At::Statement { first: false }, Gap::No), 0.0, Why::Colon));
                } else if c == read {
                    out.push((s.at(At::Lost(quoted ^ (c == '"'))), if c == ' ' { 0.0 } else { costs.lost_each }, Why::Kept));
                }
            }
        }
    }

    /// A value of type `t` has ended where `c` comes: on as after a value, if it was the kind wanted.
    fn after_value(&self, s: State, t: Ty, c: char, read: char, costs: &Costs, out: &mut Next) {
        if let Some(s) = s.value(t) {
            self.operator(s, c, read, costs, out);
        }
    }

    fn number(&self, s: State, cells: u8, digits: u8, c: char, out: &mut Next) {
        let digit = |out: &mut Next| {
            // A line number has no 0 in front of it, so a 0 can only be the whole number.
            match (digits, c) {
                (9, _) => {}
                (0, '0') => out.push((s.at(At::Number { cells: cells + 1, digits: 9 }), 0.0, Why::Number)),
                (_, '0'..='9') => out.push((s.at(At::Number { cells: cells + 1, digits: digits + 1 }), 0.0, Why::Number)),
                _ => {}
            }
        };
        let after = State { at: At::Statement { first: true }, gap: Gap::Space, ..start_state() };
        match self.machine {
            // Right-aligned in four columns, then a space.
            Machine::Spectrum if cells < 4 => {
                if c == ' ' && digits == 0 {
                    out.push((s.at(At::Number { cells: cells + 1, digits }), 0.0, Why::Number));
                }
                digit(out);
            }
            Machine::Spectrum => {
                if c == ' ' && digits > 0 {
                    out.push((after, 0.0, Why::Number));
                }
            }
            // At the left, then a space.
            Machine::C64 => {
                if c == ' ' && digits > 0 {
                    out.push((after, 0.0, Why::Number));
                } else if cells < 5 {
                    digit(out);
                }
            }
        }
    }

    fn statement(&self, s: State, first: bool, c: char, read: char, costs: &Costs, out: &mut Next) {
        match c {
            ' ' => out.push((s.with(At::Statement { first }, Gap::Space), 0.0, Why::Space)),
            ':' => out.push((s.with(At::Statement { first: false }, Gap::No), costs.empty, Why::Colon)),
            _ => {
                self.word(s, Role::Command, (0, self.lists[0].len() as u8, 0, s.gap == Gap::Space), (c != read, c), out);
                // A Commodore statement can be an assignment without LET.
                if self.commodore && c.is_ascii_uppercase() {
                    let s = State { at: At::Name(1, c), command: self.let_, step: 0, depth: 0, gap: Gap::No, brackets: 0, ..s.begin(Ty::Any) };
                    out.push((s, 0.0, Why::Name));
                }
            }
        }
    }

    /// Goes on with a keyword: `range` is the words of the role's list that still fit, how much has been seen, and
    /// whether a space came before it.
    fn word(&self, s: State, role: Role, range: (u8, u8, u8, bool), next: (bool, char), out: &mut Next) {
        let (lo, hi, len, spaced) = range;
        let (changed, c) = next;
        let list = &self.lists[role as usize];
        let fits = |k: usize| self.words[usize::from(list[k])].text.get(usize::from(len)) == Some(&c);
        let Some(first) = (usize::from(lo)..usize::from(hi)).find(|&k| fits(k)) else {
            return;
        };
        let last = (first..usize::from(hi)).take_while(|&k| fits(k)).last().unwrap_or(first);
        let index = list[first];
        let done = self.words[usize::from(index)].text.len() == usize::from(len) + 1;
        if !done || last > first {
            out.push((s.with(At::Word { role, lo: first as u8, hi: last as u8 + 1, len: len + 1, spaced, changed }, Gap::No), 0.0, Why::Partial));
        }
        if done && (spaced || !self.words[usize::from(index)].lead) {
            self.complete(s, role, index, changed, out);
        }
    }

    /// A keyword seen whole: where it leaves the reading, if it may stand here.
    fn complete(&self, s: State, role: Role, index: u16, changed: bool, out: &mut Next) {
        let word = &self.words[usize::from(index)];
        let gap = if word.trail { Gap::Needed } else { Gap::No };
        let why = Why::Keyword(index);
        let class = self.class(s.command);
        let top = s.depth == 0;
        match role {
            Role::Command => {
                let Some(class) = word.command else { return };
                let at = match class {
                    Class::Nothing => At::End,
                    Class::Optional | Class::Print => At::Operand { open: true },
                    // Commodore's NEXT can be on its own.
                    Class::Names if self.commodore => At::Operand { open: true },
                    Class::Rem => At::Rem(changed),
                    Class::Raw => At::Raw(false, changed),
                    _ => At::Operand { open: false },
                };
                let s = State { at, command: index, step: 0, depth: 0, gap, brackets: 0, ..s }.begin(word.top);
                out.push((s, 0.0, why));
            }
            Role::Value => {
                let next = match word.value {
                    Some(Value::Prefix) => s.want.fits(word.result).then(|| State { at: At::Operand { open: false }, apply: s.apply.or(Some(word.result)), want: word.argument, ..s }),
                    Some(Value::Constant) => s.value(word.result),
                    Some(Value::Bin) => s.want.fits(Ty::Num).then(|| s.at(At::Binary(0))),
                    // An item (AT, INK…) starts one of PRINT's items: not after a value or an operator.
                    Some(Value::Item) if class == Some(Class::Print) && top && s.have == Ty::Any && s.want == Ty::Any && !s.compared && s.apply.is_none() => {
                        Some(State { at: At::Operand { open: false }, at_comma: word.text == ['A', 'T'], ..s.begin(word.argument) })
                    }
                    Some(Value::Slice) if !top => Some(State { at: At::Operand { open: false }, want: Ty::Num, ..s }),
                    Some(Value::Bracket) => s.open_bracket(Ty::Num),
                    _ => None,
                };
                if let Some(next) = next {
                    out.push((State { gap, ..next }, 0.0, why));
                }
            }
            Role::After => {
                let next = |at: At| s.with(at, gap);
                let numeric = |s: State| State { want: Ty::Num, ..s };
                match word.after {
                    Some(After::Joins) => {
                        // OR takes numbers on both sides (a comparison before it is one); AND a string or a number.
                        if word.text[0] == 'A' || s.have != Ty::Str || s.compared || !top {
                            out.push((State { compared: s.compared || top, ..next(At::Operand { open: false }) }, 0.0, why));
                        }
                    }
                    Some(After::To) if class == Some(Class::For) && s.step == 1 && top && s.whole() => out.push((State { step: 2, ..next(At::Operand { open: false }).begin(Ty::Num) }, 0.0, why)),
                    // A slice's TO, after which its end may be left out: `a$(2 TO )`.
                    Some(After::To) if !top && !self.commodore => out.push((numeric(next(At::Operand { open: true })), 0.0, why)),
                    Some(After::Step) if class == Some(Class::For) && s.step == 2 && top && s.whole() => out.push((State { step: 3, ..next(At::Operand { open: false }).begin(Ty::Num) }, 0.0, why)),
                    Some(After::Then) if class == Some(Class::If) && top && s.whole() => {
                        out.push((State { at: At::Statement { first: false }, command: NONE, step: 0, depth: 0, gap, ..s }, 0.0, why));
                        // Commodore: THEN and a line number.
                        if self.commodore {
                            out.push((State { at: At::Operand { open: false }, command: self.goto, step: 0, depth: 0, gap, ..s }.begin(Ty::Num), 0.0, why));
                        }
                    }
                    Some(After::TapePart) if class == Some(Class::Tape) && top && s.whole() => {
                        let code = word.text.first() == Some(&'C');
                        out.push((next(At::Operand { open: code }).begin(if word.text[0] == 'D' { Ty::Any } else { Ty::Num }), 0.0, why));
                    }
                    Some(After::TapeEnd) if class == Some(Class::Tape) && top && s.whole() => out.push((next(At::End), 0.0, why)),
                    Some(After::Jump) if top && class == Some(Class::On) && s.whole() => out.push((next(At::Operand { open: false }).begin(Ty::Num), 0.0, why)),
                    Some(After::Jump) if top && class == Some(Class::If) && s.whole() => out.push((State { command: self.goto, ..next(At::Operand { open: false }) }.begin(Ty::Num), 0.0, why)),
                    _ => {}
                }
            }
        }
    }

    /// Whether only a variable can stand here: what LET and FOR set, and what READ, DIM and NEXT name.
    fn names_only(&self, s: State) -> bool {
        s.depth == 0
            && match self.class(s.command) {
                Some(Class::Names) => true,
                Some(Class::Let | Class::For) => s.step == 0,
                _ => false,
            }
    }

    /// A variable's name starting with `c`, if a name can start with it.
    fn start_name(&self, s: State, c: char, costs: &Costs, out: &mut Next) {
        let capital = c.is_ascii_uppercase();
        if capital || (self.small_names && c.is_ascii_lowercase()) {
            let cost = if capital && self.small_names { costs.capital } else { 0.0 };
            out.push((s.with(At::Name(1, if self.commodore { c } else { ' ' }), Gap::No), cost, Why::Name));
        }
    }

    fn name(&self, s: State, len: u8, first: char, next: (char, char), costs: &Costs, out: &mut Next) {
        let (c, read) = next;
        let longer = costs.name_each;
        if self.commodore {
            // A Commodore name is a letter and perhaps one more letter or digit (the BASIC would take a keyword
            // in a longer one as the keyword), then any digits.
            let keyword = |pair: [char; 2]| ["TO", "OR", "ON", "IF", "FN", "GO"].iter().any(|k| k.chars().eq(pair));
            match c {
                '0'..='9' => return out.push((s.at(At::Name(2, first)), longer, Why::Name)),
                'A'..='Z' if len == 1 && !keyword([first, c]) => return out.push((s.at(At::Name(2, first)), longer, Why::Name)),
                '$' => return self.push_value(s, Ty::Str, out),
                '%' => return self.push_value(s, Ty::Num, out),
                _ => {}
            }
        } else if c.is_ascii_digit() || c.is_ascii_lowercase() {
            return out.push((s.at(At::Name(2, first)), longer, Why::Name));
        } else if c.is_ascii_uppercase() {
            return out.push((s.at(At::Name(2, first)), longer + costs.capital, Why::Name));
        } else if c == '$' && len == 1 {
            return self.push_value(s, Ty::Str, out);
        }
        if let Some(s) = s.named_value(Ty::Num) {
            self.operator(s, c, read, costs, out);
        }
    }

    /// A string variable's `$` (or Commodore's integer `%`): the name ends there.
    fn push_value(&self, s: State, t: Ty, out: &mut Next) {
        if let Some(s) = s.named_value(t) {
            out.push((s, 0.0, Why::Name));
        }
    }

    fn operand(&self, s: State, open: bool, c: char, read: char, costs: &Costs, out: &mut Next) {
        let class = self.class(s.command);
        if self.names_only(s) {
            match c {
                ' ' => out.push((s.with(At::Operand { open }, Gap::Space), 0.0, Why::Space)),
                ':' if open => out.push((s.with(At::Statement { first: false }, Gap::No), 0.0, Why::Colon)),
                _ => self.start_name(s, c, costs, out),
            }
            return;
        }
        match c {
            ' ' => out.push((s.with(At::Operand { open }, Gap::Space), 0.0, Why::Space)),
            '0'..='9' if s.want.fits(Ty::Num) => out.push((s.with(At::Digits(0), Gap::No), 0.0, Why::Digit)),
            '.' if s.want.fits(Ty::Num) => out.push((s.with(At::Digits(1), Gap::No), 0.0, Why::Digit)),
            '"' if s.want.fits(Ty::Str) => out.push((s.with(At::Text(c != read), Gap::No), 0.0, Why::Quote)),
            '(' => {
                if let Some(next) = s.open_bracket(s.apply.unwrap_or(Ty::Any)) {
                    out.push((next, 0.0, Why::Sign));
                }
            }
            '+' | '-' if s.want.fits(Ty::Num) => out.push((State { want: Ty::Num, ..s.with(At::Operand { open: false }, Gap::No) }, 0.0, Why::Sign)),
            // A stream: PRINT #4.
            '#' => out.push((State { want: Ty::Num, ..s.with(At::Operand { open: false }, Gap::No) }, 0.0, Why::Sign)),
            // An array given whole on tape (DATA a()), or a slice with its end left out.
            ')' if s.depth > 0 && (open || class == Some(Class::Tape)) => out.push((s.close_bracket(), 0.0, Why::Sign)),
            '\u{3C0}' if self.commodore => self.push_value(s, Ty::Num, out),
            ':' if open && s.depth == 0 => out.push((s.with(At::Statement { first: false }, Gap::No), 0.0, Why::Colon)),
            _ if open && s.depth == 0 && class == Some(Class::Print) && self.separates(class, c) => out.push((s.with(At::Operand { open: true }, Gap::No).begin(Ty::Any), 0.0, Why::Choice)),
            _ if c.is_ascii_alphabetic() => {
                self.start_name(s, c, costs, out);
                if c.is_ascii_uppercase() {
                    self.word(s, Role::Value, (0, self.lists[1].len() as u8, 0, s.gap == Gap::Space), (c != read, c), out);
                }
            }
            _ => {}
        }
    }

    fn operator(&self, s: State, c: char, read: char, costs: &Costs, out: &mut Next) {
        let class = self.class(s.command);
        let top = s.depth == 0;
        let print = class == Some(Class::Print);
        if self.names_only(s) {
            match c {
                ' ' => out.push((s.with(At::Operator, Gap::Space), 0.0, Why::Space)),
                '(' => {
                    if let Some(next) = s.open_bracket(s.have) {
                        out.push((next, 0.0, Why::Sign));
                    }
                }
                '=' if class != Some(Class::Names) => {
                    let wants = if class == Some(Class::For) { Ty::Num } else { s.have };
                    out.push((State { step: 1, ..s.with(At::Operand { open: false }, Gap::No).begin(wants) }, 0.0, Why::Sign));
                }
                ',' if class == Some(Class::Names) => out.push((s.with(At::Operand { open: false }, Gap::No), 0.0, Why::Sign)),
                ':' => {
                    if let Some(cost) = self.ends(s, costs) {
                        out.push((s.with(At::Statement { first: false }, Gap::No), cost, Why::Colon));
                    }
                }
                _ => {}
            }
            return;
        }
        let operand = |want: Ty, compared: bool| State { want, compared, ..s.with(At::Operand { open: false }, Gap::No) };
        let comparing = if !top || class == Some(Class::If) || (self.commodore && class == Some(Class::On)) { 0.0 } else { costs.compare };
        // DATA's items are nearly always plain numbers and strings.
        let arithmetic = if top && s.command == self.data && s.command != NONE { costs.compare } else { 0.0 };
        match c {
            ' ' => out.push((s.with(At::Operator, Gap::Space), 0.0, Why::Space)),
            // An operator: any other could stand here as well.
            '+' => out.push((operand(s.have, s.compared), arithmetic, Why::Choice)),
            '-' | '*' | '/' | '^' if s.have != Ty::Str => out.push((operand(Ty::Num, s.compared), arithmetic, Why::Choice)),
            '=' => out.push((operand(s.have, s.compared || top), comparing, Why::Choice)),
            '<' | '>' => out.push((State { at: At::Compare, ..operand(s.have, s.compared || top) }, comparing, Why::Choice)),
            ')' if !top => out.push((s.close_bracket(), 0.0, Why::Sign)),
            // A subscript or a slice: it gives what the variable is.
            '(' if s.named => {
                if let Some(next) = s.open_bracket(s.have) {
                    out.push((next, 0.0, Why::Sign));
                }
            }
            ',' if !top => out.push((operand(Ty::Any, s.compared), 0.0, Why::Sign)),
            // AT's line and column.
            ',' if top && s.at_comma => {
                if s.whole() {
                    out.push((State { at_comma: false, ..s.with(At::Operand { open: false }, Gap::No).begin(Ty::Num) }, 0.0, Why::Sign));
                }
            }
            _ if top && s.at_comma => {}
            _ if top && self.separates(class, c) => {
                if s.whole() {
                    // PRINT's items are far more often separated by `;` than by `,`.
                    let comma = if print && c == ',' && !self.commodore { costs.print_comma } else { 0.0 };
                    let at = At::Operand { open: print };
                    // After a tape's name and CODE, its start and length are numbers.
                    let wants = if class == Some(Class::Tape) { Ty::Num } else { self.words.get(usize::from(s.command)).map_or(Ty::Any, |w| w.top) };
                    out.push((s.with(at, Gap::No).begin(if print { Ty::Any } else { wants }), comma, if print { Why::Choice } else { Why::Sign }));
                }
            }
            ':' => {
                if let Some(cost) = self.ends(s, costs) {
                    out.push((s.with(At::Statement { first: false }, Gap::No), cost, Why::Colon));
                }
            }
            _ if c.is_ascii_uppercase() => self.word(s, Role::After, (0, self.lists[2].len() as u8, 0, s.gap == Gap::Space), (c != read, c), out),
            _ => {}
        }
        // Commodore's PRINT takes items one after another with nothing between them.
        if self.commodore && print && top && (c == '"' || c == '(' || c.is_ascii_alphanumeric()) {
            self.operand(s.with(At::Operand { open: false }, Gap::No).begin(Ty::Any), false, c, read, costs, out);
        }
    }

    /// Whether the statement (and so the line) can end here, and at what cost.
    fn ends(&self, s: State, costs: &Costs) -> Option<f32> {
        let class = self.class(s.command);
        // A value that ends here, finished as the next character would finish it.
        let finished = match s.at {
            At::Operator => Some(s),
            At::Closed => s.value(Ty::Str),
            At::Name(..) | At::Binary(1..) | At::Digits(0 | 2 | 5) => s.value(Ty::Num),
            At::Text(_) if self.commodore => s.value(Ty::Str),
            _ => None,
        };
        match s.at {
            At::End | At::Rem(_) | At::Lost(_) | At::Raw(..) => Some(0.0),
            At::Statement { first } => (!first).then_some(costs.empty),
            // (A line made of nothing but colons is pointed out: `first` stays only until a statement starts.)
            At::Operand { open } => (open && s.depth == 0).then_some(0.0),
            _ => {
                let s = finished?;
                let done = s.depth == 0
                    && s.whole()
                    && !s.at_comma
                    && match class {
                        Some(Class::For) => s.step >= 2,
                        Some(Class::Let) => s.step >= 1,
                        Some(Class::If) => false,
                        _ => true,
                    };
                let digits = if let At::Binary(digits) = s.at { self.binary_length(digits, costs) } else { 0.0 };
                done.then_some(digits)
            }
        }
    }

    /// A binary number of other than eight digits (a byte, as user-defined graphics' DATA has them) is less likely.
    fn binary_length(&self, digits: u8, costs: &Costs) -> f32 {
        if digits == 8 { 0.0 } else { costs.binary }
    }
}

/// Where every line starts: its number.
fn start_state() -> State {
    State {
        at: At::Number { cells: 0, digits: 0 },
        command: NONE,
        step: 0,
        depth: 0,
        gap: Gap::Space,
        want: Ty::Any,
        have: Ty::Any,
        apply: None,
        brackets: 0,
        top: Ty::Any,
        compared: false,
        named: false,
        requoted: false,
        at_comma: false,
    }
}

// ---------- The search ----------

/// One way of reading the listing up to a cell: where it is, what it has cost, how it got there.
#[derive(Clone, Copy, Debug)]
struct Node {
    state: State,
    cost: f32,
    /// The node it came from, in the layer before (`u32::MAX` for none).
    prev: u32,
    ch: char,
    why: Why,
    /// A new program line starts at this node's cell.
    starts: bool,
}

/// The characters any cell may be turned into, if the BASIC needs one there that the reader didn't think likely.
fn alphabet(machine: Machine) -> Vec<char> {
    let mut chars: Vec<char> = (b' '..=b'~').map(char::from).filter(|c| !matches!(c, '`' | '{' | '}' | '~' | '|' | '\\' | '@' | '[' | ']' | '_' | '!' | '?' | '&' | '%')).collect();
    if machine == Machine::C64 {
        chars.retain(|c| !c.is_ascii_lowercase() && *c != '\'');
        chars.push('%');
    }
    chars
}

/// What each character costs in a cell: how much worse it fits than the best, and a change from what was read.
fn cell_costs(cell: &Cell, alphabet: &[char], costs: &Costs) -> Vec<(char, f32)> {
    if cell.settled {
        return vec![(cell.read, 0.0)];
    }
    // A character the reader didn't keep fits worse than every one it did.
    let (most, range) = choice_limits();
    let unseen = if cell.choices.len() >= most { cell.choices.last().map_or(costs.unseen, |c| c.1 + 0.25) } else { costs.unseen.max(range) };
    let fitted = |c: char| cell.choices.iter().find(|x| x.0 == c).map_or(if cell.choices.is_empty() && c == cell.read { 0.0 } else { unseen }, |x| x.1);
    // A look-alike's fit counts for less than another character's (printers' glyphs make look-alikes fit about as
    // well as each other), but still counts: a clean reading's look-alikes stay unlikely.
    let worse = |c: char| if c != cell.read && alike(c, cell.read) { fitted(c).min(costs.alike) * costs.alike_scale } else { fitted(c) };
    let read_cost = if cell.choices.iter().any(|x| x.0 == cell.read) || cell.choices.is_empty() { worse(cell.read) } else { 0.0 };
    let mut list: Vec<(char, f32)> = vec![(cell.read, costs.evidence * read_cost)];
    for &c in cell.choices.iter().map(|(c, _)| c).chain(alphabet) {
        if !list.iter().any(|x| x.0 == c) {
            list.push((c, costs.evidence * worse(c) + costs.change));
        }
    }
    list.sort_by(|a, b| a.1.total_cmp(&b.1));
    list
}

/// Corrects a listing: its printed rows in order (every box's, one after another), each `width` cells across (a
/// row's cells past its end are blank). Rows the person has settled are kept as they are, cell by cell.
pub fn correct(rows: &[Vec<Cell>], machine: Machine, width: usize) -> Corrected {
    search(rows, machine, width, None).0
}

/// The search behind `correct`, and what its way of reading costs; `forced` (for tests) makes it read each row as
/// given, to see what that costs.
fn search(rows: &[Vec<Cell>], machine: Machine, width: usize, forced: Option<&[Vec<char>]>) -> (Corrected, f32) {
    let basic = Basic::of(machine);
    let costs = Costs::get();
    let alphabet = alphabet(machine);
    let (margin, beam) = (knob("fix-margin", MARGIN), knob("fix-beam", BEAM as f32) as usize);
    let blank = Cell { read: ' ', choices: Vec::new(), settled: false };
    // The cells in order, each row filled out to the width, with where each row starts.
    let mut cells: Vec<(&Cell, usize, usize)> = Vec::new();
    let mut row_starts = Vec::with_capacity(rows.len());
    for (r, row) in rows.iter().enumerate() {
        row_starts.push(cells.len());
        for column in 0..row.len().max(width) {
            cells.push((row.get(column).unwrap_or(&blank), r, column));
        }
    }
    let start = start_state();
    let lost = |quoted: bool| State { at: At::Lost(quoted), gap: Gap::No, ..start_state() };
    // The first row may carry on a line from before the listing's first box.
    let mut layers: Vec<Vec<Node>> = vec![vec![
        Node { state: start, cost: 0.0, prev: u32::MAX, ch: ' ', why: Why::Number, starts: true },
        Node { state: lost(false), cost: costs.lost, prev: u32::MAX, ch: ' ', why: Why::Lost, starts: false },
    ]];
    let mut next_row = 1;
    let mut successors = Vec::new();
    for (p, &(cell, r, column)) in cells.iter().enumerate() {
        let layer = &layers[p];
        let best = layer.iter().map(|n| n.cost).fold(f32::MAX, f32::min);
        let limit = best + margin;
        let mut choices = cell_costs(cell, &alphabet, &costs);
        if let Some(forced) = forced {
            let wanted = forced.get(r).and_then(|row| row.get(column)).copied().unwrap_or(' ');
            choices.retain(|c| c.0 == wanted);
            if choices.is_empty() {
                choices.push((wanted, costs.evidence * choice_limits().1 + costs.change));
            }
        }
        let mut next: Vec<Node> = Vec::new();
        let mut seen: HashMap<State, usize> = HashMap::new();
        let mut add = |node: Node, next: &mut Vec<Node>| match seen.get(&node.state) {
            Some(&k) if next[k].cost <= node.cost => {}
            Some(&k) => next[k] = node,
            None => {
                seen.insert(node.state, next.len());
                next.push(node);
            }
        };
        for (k, node) in layer.iter().enumerate() {
            for &(c, cost) in &choices {
                if node.cost + cost > limit {
                    break;
                }
                successors.clear();
                basic.step(node.state, c, cell.read, &costs, &mut successors);
                for &(state, extra, why) in &successors {
                    add(Node { state, cost: node.cost + cost + extra, prev: k as u32, ch: c, why, starts: false }, &mut next);
                }
            }
        }
        // Losing the way, kept as read from here: the same from wherever it happens, so only the cheapest counts.
        let read_cost = choices.iter().find(|x| x.0 == cell.read).map_or(0.0, |x| x.1);
        for quoted in [false, true] {
            let inside = |n: &Node| matches!(n.state.at, At::Text(_) | At::Lost(true) | At::Raw(true, _));
            // Not in a line number: a row that can't start with one carries on the line before.
            let can_lose = |n: &Node| !matches!(n.state.at, At::Lost(_) | At::Number { .. });
            if let Some((k, node)) = layer.iter().enumerate().filter(|(_, n)| inside(n) == quoted && can_lose(n)).min_by(|a, b| a.1.cost.total_cmp(&b.1.cost)) {
                let state = lost(quoted ^ (cell.read == '"'));
                add(Node { state, cost: node.cost + read_cost + costs.lost, prev: k as u32, ch: cell.read, why: Why::Lost, starts: false }, &mut next);
            }
        }
        // At a row's start, a new line may begin wherever the one before can end; a line is seldom carried on into
        // a row that looks as if it starts with a line number.
        if next_row < row_starts.len() && row_starts[next_row] == p + 1 {
            let ending: Vec<Node> = next.iter().filter_map(|n| basic.ends(n.state, &costs).map(|e| Node { state: start, cost: n.cost + e, starts: true, ..*n })).collect();
            if numbered_shape(&rows[next_row], machine) {
                for node in &mut next {
                    node.cost += costs.carry;
                }
            }
            if let Some(best_end) = ending.into_iter().min_by(|a, b| a.cost.total_cmp(&b.cost)) {
                add(best_end, &mut next);
            }
            next_row += 1;
        }
        // Only the likelier ways are kept.
        let best = next.iter().map(|n| n.cost).fold(f32::MAX, f32::min);
        next.retain(|n| n.cost <= best + margin);
        if next.len() > beam {
            next.sort_by(|a, b| a.cost.total_cmp(&b.cost));
            next.truncate(beam);
        }
        if next.is_empty() {
            // Nothing could follow (a settled cell nothing allows): start again from here, kept as read.
            let from = layer.iter().enumerate().min_by(|a, b| a.1.cost.total_cmp(&b.1.cost)).map_or(0, |(k, _)| k);
            next.push(Node { state: lost(false), cost: best + costs.lost, prev: from as u32, ch: cell.read, why: Why::Lost, starts: false });
        }
        layers.push(next);
    }
    // Back from the cheapest way that ends a line at the end (or stops part way through one: a box cut short).
    let last = layers.last().map(Vec::as_slice).unwrap_or(&[]);
    let finish = |n: &Node| n.cost + basic.ends(n.state, &costs).unwrap_or(costs.lost);
    let mut at = last.iter().enumerate().min_by(|a, b| finish(a.1).total_cmp(&finish(b.1))).map(|(k, _)| k);
    let total = at.map_or(0.0, |k| finish(&last[k]));
    let mut picked: Vec<(char, Why, bool)> = vec![(' ', Why::Kept, false); cells.len()];
    let mut began = 0;
    for p in (1..layers.len()).rev() {
        let Some(k) = at else { break };
        let node = layers[p][k];
        picked[p - 1] = (node.ch, node.why, node.starts);
        if p == 1 {
            began = node.prev;
        }
        at = (node.prev != u32::MAX).then_some(node.prev as usize);
    }
    // A keyword's letters are known to be one once it ends.
    let mut word = None;
    for pick in picked.iter_mut().rev() {
        match pick.1 {
            Why::Keyword(k) => word = Some(k),
            Why::Partial => pick.1 = word.map_or(Why::Kept, Why::Keyword),
            _ => word = None,
        }
    }
    let mut out = Corrected { rows: rows.iter().map(|r| r.iter().map(|c| c.read).collect()).collect(), ..Corrected::default() };
    out.unfinished = last.iter().enumerate().min_by(|a, b| finish(a.1).total_cmp(&finish(b.1))).is_some_and(|(_, n)| basic.ends(n.state, &costs).is_none());
    // The first row starts a line unless the way taken carried on a line from before it.
    if !cells.is_empty() && began == 0 {
        out.starts.push(0);
    }
    out.whys = row_starts.iter().enumerate().map(|(r, &start)| picked[start..row_starts.get(r + 1).copied().unwrap_or(picked.len())].iter().map(|p| p.1).collect()).collect();
    for (p, &(ch, why, starts)) in picked.iter().enumerate() {
        let (cell, r, column) = cells[p];
        // A new line is marked on the node after a row's last cell.
        if starts && let Some(next) = row_starts.iter().position(|&s| s == p + 1) {
            out.starts.push(next);
        }
        if why == Why::Lost {
            out.unfollowed.push((r, column));
        }
        if ch != cell.read {
            let row = &mut out.rows[r];
            while row.len() <= column {
                row.push(' ');
            }
            row[column] = ch;
            out.changes.push(Change { row: r, column, was: cell.read, now: ch, why: basic.reason(why, cell.read) });
        }
    }
    (out, total)
}

/// What reading rows as `text` costs, as the corrector counts it, and whether it follows the BASIC (for tests).
#[cfg(test)]
fn cost_of(rows: &[Vec<Cell>], machine: Machine, width: usize, text: &[String]) -> (f32, bool) {
    let forced: Vec<Vec<char>> = text.iter().map(|t| t.chars().collect()).collect();
    let (corrected, cost) = search(rows, machine, width, Some(&forced));
    (cost, corrected.unfollowed.is_empty() && !corrected.unfinished)
}

/// Whether a row, as read, could start with a line number (a digit read as a letter counts, if a digit was nearly
/// as likely): carrying a line on into such a row is unlikely.
fn numbered_shape(row: &[Cell], machine: Machine) -> bool {
    let digit = |k: usize| row.get(k).is_some_and(|c| c.read.is_ascii_digit() || c.choices.iter().any(|(ch, worse)| ch.is_ascii_digit() && *worse <= 1.5));
    let blank = |k: usize| row.get(k).is_none_or(|c| c.read == ' ');
    match machine {
        Machine::Spectrum => {
            let first = (0..4).find(|&k| !blank(k));
            first.is_some_and(|f| (f..4).all(digit)) && blank(4)
        }
        Machine::C64 => {
            let digits = (0..6).take_while(|&k| digit(k)).count();
            digits > 0 && blank(digits)
        }
    }
}

impl Basic {
    /// Why a character was changed, in words.
    fn reason(&self, why: Why, was: char) -> String {
        let because = match why {
            Why::Number => tr("a line number is all digits").to_string(),
            Why::Keyword(k) => tf!("it's part of the keyword {}", self.words[usize::from(k)].text.iter().collect::<String>()),
            Why::Colon => tr("a colon goes between two statements").to_string(),
            Why::Binary => tr("only 0 and 1 can follow BIN").to_string(),
            Why::Digit => tr("only a number can stand here").to_string(),
            Why::Name => tr("it's part of a variable's name").to_string(),
            Why::Space => tr("the listing puts a space each side of a keyword").to_string(),
            Why::Sign | Why::Choice => tr("the BASIC needs a sign here").to_string(),
            Why::Quote => tr("a string starts or ends here").to_string(),
            Why::Kept | Why::Lost | Why::Partial => tr("the BASIC needs it here").to_string(),
        };
        tf!("Read as '{was}', but {because}.")
    }
}

/// Whether a program line follows the machine's BASIC as the corrector knows it: `None` if it does, else the
/// column where it stops following it.
pub fn unfollowed(line: &str, machine: Machine) -> Option<usize> {
    // Limoniter's listings write the codes a line holds as `{INK 2}`: they aren't printed, so they're left out here
    // (outside strings), each column counted from where it was in the line.
    let mut cells: Vec<Cell> = Vec::new();
    let mut columns: Vec<usize> = Vec::new();
    let (chars, mut quoted, mut k) = (line.chars().collect::<Vec<_>>(), false, 0);
    while k < chars.len() {
        if chars[k] == '{'
            && !quoted
            && let Some(end) = chars[k..].iter().position(|&c| c == '}')
        {
            k += end + 1;
            continue;
        }
        quoted ^= chars[k] == '"';
        cells.push(Cell { read: chars[k], choices: Vec::new(), settled: true });
        columns.push(k);
        k += 1;
    }
    let at = |column: usize| columns.get(column).copied().unwrap_or(chars.len());
    let width = cells.len().max(1);
    let corrected = correct(&[cells], machine, width);
    if corrected.starts.first() != Some(&0) {
        return Some(0);
    }
    corrected.unfollowed.first().map(|&(_, column)| at(column)).or(corrected.unfinished.then_some(chars.len()))
}

#[cfg(test)]
#[path = "paper_fix_tests.rs"]
mod tests;
