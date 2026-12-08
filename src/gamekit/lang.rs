//! The rules language: English-like text that becomes the kit's rules (`rules.rs`), with plain-English errors.
//! GAMEKIT-LANGUAGE.md is its description. `parse` reads text against a game's names; `print` writes a game's rules
//! as text (the ready-made rules are shown this way); `highlight` and `help` serve the designer's Rules tab.

use super::game::Game;
use super::rules::*;
use crate::i18n::{tf, tr};

/// A problem in the text: where, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    /// 0-based line.
    pub line: usize,
    /// Characters from the start of the line.
    pub start: usize,
    pub end: usize,
    pub message: String,
    /// A warning doesn't stop the rules being used.
    pub warning: bool,
    /// What to put in place of `start..end` to mend it (a name that was nearly right).
    pub fix: Option<String>,
}

/// Whether the token that starts at `at` is a text in quotes.
fn quoted_at(toks: &[Tok], at: usize) -> bool {
    toks.iter().any(|t| t.start == at && t.kind == TokKind::Str)
}

/// Marks, inside a message, the replacement that mends it; `diag` takes it out into `Diag::fix`.
const FIX_MARK: char = '\u{1}';

/// A problem from a message that may carry a replacement after `FIX_MARK`; `quoted` says the text it replaces is in quotes.
fn diag(line: usize, start: usize, end: usize, message: String, warning: bool, quoted: bool) -> Diag {
    match message.split_once(FIX_MARK) {
        Some((m, f)) => {
            let fix = if quoted || f.contains(char::is_whitespace) { format!("\"{f}\"") } else { f.to_string() };
            Diag { line, start, end, message: m.to_string(), warning, fix: Some(fix) }
        }
        None => Diag { line, start, end, message, warning, fix: None },
    }
}

/// The names the text can use, taken from the game.
#[derive(Clone, Debug, Default)]
pub struct Context {
    pub counters: Vec<String>,
    pub rooms: Vec<String>,
    pub tiles: Vec<String>,
    pub actors: Vec<String>,
    pub states: Vec<String>,
    pub sounds: Vec<String>,
}

/// Sounds every game has a name for (the ready-made rules use them).
pub const BUILT_IN_SOUNDS: [&str; 8] = ["collect", "exit opens", "extra life", "jump", "land", "die", "hurt", "win"];

impl Context {
    pub fn of(g: &Game) -> Context {
        let mut sounds: Vec<String> = BUILT_IN_SOUNDS.iter().map(|s| (*s).to_string()).collect();
        for r in &g.releases {
            for (name, _) in &r.sounds {
                if !sounds.contains(name) {
                    sounds.push(name.clone());
                }
            }
        }
        Context {
            counters: g.counters.iter().map(|c| c.name.clone()).collect(),
            rooms: g.rooms.iter().map(|r| r.name.clone()).collect(),
            tiles: g.kinds.iter().map(|k| k.name.clone()).collect(),
            actors: g.actor_kinds.iter().map(|k| k.name.clone()).collect(),
            states: g.states.iter().map(|s| s.name.clone()).collect(),
            sounds,
        }
    }
}

/// Every rule of a game, by where it belongs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleSet {
    pub game: Vec<Rule>,
    pub rooms: Vec<Vec<Rule>>,
    pub tiles: Vec<Vec<Rule>>,
    pub actors: Vec<Vec<Rule>>,
}

impl RuleSet {
    pub fn of(g: &Game) -> RuleSet {
        RuleSet { game: g.rules.clone(), rooms: g.rooms.iter().map(|r| r.rules.clone()).collect(), tiles: g.kinds.iter().map(|k| k.rules.clone()).collect(), actors: g.actor_kinds.iter().map(|k| k.rules.clone()).collect() }
    }
    /// Puts the rules into the game, replacing what it had.
    pub fn apply(self, g: &mut Game) {
        g.rules = self.game;
        for (r, rules) in g.rooms.iter_mut().zip(self.rooms) {
            r.rules = rules;
        }
        for (k, rules) in g.kinds.iter_mut().zip(self.tiles) {
            k.rules = rules;
        }
        for (k, rules) in g.actor_kinds.iter_mut().zip(self.actors) {
            k.rules = rules;
        }
    }
}

// ---------- Words ----------

/// What each ability is called in the text: the verb it is switched on with, the name of its value, its value when
/// "on" without a number.
struct AbilityWords {
    ability: Ability,
    on: &'static str,
    off: [&'static str; 2],
    value: &'static str,
    default: i32,
    /// "at speed N" after the on-form.
    speed: bool,
}

const ABILITY_WORDS: [AbilityWords; 7] = [
    AbilityWords { ability: Ability::Fly, on: "can fly", off: ["can't fly", "cannot fly"], value: "fly speed", default: 2, speed: true },
    AbilityWords { ability: Ability::DoubleJump, on: "can double jump", off: ["can't double jump", "cannot double jump"], value: "double jumps", default: 1, speed: false },
    AbilityWords { ability: Ability::Invincible, on: "is invincible", off: ["is not invincible", "isn't invincible"], value: "invincibility", default: 1, speed: false },
    AbilityWords { ability: Ability::WalkSpeed, on: "can walk", off: ["can't walk", "cannot walk"], value: "walk speed", default: 2, speed: false },
    AbilityWords { ability: Ability::JumpHeight, on: "can jump", off: ["can't jump", "cannot jump"], value: "jump height", default: 100, speed: false },
    AbilityWords { ability: Ability::SlowFall, on: "can slow fall", off: ["can't slow fall", "cannot slow fall"], value: "slow fall speed", default: 1, speed: true },
    AbilityWords { ability: Ability::Climb, on: "can climb", off: ["can't climb", "cannot climb"], value: "climbing", default: 1, speed: false },
];

fn words_of(a: Ability) -> &'static AbilityWords {
    &ABILITY_WORDS[a.index()]
}

/// Words that start a line of their own kind.
const SECTION_WORDS: [&str; 10] = ["game", "room", "tile", "item", "power-up", "powerup", "actor", "enemy", "state", "thing"];
const RULE_WORDS: [&str; 3] = ["when", "every", "while"];

/// Every word the language uses, for colouring and completion.
pub const KEYWORDS: &[&str] = &[
    "when", "every", "while", "if", "and", "game", "room", "tile", "item", "power-up", "actor", "enemy", "state", "set", "to", "add", "take", "from", "open", "close", "the", "exit", "doors", "change", "cell", "collect", "remove", "it", "send", "player", "at", "play", "sound", "music", "show", "start", "stop", "timer", "for", "flash", "border", "colour", "lose", "a", "life", "complete", "win", "ticks", "seconds", "touched", "reaches", "falls", "all", "pickups", "are", "collected", "chance", "of", "in", "becomes", "is", "can", "speed", "move", "walk", "turn", "round", "around", "face", "forward", "towards", "away", "between", "its", "patrol", "points", "blocked", "ahead", "floor", "within", "level", "with", "left", "right", "up", "down",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TokKind {
    Word,
    Str,
    Num,
    Sym,
    Comment,
    Bad,
}

#[derive(Clone, Debug)]
pub struct Tok {
    pub kind: TokKind,
    /// Lower case for words; the text itself for strings.
    pub text: String,
    pub start: usize,
    pub end: usize,
    pub num: i64,
}

/// Splits a line into words, numbers, quoted names, symbols and a comment. Never fails: odd characters are `Bad`.
pub fn lex(line: &str) -> Vec<Tok> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let start = i;
        if c.is_whitespace() {
            i += 1;
        } else if c == '#' {
            out.push(Tok { kind: TokKind::Comment, text: chars[i..].iter().collect(), start, end: chars.len(), num: 0 });
            break;
        } else if c == '"' {
            i += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '"' {
                    closed = true;
                    i += 1;
                    break;
                }
                s.push(chars[i]);
                i += 1;
            }
            out.push(Tok { kind: if closed { TokKind::Str } else { TokKind::Bad }, text: if closed { s } else { format!("\"{s}") }, start, end: i, num: 0 });
        } else if c.is_ascii_digit() || (c == '-' && chars.get(i + 1).is_some_and(char::is_ascii_digit)) {
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            out.push(Tok { kind: TokKind::Num, num: text.parse().unwrap_or(i64::MAX), text, start, end: i });
        } else if c.is_alphabetic() || c == '_' || c == '\'' {
            i += 1;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '\'' || (chars[i] == '-' && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric()))) {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect::<String>().to_lowercase();
            out.push(Tok { kind: TokKind::Word, text, start, end: i, num: 0 });
        } else if matches!(c, '<' | '>' | '!') && chars.get(i + 1) == Some(&'=') {
            i += 2;
            out.push(Tok { kind: TokKind::Sym, text: chars[start..i].iter().collect(), start, end: i, num: 0 });
        } else if matches!(c, ':' | ',' | '=' | '<' | '>' | '%') {
            i += 1;
            out.push(Tok { kind: TokKind::Sym, text: c.to_string(), start, end: i, num: 0 });
        } else {
            i += 1;
            out.push(Tok { kind: TokKind::Bad, text: c.to_string(), start, end: i, num: 0 });
        }
    }
    out
}

// ---------- Names ----------

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.to_lowercase().chars().collect(), b.to_lowercase().chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let old = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != cb)).min(row[j] + 1).min(row[j + 1] + 1);
            prev = old;
        }
    }
    row[b.len()]
}

/// The name in the list nearest to this one, if it is near enough to be a typing slip.
pub fn closest(name: &str, list: &[String]) -> Option<String> {
    let best = list.iter().min_by_key(|n| distance(name, n))?;
    (distance(name, best) <= (name.chars().count() / 3).max(2)).then(|| best.clone())
}

fn find(list: &[String], name: &str) -> Option<usize> {
    list.iter().position(|n| n.eq_ignore_ascii_case(name))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Named {
    Room,
    Tile,
    Actor,
    State,
    Counter,
    Sound,
}

fn no_such(kind: Named, name: &str, list: &[String]) -> String {
    let base = match kind {
        Named::Room => tf!("There's no room called '{name}'."),
        Named::Tile => tf!("There's no tile kind called '{name}'."),
        Named::Actor => tf!("There's no actor kind called '{name}'."),
        Named::State => tf!("There's no player state called '{name}'."),
        Named::Counter => tf!("There's no counter called '{name}'."),
        Named::Sound => tf!("There's no sound called '{name}'."),
    };
    match closest(name, list) {
        Some(s) => format!("{base} {}{FIX_MARK}{s}", tf!("Did you mean '{s}'?")),
        None if list.is_empty() => base,
        None => {
            let all = list.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
            format!("{base} {}", tf!("This game has: {all}."))
        }
    }
}

// ---------- The parser ----------

struct E {
    start: usize,
    end: usize,
    message: String,
}

type R<T> = Result<T, E>;

struct Cur<'a> {
    t: &'a [Tok],
    i: usize,
    /// Where the line ends (an error at the end points here).
    eol: usize,
}

impl<'a> Cur<'a> {
    fn new(t: &'a [Tok], eol: usize) -> Cur<'a> {
        Cur { t, i: 0, eol }
    }
    fn at_end(&self) -> bool {
        self.i >= self.t.len()
    }
    fn peek(&self) -> Option<&'a Tok> {
        self.t.get(self.i)
    }
    fn here(&self) -> (usize, usize) {
        match self.t.get(self.i) {
            Some(t) => (t.start, t.end),
            None => (self.eol, self.eol + 1),
        }
    }
    fn err<T>(&self, message: String) -> R<T> {
        let (start, end) = self.here();
        Err(E { start, end, message })
    }
    /// Takes the words of a pattern in turn: "?the" is optional, "a/the" is either. Nothing is taken on a miss.
    fn phrase(&mut self, pattern: &str) -> bool {
        let save = self.i;
        for part in pattern.split(' ') {
            let (optional, part) = match part.strip_prefix('?') {
                Some(p) => (true, p),
                None => (false, part),
            };
            let ok = self.peek().is_some_and(|t| matches!(t.kind, TokKind::Word | TokKind::Sym) && part.split('/').any(|alt| alt == t.text));
            if ok {
                self.i += 1;
            } else if !optional {
                self.i = save;
                return false;
            }
        }
        true
    }
    fn the(&mut self) {
        self.phrase("?the");
    }
    fn number(&mut self) -> R<u16> {
        match self.peek() {
            Some(t) if t.kind == TokKind::Num => {
                let v = t.num;
                if v < 0 {
                    return self.err(tr("A negative number doesn't fit here: say 'take' to subtract.").to_string());
                }
                if v > 65535 {
                    return self.err(tf!("{} is too big: numbers go up to 65535.", t.text));
                }
                self.i += 1;
                Ok(v as u16)
            }
            _ => self.err(tr("I expected a number here.").to_string()),
        }
    }
    fn signed(&mut self) -> R<i16> {
        match self.peek() {
            Some(t) if t.kind == TokKind::Num => {
                if !(-32768..=32767).contains(&t.num) {
                    return self.err(tf!("{} is too big: places go from -32768 to 32767.", t.text));
                }
                self.i += 1;
                Ok(t.num as i16)
            }
            _ => self.err(tr("I expected a number here.").to_string()),
        }
    }
    fn byte(&mut self, most: u16) -> R<u8> {
        let (s, e) = self.here();
        let v = self.number()?;
        if v > most {
            return Err(E { start: s, end: e, message: tf!("{v} is too big here: the most is {most}.") });
        }
        Ok(v as u8)
    }
    fn string(&mut self, what: &str) -> R<String> {
        match self.peek() {
            Some(t) if t.kind == TokKind::Str => {
                self.i += 1;
                Ok(t.text.clone())
            }
            _ => self.err(tf!("I expected {what} in quotes here, like \"name\".")),
        }
    }
    fn named(&mut self, kind: Named, list: &[String], what: &str) -> R<u16> {
        let (s, e) = self.here();
        let name = self.string(what)?;
        match find(list, &name) {
            Some(i) => Ok(i as u16),
            None => Err(E { start: s, end: e, message: no_such(kind, &name, list) }),
        }
    }
    /// A counter: a quoted name, or its words as they are (the longest name that fits).
    fn counter(&mut self, cx: &Context) -> R<u8> {
        if self.peek().is_some_and(|t| t.kind == TokKind::Str) {
            return self.named(Named::Counter, &cx.counters, "a counter's name").map(|n| n as u8);
        }
        let mut best: Option<(usize, usize)> = None;
        for (n, name) in cx.counters.iter().enumerate() {
            let words: Vec<String> = name.split_whitespace().map(str::to_lowercase).collect();
            let fits = !words.is_empty() && words.iter().enumerate().all(|(k, w)| self.t.get(self.i + k).is_some_and(|t| t.kind == TokKind::Word && t.text == *w));
            if fits && best.is_none_or(|(_, len)| words.len() > len) {
                best = Some((n, words.len()));
            }
        }
        if let Some((n, len)) = best {
            self.i += len;
            return Ok(n as u8);
        }
        let word = self.peek().map(|t| t.text.clone()).unwrap_or_default();
        if word.is_empty() || self.peek().is_some_and(|t| t.kind != TokKind::Word) {
            return self.err(tr("I expected the name of a counter here (like score or lives).").to_string());
        }
        self.err(no_such(Named::Counter, &word, &cx.counters))
    }
    /// How long: "10 seconds" or "100 ticks".
    fn duration(&mut self) -> R<u16> {
        let (s, e) = self.here();
        let n = self.number()?;
        let ticks = if self.phrase("second/seconds") {
            u32::from(n) * 50
        } else if self.phrase("tick/ticks") {
            u32::from(n)
        } else {
            return self.err(tr("Say how long: '10 seconds' or '100 ticks'.").to_string());
        };
        if ticks > 65535 {
            return Err(E { start: s, end: e, message: tf!("{n} seconds is too long: the most is 1310 seconds (65535 ticks).") });
        }
        Ok(ticks as u16)
    }
    fn finish(&self, after: &str) -> R<()> {
        if self.at_end() {
            return Ok(());
        }
        let w = self.peek().map(|t| t.text.clone()).unwrap_or_default();
        self.err(tf!("I didn't expect '{w}' after {after}. Separate actions with commas and conditions with 'and'."))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scope {
    Game,
    Room(usize),
    Tile(usize),
    Actor(usize),
    /// Rules of a player state: the game's, with the state asked first.
    State(usize),
}

fn compare(c: &mut Cur) -> Option<Cmp> {
    for (pat, cmp) in [("is at least", Cmp::Ge), (">=", Cmp::Ge), ("is at most", Cmp::Le), ("<=", Cmp::Le), ("is more/greater than", Cmp::Gt), ("is above", Cmp::Gt), (">", Cmp::Gt), ("is less than", Cmp::Lt), ("is below", Cmp::Lt), ("<", Cmp::Lt), ("is not", Cmp::Ne), ("isn't", Cmp::Ne), ("!=", Cmp::Ne), ("is", Cmp::Eq), ("=", Cmp::Eq)] {
        if c.phrase(pat) {
            return Some(cmp);
        }
    }
    None
}

fn cmp_words(c: Cmp) -> &'static str {
    match c {
        Cmp::Eq => "is",
        Cmp::Ne => "is not",
        Cmp::Lt => "is below",
        Cmp::Le => "is at most",
        Cmp::Gt => "is above",
        Cmp::Ge => "is at least",
    }
}

/// The actor words belong in an actor kind's section.
fn actor_only(c: &Cur, scope: Scope, from: usize, what: &str) -> R<()> {
    if matches!(scope, Scope::Actor(_)) {
        return Ok(());
    }
    let (start, end) = (c.t.get(from).map_or(0, |t| t.start), c.t.get(c.i.saturating_sub(1)).map_or(1, |t| t.end));
    Err(E { start, end, message: tf!("'{what}' is about one actor, so it belongs in an actor kind's section, like: actor \"Walker\".") })
}

fn cond(c: &mut Cur, cx: &Context, scope: Scope) -> R<Cond> {
    c.the();
    let from = c.i;
    if c.phrase("it is blocked ahead") || c.phrase("blocked ahead") {
        actor_only(c, scope, from, "blocked ahead")?;
        return Ok(Cond::BlockedAhead);
    }
    if c.phrase("there is no floor ahead") || c.phrase("it has no floor ahead") || c.phrase("no floor ahead") {
        actor_only(c, scope, from, "no floor ahead")?;
        return Ok(Cond::NoFloorAhead);
    }
    if c.phrase("player is within") {
        let n = c.byte(255)?;
        actor_only(c, scope, from, "the player is within")?;
        return Ok(Cond::PlayerWithin(n));
    }
    if c.phrase("player is level with it") {
        actor_only(c, scope, from, "the player is level with it")?;
        return Ok(Cond::PlayerLevel);
    }
    if c.phrase("exit is open") {
        return Ok(Cond::ExitOpen);
    }
    if c.phrase("exit is closed/shut") {
        return Ok(Cond::ExitClosed);
    }
    if c.phrase("in room") || c.phrase("room is") {
        return c.named(Named::Room, &cx.rooms, "a room's name").map(Cond::InRoom);
    }
    // A chance: "25% chance", "a chance of 64 in 256".
    if c.peek().is_some_and(|t| t.kind == TokKind::Num) && c.t.get(c.i + 1).is_some_and(|t| t.text == "%") {
        let (s, e) = c.here();
        let n = c.number()?;
        c.phrase("%");
        if !c.phrase("chance") {
            return c.err(tr("After a percentage I expected the word 'chance'.").to_string());
        }
        if n > 100 {
            return Err(E { start: s, end: e, message: tr("A chance can't be more than 100%.").to_string() });
        }
        return Ok(Cond::Chance(((u32::from(n) * 256 + 50) / 100).min(255) as u8));
    }
    if c.phrase("?there ?is ?a chance of") {
        let n = c.byte(255)?;
        if !c.phrase("in") || c.number()? != 256 {
            return c.err(tr("Write a chance as 'a chance of 64 in 256', or as '25% chance'.").to_string());
        }
        return Ok(Cond::Chance(n));
    }
    if c.phrase("player/it") {
        if c.phrase("is") {
            if c.peek().is_some_and(|t| t.kind == TokKind::Str) {
                return c.named(Named::State, &cx.states, "a player state's name").map(|n| Cond::InState(n as u8));
            }
            c.i -= 1;
        }
        for w in &ABILITY_WORDS {
            if c.phrase(w.on) {
                return Ok(Cond::AbilityOn(w.ability));
            }
            if c.phrase(w.off[0]) || c.phrase(w.off[1]) {
                return Ok(Cond::AbilityOff(w.ability));
            }
        }
        return c.err(tr("I don't know that about the player. Try 'player can fly', 'player is invincible' or 'player is \"Big\"'.").to_string());
    }
    let var = c.counter(cx)?;
    let Some(cmp) = compare(c) else {
        return c.err(tr("After a counter I expected 'is', 'is at least', 'is below' and so on, then a number.").to_string());
    };
    let value = i32::from(c.number()?);
    Ok(Cond::Var { var, cmp, value })
}

/// Conditions joined by 'and'.
fn conds(toks: &[Tok], eol: usize, cx: &Context, scope: Scope) -> R<Vec<Cond>> {
    let mut out = Vec::new();
    let mut groups: Vec<&[Tok]> = Vec::new();
    let mut from = 0;
    for (i, t) in toks.iter().enumerate() {
        if t.kind == TokKind::Word && t.text == "and" {
            groups.push(&toks[from..i]);
            from = i + 1;
        }
    }
    groups.push(&toks[from..]);
    for g in groups {
        let mut c = Cur::new(g, g.first().map_or(eol, |t| t.start));
        if g.is_empty() {
            return Err(E { start: eol.saturating_sub(1), end: eol + 1, message: tr("There's a condition missing next to 'and' or 'if'.").to_string() });
        }
        out.push(cond(&mut c, cx, scope)?);
        c.finish(tr("a condition"))?;
    }
    Ok(out)
}

fn event(c: &mut Cur, cx: &Context, scope: Scope) -> R<Event> {
    // every 5 ticks / every second
    if c.phrase("every") {
        let n = if c.peek().is_some_and(|t| t.kind == TokKind::Num) {
            let (s, e) = c.here();
            let n = c.number()?;
            let ticks = if c.phrase("second/seconds") {
                u32::from(n) * 50
            } else if c.phrase("tick/ticks") {
                u32::from(n)
            } else {
                return c.err(tr("Say how often: 'every 10 ticks' or 'every 2 seconds'.").to_string());
            };
            if ticks == 0 || ticks > 65535 {
                return Err(E { start: s, end: e, message: tr("'every' needs a number of ticks from 1 to 65535.").to_string() });
            }
            ticks as u16
        } else if c.phrase("tick") {
            1
        } else if c.phrase("second") {
            50
        } else {
            return c.err(tr("Say how often: 'every 10 ticks', 'every tick' or 'every 2 seconds'.").to_string());
        };
        return Ok(Event::Every(n));
    }
    for (pat, ev) in [
        ("the game starts", Event::GameStart),
        ("game starts", Event::GameStart),
        ("a/the room is entered", Event::RoomEntered),
        ("a/the room is completed", Event::RoomComplete),
        ("all ?the pickups are collected", Event::AllPickupsCollected),
        ("the player lands", Event::Landed),
        ("landing", Event::Landed),
        ("the player falls too far", Event::FellTooFar),
        ("a fall is too far", Event::FellTooFar),
        ("the player jumps", Event::Jumped),
        ("jumping", Event::Jumped),
        ("the player dies", Event::Died),
        ("dying", Event::Died),
    ] {
        if c.phrase(pat) {
            return Ok(ev);
        }
    }
    if c.phrase("touched") || c.phrase("it is touched") || c.phrase("?the player touches it") {
        return match scope {
            Scope::Tile(_) => Ok(Event::TileTouched),
            Scope::Actor(_) => Ok(Event::ActorTouched),
            _ => Err(E { start: c.t[c.i.saturating_sub(1)].start, end: c.t[c.i.saturating_sub(1)].end, message: tr("'touched' only makes sense in a tile or an actor kind's section, like: tile \"Ice\".").to_string() }),
        };
    }
    if c.phrase("timer") {
        let (s, e) = c.here();
        let n = c.number()?;
        if n == 0 || usize::from(n) > MAX_TIMERS {
            return Err(E { start: s, end: e, message: tf!("There are timers 1 to {MAX_TIMERS}.") });
        }
        if !c.phrase("runs out") {
            return c.err(tr("I expected 'runs out' after the timer's number.").to_string());
        }
        return Ok(Event::TimerExpired((n - 1) as u8));
    }
    let var = match c.counter(cx) {
        Ok(v) => v,
        Err(e) => {
            let w = c.peek().map(|t| t.text.clone()).unwrap_or_default();
            if c.peek().is_some_and(|t| t.kind == TokKind::Word) && !cx.counters.is_empty() && closest(&w, &cx.counters).is_none() {
                return c.err(tf!("I don't know the event '{w}'. Try: the game starts, a room is entered, all pickups are collected, touched, the player jumps, a counter reaches 10, timer 1 runs out, every 5 ticks."));
            }
            return Err(e);
        }
    };
    if c.phrase("reaches") {
        return Ok(Event::VarAtLeast { var, value: i32::from(c.number()?) });
    }
    if c.phrase("falls to") {
        return Ok(Event::VarAtMost { var, value: i32::from(c.number()?) });
    }
    c.err(tr("After a counter I expected 'reaches' or 'falls to', then a number.").to_string())
}

/// "for 10 seconds" after an ability, if present.
fn maybe_for(c: &mut Cur) -> R<Option<u16>> {
    if c.phrase("for") {
        return c.duration().map(Some);
    }
    Ok(None)
}

fn ability_action(c: &mut Cur) -> R<Option<Action>> {
    let make = |ability, value: i32, ticks: Option<u16>| Some(match ticks {
        Some(ticks) => Action::AbilityFor { ability, value, ticks },
        None => Action::SetAbility { ability, value },
    });
    for w in &ABILITY_WORDS {
        if c.phrase(w.on) {
            let mut value = w.default;
            if w.speed && c.phrase("at speed") {
                value = i32::from(c.number()?);
            }
            let ticks = maybe_for(c)?;
            return Ok(make(w.ability, value, ticks));
        }
        if c.phrase(w.off[0]) || c.phrase(w.off[1]) {
            let ticks = maybe_for(c)?;
            return Ok(make(w.ability, 0, ticks));
        }
    }
    Ok(None)
}

fn action(c: &mut Cur, cx: &Context, scope: Scope, warn: &mut Vec<(usize, usize, String)>) -> R<Action> {
    let (s0, _) = c.here();
    let first_tok = c.i;
    let touched_only = |c: &Cur, what: &str, warn: &mut Vec<(usize, usize, String)>| {
        if matches!(scope, Scope::Game | Scope::Room(_) | Scope::State(_)) {
            warn.push((s0, c.t[c.i - 1].end, tf!("'{what}' works on the thing that was touched, so it belongs in a tile or actor section.")));
        }
    };
    if c.phrase("set") {
        let var = c.counter(cx)?;
        if !c.phrase("to") {
            return c.err(tr("I expected 'to' here, like: set air to 240.").to_string());
        }
        return Ok(Action::Set { var, value: i32::from(c.number()?) });
    }
    if c.phrase("take") {
        let by = i32::from(c.number()?);
        if !c.phrase("from") {
            return c.err(tr("I expected 'from' here, like: take 1 from fuel.").to_string());
        }
        return Ok(Action::Add { var: c.counter(cx)?, by: -by });
    }
    if c.phrase("add") {
        if c.peek().is_some_and(|t| t.kind == TokKind::Num) {
            let by = i32::from(c.number()?);
            if !c.phrase("to") {
                return c.err(tr("I expected 'to' here, like: add 100 to score.").to_string());
            }
            return Ok(Action::Add { var: c.counter(cx)?, by });
        }
        if c.phrase("a/an") || c.peek().is_some_and(|t| t.kind == TokKind::Str) {
            let kind = c.named(Named::Actor, &cx.actors, "an actor kind's name")? as u8;
            if !c.phrase("at") {
                return c.err(tr("I expected 'at' and a place here, like: add a \"Bat\" at 100,40.").to_string());
            }
            let x = c.signed()?;
            c.phrase(",");
            let y = c.signed()?;
            return Ok(Action::AddActor { kind, x, y });
        }
        let from = c.counter(cx)?;
        if !c.phrase("to") {
            return c.err(tr("I expected 'to' here, like: add air to score.").to_string());
        }
        return Ok(Action::AddVar { to: c.counter(cx)?, from });
    }
    if c.phrase("?the player's") {
        // player's walk speed is 3 [for 5 seconds]
        for w in &ABILITY_WORDS {
            if c.phrase(w.value) {
                if !c.phrase("is/=") {
                    return c.err(tr("I expected 'is' and a number here.").to_string());
                }
                let value = i32::from(c.number()?);
                return Ok(match maybe_for(c)? {
                    Some(ticks) => Action::AbilityFor { ability: w.ability, value, ticks },
                    None => Action::SetAbility { ability: w.ability, value },
                });
            }
        }
        return c.err(tr("I don't know that value of the player. Try: walk speed, jump height, fly speed, double jumps.").to_string());
    }
    if c.phrase("?the player") {
        if c.phrase("becomes/is") {
            if c.peek().is_some_and(|t| t.kind == TokKind::Str) {
                return Ok(Action::SetState(c.named(Named::State, &cx.states, "a player state's name")? as u8));
            }
            c.i -= 1;
        }
        if let Some(a) = ability_action(c)? {
            return Ok(a);
        }
        return c.err(tr("I don't know what the player does there. Try 'player can fly for 10 seconds', 'player is invincible' or 'player becomes \"Big\"'.").to_string());
    }
    if c.phrase("open ?the exit") {
        return Ok(Action::OpenExit);
    }
    if c.phrase("close/shut ?the exit") {
        return Ok(Action::CloseExit);
    }
    if c.phrase("open ?the doors") {
        return Ok(Action::OpenDoors);
    }
    if c.phrase("change ?the cell to") {
        touched_only(c, "change the cell", warn);
        return Ok(Action::ChangeTile { at: Where::Touched, kind: c.named(Named::Tile, &cx.tiles, "a tile kind's name")? as u8 });
    }
    if c.phrase("change cell") {
        let (s, e) = c.here();
        let col = c.number()?;
        c.phrase(",");
        let row = c.number()?;
        if col >= super::game::ROOM_W as u16 || row >= super::game::ROOM_H as u16 {
            return Err(E { start: s, end: c.here().0.max(e), message: tf!("A room has columns 0 to {} and rows 0 to {}.", super::game::ROOM_W - 1, super::game::ROOM_H - 1) });
        }
        if !c.phrase("to") {
            return c.err(tr("I expected 'to' and a tile kind here, like: change cell 3,4 to \"Solid\".").to_string());
        }
        return Ok(Action::ChangeTile { at: Where::At { col: col as u8, row: row as u8 }, kind: c.named(Named::Tile, &cx.tiles, "a tile kind's name")? as u8 });
    }
    if c.phrase("collect it") {
        touched_only(c, "collect it", warn);
        return Ok(Action::Collect);
    }
    if c.phrase("remove it") {
        touched_only(c, "remove it", warn);
        return Ok(Action::RemoveActor);
    }
    if c.phrase("send ?the player to") {
        let room = c.named(Named::Room, &cx.rooms, "a room's name")?;
        if !c.phrase("at") {
            return c.err(tr("I expected 'at' and a place here, like: send the player to \"Cellar\" at 16,136.").to_string());
        }
        let x = c.signed()?;
        c.phrase(",");
        let y = c.signed()?;
        return Ok(Action::Teleport { room, x, y });
    }
    if c.phrase("play ?the sound") || c.phrase("play ?the music") {
        let music = c.t[c.i - 1].text == "music";
        let (s, e) = c.here();
        let name = c.string("the name of a sound")?;
        if !music && !cx.sounds.is_empty() && find(&cx.sounds, &name).is_none() {
            warn.push((s, e, no_such(Named::Sound, &name, &cx.sounds)));
        }
        return Ok(if music { Action::PlayMusic(name) } else { Action::PlaySound(name) });
    }
    if c.phrase("show") {
        let (s, e) = c.here();
        let text = c.string("the message")?;
        if text.len() > 60 {
            return Err(E { start: s, end: e, message: tr("A message can be up to 60 letters long.").to_string() });
        }
        return Ok(Action::Message(text));
    }
    if c.phrase("start timer") {
        let (s, e) = c.here();
        let n = c.number()?;
        if n == 0 || usize::from(n) > MAX_TIMERS {
            return Err(E { start: s, end: e, message: tf!("There are timers 1 to {MAX_TIMERS}.") });
        }
        if !c.phrase("for") {
            return c.err(tr("I expected 'for' and a time here, like: start timer 1 for 30 seconds.").to_string());
        }
        return Ok(Action::StartTimer { timer: (n - 1) as u8, ticks: c.duration()? });
    }
    if c.phrase("stop timer") {
        let (s, e) = c.here();
        let n = c.number()?;
        if n == 0 || usize::from(n) > MAX_TIMERS {
            return Err(E { start: s, end: e, message: tf!("There are timers 1 to {MAX_TIMERS}.") });
        }
        return Ok(Action::StopTimer((n - 1) as u8));
    }
    if c.phrase("flash ?the border ?colour") {
        return Ok(Action::FlashBorder(c.byte(15)?));
    }
    if c.phrase("move/walk") {
        let walking = c.t[c.i - 1].text == "walk";
        let word = if walking { "walk" } else { "move" };
        let (s, _) = c.here();
        let by = c.number()?;
        if by == 0 || by > 16 {
            return Err(E { start: s, end: c.t[c.i - 1].end, message: tr("An actor moves from 1 to 16 pixels at a time.").to_string() });
        }
        let heading = if c.phrase("forward/forwards/ahead") {
            Heading::Forward
        } else if c.phrase("towards/toward ?the player") {
            Heading::Towards
        } else if c.phrase("away from ?the player") {
            Heading::Away
        } else if c.phrase("between ?its/the ?patrol ?points/ends/end") {
            if walking {
                return Err(E { start: s, end: c.t[c.i - 1].end, message: tr("A patrol between its points isn't along a floor: say 'move', not 'walk'.").to_string() });
            }
            Heading::Between
        } else if c.phrase("left") {
            Heading::Left
        } else if c.phrase("right") {
            Heading::Right
        } else if c.phrase("up") {
            Heading::Up
        } else if c.phrase("down") {
            Heading::Down
        } else {
            return c.err(tf!("After '{word} {by}' I expected forward, towards the player, away from the player, left, right, up, down or between its patrol points."));
        };
        actor_only(c, scope, first_tok, word)?;
        return Ok(Action::Move { by: by as u8, heading, floor: walking });
    }
    if c.phrase("turn round/around") {
        actor_only(c, scope, first_tok, "turn round")?;
        return Ok(Action::TurnRound);
    }
    if c.phrase("face ?the player") {
        actor_only(c, scope, first_tok, "face the player")?;
        return Ok(Action::FacePlayer);
    }
    if c.phrase("lose a life") {
        return Ok(Action::LoseLife);
    }
    if c.phrase("complete ?the room") {
        return Ok(Action::CompleteRoom);
    }
    if c.phrase("win ?the game") {
        return Ok(Action::WinGame);
    }
    if c.phrase("lose ?the game") {
        return Ok(Action::LoseGame);
    }
    let w = c.peek().map(|t| t.text.clone()).unwrap_or_default();
    if w == "when" || w == "if" || w == "every" || w == "while" {
        return c.err(tf!("'{w}' can't start an action. Did you forget the ':' before the actions?"));
    }
    c.err(tf!("I don't know the action '{w}'. Try: set, add, take, open the exit, collect it, play the sound, show, lose a life, complete the room, win the game, or in an actor's section move, walk, turn round, face the player."))
}

/// Reads text into rules. A rule with a problem is left out; the rest still parse so every problem is shown.
pub fn parse(text: &str, cx: &Context) -> (RuleSet, Vec<Diag>) {
    let (set, diags, _) = parse_lines(text, cx);
    (set, diags)
}

/// The line each rule of the text is on, in the order the rules are compiled (the game's, each room's, each tile
/// kind's, each actor kind's).
pub fn rule_lines(text: &str, cx: &Context) -> Vec<usize> {
    let (_, _, mut at) = parse_lines(text, cx);
    at.sort_by_key(|&(group, id, index, _)| (group, id, index));
    at.into_iter().map(|(_, _, _, line)| line).collect()
}

fn parse_lines(text: &str, cx: &Context) -> (RuleSet, Vec<Diag>, Vec<(u8, usize, usize, usize)>) {
    let mut rule_at: Vec<(u8, usize, usize, usize)> = Vec::new();
    let mut set = RuleSet { game: Vec::new(), rooms: vec![Vec::new(); cx.rooms.len()], tiles: vec![Vec::new(); cx.tiles.len()], actors: vec![Vec::new(); cx.actors.len()] };
    let mut diags: Vec<Diag> = Vec::new();
    let mut scope = Scope::Game;
    // The section's name was wrong: its rules are skipped without more complaints.
    let mut skipping = false;
    // Where the last rule went, to add its continued actions to, and its line.
    let mut last: Option<(Scope, usize, usize, usize)> = None;
    let lines: Vec<&str> = text.lines().collect();
    for (ln, line) in lines.iter().enumerate() {
        let eol = line.chars().count();
        let toks: Vec<Tok> = lex(line).into_iter().filter(|t| t.kind != TokKind::Comment).collect();
        if toks.is_empty() {
            continue;
        }
        let first = toks[0].text.as_str();
        let first_is_word = toks[0].kind == TokKind::Word;
        let is_section = first_is_word && SECTION_WORDS.contains(&first) && (toks.len() == 1 || toks[1].kind == TokKind::Str);
        let is_rule = first_is_word && RULE_WORDS.contains(&first);
        if is_section || is_rule {
            warn_empty(&mut set, last.take(), &mut diags);
        }
        if let Some(b) = toks.iter().find(|t| t.kind == TokKind::Bad) {
            let m = if b.text.starts_with('"') { tr("This text has no closing quote.").to_string() } else { tf!("I don't understand the character '{}'.", b.text) };
            diags.push(Diag { line: ln, start: b.start, end: b.end, message: m, warning: false, fix: None });
            last = None;
            continue;
        }
        if is_section {
            last = None;
            skipping = false;
            let looked: Result<Scope, (usize, usize, String)> = (|| {
                let name = |list: &[String], kind: Named| -> Result<usize, (usize, usize, String)> {
                    match toks.get(1) {
                        Some(t) if t.kind == TokKind::Str => find(list, &t.text).ok_or_else(|| (t.start, t.end, no_such(kind, &t.text, list))),
                        _ => Err((toks[0].start, toks[0].end, tf!("'{first}' needs a name in quotes, like: {first} \"Name\"."))),
                    }
                };
                if let Some(extra) = toks.get(2) {
                    return Err((extra.start, extra.end, tr("Nothing should follow the name on this line.").to_string()));
                }
                Ok(match first {
                    "game" => Scope::Game,
                    "room" => Scope::Room(name(&cx.rooms, Named::Room)?),
                    "tile" | "item" | "power-up" | "powerup" | "thing" => Scope::Tile(name(&cx.tiles, Named::Tile)?),
                    "actor" | "enemy" => Scope::Actor(name(&cx.actors, Named::Actor)?),
                    _ => Scope::State(name(&cx.states, Named::State)?),
                })
            })();
            match looked {
                Ok(s) => scope = s,
                Err((start, end, message)) => {
                    diags.push(diag(ln, start, end, message, false, false));
                    skipping = true;
                }
            }
            continue;
        }
        if is_rule {
            last = None;
            if skipping {
                continue;
            }
            let Some(colon) = toks.iter().position(|t| t.text == ":" && t.kind == TokKind::Sym) else {
                diags.push(Diag { line: ln, start: 0, end: eol.max(1), message: tr("A rule needs a ':' after its event and conditions, then what happens. Like: when touched: collect it").to_string(), warning: false, fix: None });
                continue;
            };
            let head = &toks[..colon];
            let (ev_toks, cond_toks) = match head.iter().position(|t| t.kind == TokKind::Word && t.text == "if") {
                Some(i) => (&head[..i], Some(&head[i + 1..])),
                None => (head, None),
            };
            let parsed = (|| -> R<Rule> {
                let mut rule = if first == "while" {
                    if head.len() <= 1 {
                        return Err(E { start: toks[0].start, end: toks[0].end, message: tr("'while' needs a condition, like: while player can fly:").to_string() });
                    }
                    Rule::new(Event::Every(1), conds(&head[1..], toks[0].end, cx, scope)?, Vec::new())
                } else {
                    let start = usize::from(first == "when");
                    let mut c = Cur::new(&ev_toks[start..], ev_toks.last().map_or(toks[0].end, |t| t.end));
                    let ev = event(&mut c, cx, scope)?;
                    c.finish(tr("the event"))?;
                    let cs = match cond_toks {
                        Some([]) => return Err(E { start: head.last().map_or(0, |t| t.start), end: head.last().map_or(1, |t| t.end), message: tr("'if' needs a condition after it.").to_string() }),
                        Some(ct) => conds(ct, ct[0].start, cx, scope)?,
                        None => Vec::new(),
                    };
                    Rule::new(ev, cs, Vec::new())
                };
                if let Scope::State(i) = scope {
                    rule.conds.insert(0, Cond::InState(i as u8));
                }
                Ok(rule)
            })();
            match parsed {
                Ok(rule) => {
                    let (key, list) = rules_of(&mut set, scope);
                    list.push(rule);
                    rule_at.push(match key {
                        Scope::Room(i) => (1, i, list.len() - 1, ln),
                        Scope::Tile(i) => (2, i, list.len() - 1, ln),
                        Scope::Actor(i) => (3, i, list.len() - 1, ln),
                        _ => (0, 0, list.len() - 1, ln),
                    });
                    last = Some((key, list.len() - 1, ln, eol));
                    let rest = &toks[colon + 1..];
                    if !rest.is_empty() {
                        add_actions(&mut set, last, rest, cx, scope, ln, &mut diags);
                    }
                }
                Err(e) => diags.push(diag(ln, e.start, e.end.max(e.start + 1), e.message, false, quoted_at(&toks, e.start))),
            }
            continue;
        }
        if skipping {
            continue;
        }
        // The continued actions of the rule above.
        match last {
            Some(_) => add_actions(&mut set, last, &toks, cx, scope, ln, &mut diags),
            None => diags.push(Diag { line: ln, start: toks[0].start, end: toks[0].end, message: tf!("I don't understand '{}' here. A rule starts with 'when', 'every' or 'while'; a section starts with game, room, tile or actor.", toks[0].text), warning: false, fix: None }),
        }
    }
    warn_empty(&mut set, last.take(), &mut diags);
    diags.sort_by_key(|d| (d.line, d.start));
    (set, diags, rule_at)
}

/// A rule that ended with no actions does nothing.
fn warn_empty(set: &mut RuleSet, last: Option<(Scope, usize, usize, usize)>, diags: &mut Vec<Diag>) {
    let Some((key, index, line, eol)) = last else { return };
    let (_, list) = rules_of(set, key);
    if list.get(index).is_some_and(|r| r.actions.is_empty()) && !diags.iter().any(|d| d.line == line) {
        diags.push(Diag { line, start: 0, end: eol.max(1), message: tr("This rule has no actions after the ':', so it does nothing.").to_string(), warning: true, fix: None });
    }
}

fn rules_of(set: &mut RuleSet, scope: Scope) -> (Scope, &mut Vec<Rule>) {
    match scope {
        Scope::Game | Scope::State(_) => (Scope::Game, &mut set.game),
        Scope::Room(i) => (scope, &mut set.rooms[i]),
        Scope::Tile(i) => (scope, &mut set.tiles[i]),
        Scope::Actor(i) => (scope, &mut set.actors[i]),
    }
}

fn add_actions(set: &mut RuleSet, last: Option<(Scope, usize, usize, usize)>, toks: &[Tok], cx: &Context, scope: Scope, ln: usize, diags: &mut Vec<Diag>) {
    let Some((key, index, _, _)) = last else { return };
    let mut parsed = Vec::new();
    let mut warns: Vec<(usize, usize, String)> = Vec::new();
    // Actions are separated by commas, except the comma inside a place like 100,40.
    let mut groups: Vec<&[Tok]> = Vec::new();
    let mut from = 0;
    for (i, t) in toks.iter().enumerate() {
        let place = i > 0 && toks[i - 1].kind == TokKind::Num && toks.get(i + 1).is_some_and(|n| n.kind == TokKind::Num);
        if t.kind == TokKind::Sym && t.text == "," && !place {
            groups.push(&toks[from..i]);
            from = i + 1;
        }
    }
    groups.push(&toks[from..]);
    for group in groups {
        if group.is_empty() {
            continue;
        }
        let mut c = Cur::new(group, group[0].start);
        match action(&mut c, cx, scope, &mut warns).and_then(|a| c.finish(tr("this action")).map(|()| a)) {
            Ok(a) => parsed.push(a),
            Err(e) => diags.push(diag(ln, e.start, e.end.max(e.start + 1), e.message, false, quoted_at(toks, e.start))),
        }
    }
    for (start, end, message) in warns {
        diags.push(diag(ln, start, end, message, true, quoted_at(toks, start)));
    }
    let (_, list) = rules_of(set, key);
    if let Some(rule) = list.get_mut(index) {
        rule.actions.extend(parsed);
    }
}

/// Reads the text: the rules and the warnings when it has no errors, else every problem.
pub fn read(text: &str, cx: &Context) -> Result<(RuleSet, Vec<Diag>), Vec<Diag>> {
    let (set, diags) = parse(text, cx);
    if diags.iter().any(|d| !d.warning) { Err(diags) } else { Ok((set, diags)) }
}

// ---------- Writing ----------

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "'"))
}

fn time(ticks: u16) -> String {
    match ticks {
        1 => "1 tick".to_string(),
        n if n % 50 == 0 && n > 0 => {
            let s = n / 50;
            if s == 1 { "1 second".to_string() } else { format!("{s} seconds") }
        }
        n => format!("{n} ticks"),
    }
}

fn counter_text(n: &Names, v: VarId) -> String {
    let name = n.var(v);
    if name.contains(|c: char| !(c.is_alphanumeric() || c == ' ' || c == '_')) || name.split_whitespace().any(|w| KEYWORDS.contains(&w.to_lowercase().as_str())) { quote(&name) } else { name }
}

fn ability_text(a: Ability, value: i32, ticks: Option<u16>) -> String {
    let w = words_of(a);
    let mut s = if value == 0 {
        format!("player {}", w.off[0])
    } else if value == w.default {
        format!("player {}", w.on)
    } else if w.speed {
        format!("player {} at speed {value}", w.on)
    } else {
        format!("player's {} is {value}", w.value)
    };
    if let Some(t) = ticks {
        s.push_str(&format!(" for {}", time(t)));
    }
    s
}

pub fn event_text(e: Event, n: &Names) -> String {
    match e {
        Event::GameStart => "when the game starts".into(),
        Event::RoomEntered => "when a room is entered".into(),
        Event::RoomComplete => "when a room is completed".into(),
        Event::Every(n) => match n {
            1 => "every tick".into(),
            50 => "every second".into(),
            n if n % 50 == 0 => format!("every {} seconds", n / 50),
            n => format!("every {n} ticks"),
        },
        Event::VarAtLeast { var, value } => format!("when {} reaches {value}", counter_text(n, var)),
        Event::VarAtMost { var, value } => format!("when {} falls to {value}", counter_text(n, var)),
        Event::TileTouched | Event::ActorTouched => "when touched".into(),
        Event::AllPickupsCollected => "when all pickups are collected".into(),
        Event::Landed => "when the player lands".into(),
        Event::FellTooFar => "when the player falls too far".into(),
        Event::Jumped => "when the player jumps".into(),
        Event::Died => "when the player dies".into(),
        Event::TimerExpired(t) => format!("when timer {} runs out", t + 1),
    }
}

pub fn cond_text(c: &Cond, n: &Names) -> String {
    match *c {
        Cond::Var { var, cmp, value } => format!("{} {} {value}", counter_text(n, var), cmp_words(cmp)),
        Cond::AbilityOn(a) => format!("player {}", words_of(a).on),
        Cond::AbilityOff(a) => format!("player {}", words_of(a).off[0]),
        Cond::InRoom(r) => format!("in room {}", quote(&n.rooms.get(usize::from(r)).cloned().unwrap_or_default())),
        Cond::Chance(c) => format!("a chance of {c} in 256"),
        Cond::ExitOpen => "the exit is open".into(),
        Cond::ExitClosed => "the exit is closed".into(),
        Cond::InState(s) => format!("player is {}", quote(&n.states.get(usize::from(s)).cloned().unwrap_or_default())),
        Cond::BlockedAhead => "it is blocked ahead".into(),
        Cond::NoFloorAhead => "there is no floor ahead".into(),
        Cond::PlayerWithin(d) => format!("the player is within {d}"),
        Cond::PlayerLevel => "the player is level with it".into(),
    }
}

pub fn action_text(a: &Action, n: &Names) -> String {
    let kind = |k: u8| quote(&n.kinds.get(usize::from(k)).cloned().unwrap_or_default());
    match a {
        Action::Set { var, value } => format!("set {} to {value}", counter_text(n, *var)),
        Action::Add { var, by } if *by >= 0 => format!("add {by} to {}", counter_text(n, *var)),
        Action::Add { var, by } => format!("take {} from {}", -by, counter_text(n, *var)),
        Action::AddVar { to, from } => format!("add {} to {}", counter_text(n, *from), counter_text(n, *to)),
        Action::SetAbility { ability, value } => ability_text(*ability, *value, None),
        Action::AbilityFor { ability, value, ticks } => ability_text(*ability, *value, Some(*ticks)),
        Action::SetState(s) => format!("player becomes {}", quote(&n.states.get(usize::from(*s)).cloned().unwrap_or_default())),
        Action::OpenExit => "open the exit".into(),
        Action::CloseExit => "close the exit".into(),
        Action::OpenDoors => "open the doors".into(),
        Action::ChangeTile { at: Where::Touched, kind: k } => format!("change the cell to {}", kind(*k)),
        Action::ChangeTile { at: Where::At { col, row }, kind: k } => format!("change cell {col},{row} to {}", kind(*k)),
        Action::Collect => "collect it".into(),
        Action::RemoveActor => "remove it".into(),
        Action::AddActor { kind: k, x, y } => format!("add a {} at {x},{y}", quote(&n.actors.get(usize::from(*k)).cloned().unwrap_or_default())),
        Action::Teleport { room, x, y } => format!("send the player to {} at {x},{y}", quote(&n.rooms.get(usize::from(*room)).cloned().unwrap_or_default())),
        Action::PlaySound(s) => format!("play the sound {}", quote(s)),
        Action::PlayMusic(s) => format!("play the music {}", quote(s)),
        Action::Message(s) => format!("show {}", quote(s)),
        Action::StartTimer { timer, ticks } => format!("start timer {} for {}", timer + 1, time(*ticks)),
        Action::StopTimer(t) => format!("stop timer {}", t + 1),
        Action::FlashBorder(c) => format!("flash the border colour {c}"),
        Action::LoseLife => "lose a life".into(),
        Action::CompleteRoom => "complete the room".into(),
        Action::WinGame => "win the game".into(),
        Action::LoseGame => "lose the game".into(),
        Action::Move { by, heading, floor } => {
            let verb = if *floor { "walk" } else { "move" };
            match heading {
                Heading::Forward => format!("{verb} {by} forward"),
                Heading::Towards => format!("{verb} {by} towards the player"),
                Heading::Away => format!("{verb} {by} away from the player"),
                Heading::Left => format!("{verb} {by} left"),
                Heading::Right => format!("{verb} {by} right"),
                Heading::Up => format!("{verb} {by} up"),
                Heading::Down => format!("{verb} {by} down"),
                Heading::Between => format!("{verb} {by} between its patrol points"),
            }
        }
        Action::TurnRound => "turn round".into(),
        Action::FacePlayer => "face the player".into(),
    }
}

/// One rule as text: short ones on one line, long ones with an action to a line.
pub fn rule_text(r: &Rule, n: &Names) -> String {
    let mut head = match (r.event, r.conds.as_slice()) {
        // `while` is every tick with conditions.
        (Event::Every(1), conds) if !conds.is_empty() => format!("while {}", conds.iter().map(|c| cond_text(c, n)).collect::<Vec<_>>().join(" and ")),
        (e, conds) => {
            let mut h = event_text(e, n);
            if !conds.is_empty() {
                h.push_str(&format!(" if {}", conds.iter().map(|c| cond_text(c, n)).collect::<Vec<_>>().join(" and ")));
            }
            h
        }
    };
    let actions: Vec<String> = r.actions.iter().map(|a| action_text(a, n)).collect();
    let one = format!("{head}: {}", actions.join(", "));
    if one.chars().count() <= 100 {
        return one;
    }
    head.push(':');
    for a in actions {
        head.push_str(&format!("\n    {a}"));
    }
    head
}

/// All of a game's rules as text, with a few comments to explain it.
pub fn print(g: &Game) -> String {
    let n = g.names();
    let mut out = String::new();
    // In English whatever language the menus are in: this is the game's own text, and the rules language is English.
    out.push_str("# The rules of this game. A rule says when something happens and what it does:\n");
    out.push_str("#   when <event> if <conditions>: <actions>\n#   every 10 ticks: <actions>\n#   while <condition>: <actions>\n# Rules under 'game' always apply; a room, tile or actor section adds rules for that one.\n\n");
    let section = |out: &mut String, head: &str, rules: &[Rule]| {
        if rules.is_empty() {
            return;
        }
        out.push_str(head);
        out.push('\n');
        for r in rules {
            for line in rule_text(r, &n).lines() {
                out.push_str("  ");
                out.push_str(line);
                out.push('\n');
            }
        }
        out.push('\n');
    };
    section(&mut out, "game", &g.rules);
    for (i, r) in g.rooms.iter().enumerate() {
        section(&mut out, &format!("room {}", quote(&n.rooms[i])), &r.rules);
    }
    for (i, k) in g.kinds.iter().enumerate() {
        section(&mut out, &format!("tile {}", quote(&n.kinds[i])), &k.rules);
    }
    for (i, k) in g.actor_kinds.iter().enumerate() {
        section(&mut out, &format!("actor {}", quote(&k.name)), &k.rules);
        let _ = i;
    }
    out
}

// ---------- For the editor ----------

/// What a word means, for hovering over it.
pub fn help(word: &str) -> Option<String> {
    let w = word.to_lowercase();
    let t = match w.as_str() {
        "when" => tr("when <event> [if <conditions>]: <actions>. Runs the actions at the moment the event happens."),
        "every" => tr("every 10 ticks: <actions>. Runs now and then. 50 ticks are a second; 'every second' works too."),
        "while" => tr("while <condition>: <actions>. Runs every tick as long as the condition holds, like 'while player can fly:'."),
        "if" => tr("Conditions after 'if' must all be true for the rule to run. Join them with 'and'."),
        "and" => tr("Joins conditions: if keys is at least 1 and the exit is closed."),
        "game" => tr("A section: the rules under it always apply."),
        "room" => tr("room \"Name\": a section for one room. Also 'in room \"Name\"' as a condition and as part of 'send the player to'."),
        "tile" | "item" | "power-up" | "powerup" | "thing" => tr("tile \"Name\": a section for one tile kind (an item, a power-up, ice...). 'touched' means the player touching one."),
        "actor" | "enemy" => tr("actor \"Name\": a section for one kind of actor (an enemy, a friend...)."),
        "state" => tr("state \"Name\": rules that only apply while the player is in that state."),
        "touched" => tr("The player's box overlaps the tile or actor the section is about."),
        "reaches" => tr("<counter> reaches 10: the counter went from below 10 to 10 or more."),
        "falls" => tr("<counter> falls to 0: the counter went from above 0 down to 0 or less."),
        "set" => tr("set <counter> to <number>. Counters stay between 0 and their most."),
        "add" => tr("add 100 to score; add air to score; add a \"Bat\" at 100,40 (puts an actor in the room)."),
        "take" => tr("take 1 from fuel. A counter never goes below 0."),
        "open" => tr("open the exit, or open the doors (every door in the room goes)."),
        "close" => tr("close the exit."),
        "change" => tr("change the cell to \"Kind\" (the touched one), or change cell 3,4 to \"Kind\"."),
        "collect" => tr("collect it: the touched tile goes away, and counts as a pickup collected."),
        "remove" => tr("remove it: the touched actor goes away."),
        "send" => tr("send the player to \"Room\" at 16,136 (after this tick's rules)."),
        "play" => tr("play the sound \"name\", or play the music \"name\"."),
        "show" => tr("show \"text\": a message for the player."),
        "start" => tr("start timer 1 for 10 seconds. When it runs out, 'when timer 1 runs out' happens."),
        "stop" => tr("stop timer 1."),
        "timer" => tr("There are four timers, 1 to 4."),
        "flash" => tr("flash the border colour 2 (a colour from 0 to 15)."),
        "lose" => tr("lose a life, or lose the game."),
        "win" => tr("win the game."),
        "complete" => tr("complete the room: the player goes on to the next room."),
        "player" => tr("The player: 'player can fly', 'player is invincible for 10 seconds', 'player's jump height is 120', 'player becomes \"Big\"'."),
        "chance" => tr("a 25% chance, or a chance of 64 in 256: decided afresh each time it is asked, the same on every machine."),
        "ticks" | "tick" => tr("A tick is a fiftieth of a second."),
        "seconds" | "second" => tr("A second is 50 ticks."),
        "for" => tr("for 10 seconds: how long an ability lasts, then it goes back to what it was."),
        "move" => tr("move 1 forward / towards the player / away from the player / left / right / up / down / between its patrol points. An actor's action: it moves that many pixels, one at a time, stopping at a wall or the edge of the room (forward turns it round there)."),
        "walk" => tr("walk 1 forward / towards the player / away from the player: like move, but along a floor: it also stops (forward: turns round) where the floor ends."),
        "turn" => tr("turn round: an actor faces the other way."),
        "face" => tr("face the player: an actor turns to face where the player is."),
        "forward" | "ahead" => tr("The way an actor faces, along x. It faces the way its other patrol point lies at first, and turns round at walls."),
        "towards" | "away" => tr("move towards the player, or away from the player: along x, and up and down too unless it walks along a floor."),
        "between" | "patrol" => tr("move 1 between its patrol points: to and fro between where it is placed and the other end placed with it in the room. Walls don't stop it, so a lift runs this way."),
        "blocked" => tr("it is blocked ahead: one pixel ahead of an actor, in the way it faces, is a wall or the edge of the room."),
        "floor" => tr("there is no floor ahead: under the front of an actor's box, one pixel ahead, there is nothing to stand on."),
        "within" => tr("the player is within 40: the player's top left is no more than 40 pixels across and no more than 40 down from the actor's."),
        "level" => tr("the player is level with it: the player's box and the actor's overlap in height."),
        "exit" => tr("The exit opens when you say so ('open the exit'), and 'the exit is open' asks."),
        _ => return None,
    };
    Some(t.to_string())
}

/// Names that could be completed at this place: inside quotes, the game's names; else the words of the language and
/// the counters. `prefix` is what has been typed of the word.
pub fn completions(prefix: &str, in_quote: bool, cx: &Context) -> Vec<String> {
    let p = prefix.to_lowercase();
    let mut out: Vec<String> = Vec::new();
    let pool: Vec<String> = if in_quote {
        cx.rooms.iter().chain(&cx.tiles).chain(&cx.actors).chain(&cx.states).chain(&cx.sounds).cloned().collect()
    } else {
        KEYWORDS.iter().map(|s| (*s).to_string()).chain(cx.counters.iter().map(|c| c.to_lowercase())).collect()
    };
    for name in pool {
        if !p.is_empty() && name.to_lowercase().starts_with(&p) && name.to_lowercase() != p && !out.contains(&name) {
            out.push(name);
        }
    }
    out.truncate(8);
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Colour {
    Plain,
    Keyword,
    Action,
    Number,
    Text,
    Name,
    Comment,
    Section,
}

const ACTION_WORDS: [&str; 24] = ["move", "walk", "turn", "face", "set", "add", "take", "open", "close", "change", "collect", "remove", "send", "play", "show", "start", "stop", "flash", "lose", "complete", "win", "player", "becomes", "player's"];

/// How each token of a line is coloured.
pub fn colours(line: &str, cx: &Context) -> Vec<(usize, usize, Colour)> {
    let toks = lex(line);
    let mut out = Vec::new();
    let first_word = toks.first().map(|t| t.text.as_str()).unwrap_or("");
    let section = SECTION_WORDS.contains(&first_word) && toks.first().is_some_and(|t| t.kind == TokKind::Word);
    for (i, t) in toks.iter().enumerate() {
        let c = match t.kind {
            TokKind::Comment => Colour::Comment,
            TokKind::Str => Colour::Text,
            TokKind::Num => Colour::Number,
            TokKind::Word if section && i == 0 => Colour::Section,
            TokKind::Word if RULE_WORDS.contains(&t.text.as_str()) || t.text == "if" || t.text == "and" => Colour::Keyword,
            TokKind::Word if ACTION_WORDS.contains(&t.text.as_str()) => Colour::Action,
            TokKind::Word if cx.counters.iter().any(|c| c.split_whitespace().any(|w| w.to_lowercase() == t.text)) => Colour::Name,
            _ => Colour::Plain,
        };
        if c != Colour::Plain {
            out.push((t.start, t.end, c));
        }
    }
    out
}

/// The word under a character position in a line.
pub fn word_at(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let ok = |c: char| c.is_alphanumeric() || c == '_' || c == '\'' || c == '-';
    if col >= chars.len() || !ok(chars[col]) {
        return None;
    }
    let mut a = col;
    while a > 0 && ok(chars[a - 1]) {
        a -= 1;
    }
    let mut b = col;
    while b < chars.len() && ok(chars[b]) {
        b += 1;
    }
    Some(chars[a..b].iter().collect())
}
