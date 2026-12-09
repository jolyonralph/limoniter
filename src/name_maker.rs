//! Names for characters: first names by sex and decade of birth, surnames, full names, and invented names for
//! fantasy and science fiction. No window here (see `name_maker_host`).
//!
//! The real names are the United States Census Bureau's surnames and the Social Security Administration's baby names,
//! both public domain, packed into `data/names/` by `tools/gen_names.py`. Nothing is made up in those lists. If the
//! first names weren't packed (the SSA's site can refuse the download), `first.bin` is empty and `Book::has_first`
//! is false.
//!
//! Invented names are chains of syllables from a small set of sounds of each style, or letters chained the way
//! the surnames' letters are (so they sound like real names without being any).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const SURNAMES_PACKED: &[u8] = include_bytes!("../data/names/surnames.bin");
const FIRST_PACKED: &[u8] = include_bytes!("../data/names/first.bin");
const FIRST_GB: &[u8] = include_bytes!("../data/names/first-gb.bin");
const FIRST_FR: &[u8] = include_bytes!("../data/names/first-fr.bin");
const FIRST_IE: &[u8] = include_bytes!("../data/names/first-ie.bin");
const FIRST_NO: &[u8] = include_bytes!("../data/names/first-no.bin");

/// The decades first names are packed for (the 2010s only to 2017: see data/names/README-sources.txt).
#[cfg(test)]
pub const FIRST_DECADES: std::ops::RangeInclusive<u32> = 1880..=2010;

fn unpack(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    String::from_utf8(miniz_oxide::inflate::decompress_to_vec(bytes).unwrap_or_default()).unwrap_or_default()
}

/// The country a first name was given in. Surnames are only packed for the United States.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Country {
    UnitedStates,
    UnitedKingdom,
    France,
    Ireland,
    Norway,
}

impl Country {
    pub const ALL: [Country; 5] = [Country::UnitedStates, Country::UnitedKingdom, Country::France, Country::Ireland, Country::Norway];

    /// The country's name, for the list the person chooses from.
    pub fn label(self) -> &'static str {
        match self {
            Country::UnitedStates => "United States",
            Country::UnitedKingdom => "England and Wales",
            Country::France => "France",
            Country::Ireland => "Ireland",
            Country::Norway => "Norway",
        }
    }

    /// Who counted them, for the line under the list.
    pub fn source(self) -> &'static str {
        match self {
            Country::UnitedStates => "US Social Security Administration (public domain)",
            Country::UnitedKingdom => "Office for National Statistics (Open Government Licence v3.0)",
            Country::France => "INSEE (Licence Ouverte 2.0)",
            Country::Ireland => "Central Statistics Office Ireland (CC BY 4.0)",
            Country::Norway => "Statistics Norway (CC BY 4.0)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sex {
    Female,
    Male,
    Either,
}

/// How much more often a common name is chosen than a rare one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variety {
    /// As often as people have it.
    Typical,
    /// Common names still come up more, but rarer ones often do.
    Varied,
    /// Every name in the list as likely as any other.
    Even,
}

impl Variety {
    fn weight(self, count: u64) -> f64 {
        match self {
            Variety::Typical => count as f64,
            Variety::Varied => (count as f64).sqrt(),
            Variety::Even => 1.0,
        }
    }
}

/// A small, quick random number generator: names needn't be unguessable, and this keeps tests repeatable.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// Seeded from the clock.
    pub fn from_clock() -> Self {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        Rng::new(nanos)
    }

    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `n` (0 if `n` is 0).
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() >> 11) as usize % n }
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FirstEntry {
    decade: u32,
    female: bool,
    name: String,
    count: u64,
}

/// The names, read from their packed files.
pub struct Book {
    surnames: Vec<(String, u64)>,
    first: Vec<FirstEntry>,
    /// First names of the other countries, each list in the same shape as the United States'.
    abroad: Vec<(Country, Vec<FirstEntry>)>,
    chain: OnceLock<Chain>,
}

fn first_entries(text: &str) -> Vec<FirstEntry> {
    text.lines()
        .filter_map(|l| {
            let mut parts = l.split(' ');
            let decade = parts.next()?.parse().ok()?;
            let female = match parts.next()? {
                "F" => true,
                "M" => false,
                _ => return None,
            };
            let name = parts.next()?.to_string();
            Some(FirstEntry { decade, female, name, count: parts.next()?.parse().ok()? })
        })
        .collect()
}

impl Book {
    /// From the texts the packed files hold (see `tools/gen_names.py`).
    pub fn from_texts(surnames: &str, first: &str) -> Book {
        let surnames = surnames
            .lines()
            .filter_map(|l| {
                let (name, count) = l.rsplit_once(' ')?;
                Some((name.to_string(), count.parse().ok()?))
            })
            .collect();
        let first = first_entries(first);
        Book { surnames, first, abroad: Vec::new(), chain: OnceLock::new() }
    }

    /// The names packed into the program.
    pub fn packed() -> &'static Book {
        static BOOK: OnceLock<Book> = OnceLock::new();
        BOOK.get_or_init(|| {
            let mut book = Book::from_texts(&unpack(SURNAMES_PACKED), &unpack(FIRST_PACKED));
            for (country, bytes) in [(Country::UnitedKingdom, FIRST_GB), (Country::France, FIRST_FR), (Country::Ireland, FIRST_IE), (Country::Norway, FIRST_NO)] {
                book.abroad.push((country, first_entries(&unpack(bytes))));
            }
            book
        })
    }

    /// The first names of a country.
    fn entries(&self, country: Country) -> &[FirstEntry] {
        match country {
            Country::UnitedStates => &self.first,
            other => self.abroad.iter().find(|(c, _)| *c == other).map_or(&[], |(_, e)| e),
        }
    }

    /// Whether first names of the country are packed.
    pub fn has_first_in(&self, country: Country) -> bool {
        !self.entries(country).is_empty()
    }

    /// The decades there are first names for in a country, earliest first.
    pub fn decades(&self, country: Country) -> Vec<u32> {
        let mut decades: Vec<u32> = self.entries(country).iter().map(|e| e.decade).collect();
        decades.sort_unstable();
        decades.dedup();
        decades
    }

    pub fn has_surnames(&self) -> bool {
        !self.surnames.is_empty()
    }

    pub fn has_first(&self) -> bool {
        !self.first.is_empty()
    }

    #[cfg(test)]
    pub fn surname_count(&self) -> usize {
        self.surnames.len()
    }

    /// A surname.
    pub fn surname(&self, rng: &mut Rng, variety: Variety) -> Option<String> {
        let weights: Vec<f64> = self.surnames.iter().map(|(_, c)| variety.weight(*c)).collect();
        weighted(rng, &weights).map(|i| self.surnames[i].0.clone())
    }

    /// A first name for someone born in a decade (any if None): as many as were given that decade.
    pub fn first_name(&self, rng: &mut Rng, sex: Sex, decade: Option<u32>, variety: Variety) -> Option<String> {
        self.first_name_in(rng, Country::UnitedStates, sex, decade, variety)
    }

    /// A first name given in a country.
    pub fn first_name_in(&self, rng: &mut Rng, country: Country, sex: Sex, decade: Option<u32>, variety: Variety) -> Option<String> {
        let pool: Vec<&FirstEntry> = self.entries(country).iter().filter(|e| decade.is_none_or(|d| e.decade == d) && (sex == Sex::Either || (sex == Sex::Female) == e.female)).collect();
        // Over several decades a name's counts add up, so it can't be picked as two different names.
        let mut totals: Vec<(&str, u64)> = Vec::new();
        for e in pool {
            match totals.iter_mut().find(|(n, _)| *n == e.name) {
                Some(t) => t.1 += e.count,
                None => totals.push((&e.name, e.count)),
            }
        }
        let weights: Vec<f64> = totals.iter().map(|(_, c)| variety.weight(*c)).collect();
        weighted(rng, &weights).map(|i| totals[i].0.to_string())
    }

    /// A first name and a surname.
    pub fn full_name(&self, rng: &mut Rng, sex: Sex, decade: Option<u32>, variety: Variety) -> Option<String> {
        Some(format!("{} {}", self.first_name(rng, sex, decade, variety)?, self.surname(rng, variety)?))
    }

    /// A name that sounds like a real surname, but isn't in the list.
    pub fn surname_like(&self, rng: &mut Rng) -> Option<String> {
        let chain = self.chain.get_or_init(|| Chain::learn(self.surnames.iter().map(|(n, _)| n.as_str())));
        chain.make(rng)
    }
}

fn weighted(rng: &mut Rng, weights: &[f64]) -> Option<usize> {
    let total: f64 = weights.iter().sum();
    if weights.is_empty() || total <= 0.0 {
        return None;
    }
    let mut at = rng.unit() * total;
    for (i, w) in weights.iter().enumerate() {
        if at < *w {
            return Some(i);
        }
        at -= w;
    }
    Some(weights.len() - 1)
}

// ---------------------------------------------------------------------------------------------------------------
// Names that sound like the real ones
// ---------------------------------------------------------------------------------------------------------------

/// Letter chains of three: which letter follows each pair, learnt from a list of names.
struct Chain {
    next: HashMap<(char, char), Vec<(char, u32)>>,
    known: HashSet<String>,
}

const START: char = '^';
const END: char = '$';

impl Chain {
    fn learn<'a>(names: impl Iterator<Item = &'a str>) -> Chain {
        let mut next: HashMap<(char, char), HashMap<char, u32>> = HashMap::new();
        let mut known = HashSet::new();
        for name in names {
            let lower = name.to_lowercase();
            known.insert(lower.clone());
            let letters: Vec<char> = [START, START].into_iter().chain(lower.chars()).chain([END]).collect();
            for w in letters.windows(3) {
                *next.entry((w[0], w[1])).or_default().entry(w[2]).or_insert(0) += 1;
            }
        }
        let next = next
            .into_iter()
            .map(|(k, v)| {
                let mut v: Vec<(char, u32)> = v.into_iter().collect();
                v.sort();
                (k, v)
            })
            .collect();
        Chain { next, known }
    }

    fn make(&self, rng: &mut Rng) -> Option<String> {
        for _ in 0..200 {
            let mut name: Vec<char> = Vec::new();
            let mut pair = (START, START);
            while name.len() < 14 {
                let options = self.next.get(&pair)?;
                let weights: Vec<f64> = options.iter().map(|(_, c)| f64::from(*c)).collect();
                let c = options[weighted(rng, &weights)?].0;
                if c == END {
                    break;
                }
                name.push(c);
                pair = (pair.1, c);
            }
            let text: String = name.iter().collect();
            if (4..=10).contains(&text.len()) && text.chars().all(|c| c.is_alphabetic()) && !self.known.contains(&text) {
                return Some(capitalise(&text));
            }
        }
        None
    }
}

pub fn capitalise(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

// ---------------------------------------------------------------------------------------------------------------
// Invented names
// ---------------------------------------------------------------------------------------------------------------

/// The sound of an invented name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Soft,
    Harsh,
    Elvish,
    Stony,
    Starship,
    /// Like the real surnames of the Census, but none of them.
    Surname,
}

impl Style {
    pub const ALL: [Style; 6] = [Style::Soft, Style::Harsh, Style::Elvish, Style::Stony, Style::Starship, Style::Surname];

    pub fn label(self) -> &'static str {
        match self {
            Style::Soft => "Soft",
            Style::Harsh => "Harsh",
            Style::Elvish => "Elvish-sounding",
            Style::Stony => "Stony and deep",
            Style::Starship => "Science fiction",
            Style::Surname => "Like real surnames",
        }
    }
}

/// The sounds a style is built from: how names start, what's between, how syllables close, and how names end.
struct Sounds {
    onsets: &'static [&'static str],
    vowels: &'static [&'static str],
    codas: &'static [&'static str],
    endings: &'static [&'static str],
    /// How many syllables before the ending, at least and at most.
    syllables: (usize, usize),
}

fn sounds(style: Style) -> Option<Sounds> {
    Some(match style {
        Style::Soft => Sounds { onsets: &["l", "m", "n", "r", "s", "v", "f", "h", "y", "li", "se", "mi"], vowels: &["a", "e", "i", "o", "u", "ia", "ea", "ae", "io"], codas: &["", "", "", "n", "l", "r", "s", "th"], endings: &["a", "ia", "en", "el", "an", "ine", "elle", "ona"], syllables: (1, 2) },
        Style::Harsh => Sounds { onsets: &["k", "g", "z", "th", "gr", "kr", "br", "dr", "kh", "r", "v", "sk"], vowels: &["a", "o", "u", "ar", "or", "ug"], codas: &["rk", "gh", "th", "x", "zz", "rg", "nd", "k", "g", "rn"], endings: &["ak", "oth", "ug", "ar", "ax", "gor", "dak", "ruk"], syllables: (1, 2) },
        Style::Elvish => Sounds { onsets: &["l", "n", "th", "s", "el", "v", "c", "m", "gl", "ar", "ael", "f"], vowels: &["ae", "ie", "ia", "ei", "ai", "a", "e", "i", "o"], codas: &["", "", "l", "n", "r", "s", "th", "ndr"], endings: &["iel", "wen", "ion", "ael", "dil", "las", "riel", "orn", "eth"], syllables: (1, 2) },
        Style::Stony => Sounds { onsets: &["b", "d", "g", "br", "dr", "gr", "m", "th", "kh", "bor", "dur"], vowels: &["a", "o", "u", "ur", "or", "oi"], codas: &["", "r", "n", "m", "rn", "ld", "rg", "k"], endings: &["in", "ur", "grim", "dal", "bur", "din", "rok", "li"], syllables: (1, 2) },
        Style::Starship => Sounds { onsets: &["x", "z", "k", "t", "v", "q", "j", "ny", "ke", "ze"], vowels: &["a", "e", "i", "o", "u", "y", "ei", "ou"], codas: &["x", "n", "k", "s", "r", "th", "m", "l"], endings: &["ix", "on", "ar", "us", "ex", "is", "or", "ia", "ek"], syllables: (1, 2) },
        Style::Surname => return None,
    })
}

/// An invented name in a style.
pub fn invented(rng: &mut Rng, style: Style, book: &Book) -> Option<String> {
    let Some(s) = sounds(style) else { return book.surname_like(rng) };
    let count = s.syllables.0 + rng.below(s.syllables.1 - s.syllables.0 + 1);
    let mut name = String::new();
    for _ in 0..count {
        name.push_str(rng.pick(s.onsets));
        name.push_str(rng.pick(s.vowels));
        name.push_str(rng.pick(s.codas));
    }
    name.push_str(rng.pick(s.endings));
    let name = tidy(&name);
    (name.chars().count() >= 3).then(|| capitalise(&name))
}

/// Takes out what joins badly: a run of three of one letter, or a vowel pair doubled up with the ending's.
fn tidy(name: &str) -> String {
    let mut out: Vec<char> = Vec::new();
    for c in name.chars() {
        let len = out.len();
        if len >= 2 && out[len - 1] == c && out[len - 2] == c {
            continue;
        }
        // Three vowels or four consonants in a row sound like a mistake.
        out.push(c);
    }
    let vowel = |c: char| "aeiouy".contains(c);
    let mut kept: Vec<char> = Vec::new();
    for c in out {
        let n = kept.len();
        if n >= 3 && kept[n - 3..].iter().all(|k| vowel(*k)) == vowel(c) && vowel(c) {
            continue;
        }
        if n >= 3 && !vowel(c) && kept[n - 3..].iter().all(|k| !vowel(*k)) {
            continue;
        }
        kept.push(c);
    }
    kept.into_iter().collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Making a list
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    First,
    Surname,
    Full,
    Invented,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub kind: Kind,
    pub sex: Sex,
    /// A decade of birth, or None for any.
    pub decade: Option<u32>,
    pub variety: Variety,
    pub style: Style,
    /// Where the first names were given (surnames and full names are the United States' only).
    pub country: Country,
    /// For invented names: a second, family name in the same style.
    pub family: bool,
    pub count: usize,
}

impl Default for Wanted {
    fn default() -> Self {
        Wanted { kind: Kind::Surname, sex: Sex::Either, decade: None, variety: Variety::Varied, style: Style::Soft, country: Country::UnitedStates, family: false, count: 10 }
    }
}

/// Why names can't be made, if they can't.
pub fn unavailable(book: &Book, wanted: &Wanted) -> Option<&'static str> {
    match wanted.kind {
        Kind::Full if wanted.country != Country::UnitedStates => Some("Surnames are only packed for the United States, so full names can't be made for this country. Choose first names."),
        Kind::First | Kind::Full if !book.has_first_in(wanted.country) => Some("First names aren't packed into this copy of Limoniter."),
        Kind::Surname | Kind::Full if !book.has_surnames() => Some("Surnames aren't packed into this copy of Limoniter."),
        Kind::Invented if wanted.style == Style::Surname && !book.has_surnames() => Some("Surnames aren't packed into this copy of Limoniter."),
        _ => None,
    }
}

/// A list of names, none twice (as far as the lists allow).
pub fn make(book: &Book, rng: &mut Rng, wanted: &Wanted) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if unavailable(book, wanted).is_some() {
        return out;
    }
    let mut tries = 0;
    while out.len() < wanted.count && tries < wanted.count * 30 + 30 {
        tries += 1;
        let name = match wanted.kind {
            Kind::First => book.first_name_in(rng, wanted.country, wanted.sex, wanted.decade, wanted.variety),
            Kind::Surname => book.surname(rng, wanted.variety),
            Kind::Full => book.full_name(rng, wanted.sex, wanted.decade, wanted.variety),
            Kind::Invented => invented(rng, wanted.style, book).and_then(|first| if wanted.family { invented(rng, wanted.style, book).map(|family| format!("{first} {family}")) } else { Some(first) }),
        };
        match name {
            Some(name) if !out.contains(&name) => out.push(name),
            Some(_) => {}
            None => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SURNAMES: &str = "Smith 100\nJohnson 80\nWilliams 60\nBrown 50\nJones 40\nGarcia 30\nMiller 20\nDavis 10\nMartinez 9\nAnderson 8\n";
    // A made-up fixture for the tests alone: the program's own first.bin holds only what the SSA published.
    const FIRST: &str = "1950 F Alpha 100\n1950 F Beta 50\n1950 M Gamma 90\n1990 F Delta 70\n1990 M Epsilon 60\n1990 M Gamma 20\n";

    fn book() -> Book {
        Book::from_texts(SURNAMES, FIRST)
    }

    #[test]
    fn packed_surnames_are_the_censuss() {
        let b = Book::packed();
        assert!(b.surname_count() >= 4000);
        assert_eq!(b.surnames[0].0, "Smith");
        let mut rng = Rng::new(1);
        for _ in 0..200 {
            let s = b.surname(&mut rng, Variety::Typical).unwrap();
            assert!(b.surnames.iter().any(|(n, _)| *n == s));
        }
    }

    #[test]
    fn the_packed_first_names_cover_every_decade() {
        let b = Book::packed();
        assert!(b.has_first());
        for decade in FIRST_DECADES.step_by(10) {
            for female in [true, false] {
                assert!(b.first.iter().any(|e| e.decade == decade && e.female == female), "{decade}s, female {female}");
            }
        }
        assert!(b.first.iter().any(|e| e.decade == 1880 && e.female && e.name == "Mary"));
    }

    #[test]
    fn every_country_has_names_for_both_sexes_and_says_which_decades() {
        let b = Book::packed();
        for country in Country::ALL {
            assert!(b.has_first_in(country), "{country:?}");
            let decades = b.decades(country);
            assert!(decades.len() >= 2, "{country:?}");
            let mut rng = Rng::new(4);
            for sex in [Sex::Female, Sex::Male] {
                let list = make(b, &mut rng, &Wanted { kind: Kind::First, sex, country, count: 12, ..Wanted::default() });
                assert_eq!(list.len(), 12, "{country:?}");
                assert!(list.iter().all(|n| n.chars().all(|c| c.is_alphabetic() || c == '-' || c == '\'')), "{list:?}");
            }
        }
        assert!(b.decades(Country::France).contains(&1950));
        // Known names: Marie leads French girls of 1900, and Norway's list has its own letters.
        let marie = b.entries(Country::France).iter().find(|e| e.decade == 1900 && e.female).unwrap();
        assert_eq!(marie.name, "Marie");
        assert!(b.entries(Country::Norway).iter().any(|e| e.name.contains('ø') || e.name.contains('å') || e.name.contains('æ')));
        assert!(b.entries(Country::UnitedKingdom).iter().any(|e| e.name == "Olivia" && e.female));
        assert!(b.entries(Country::Ireland).iter().any(|e| e.decade == 1960 && e.name == "Mary" && e.female));
    }

    #[test]
    fn a_country_gives_only_its_own_decades_and_surnames_stay_american() {
        let b = Book::packed();
        let mut rng = Rng::new(8);
        assert!(b.first_name_in(&mut rng, Country::UnitedKingdom, Sex::Female, Some(1950), Variety::Typical).is_none());
        let full = Wanted { kind: Kind::Full, country: Country::France, ..Wanted::default() };
        assert!(unavailable(b, &full).is_some());
        assert!(make(b, &mut rng, &full).is_empty());
        let us = Wanted { kind: Kind::Full, ..Wanted::default() };
        assert!(unavailable(b, &us).is_none());
    }

    #[test]
    fn first_names_follow_sex_and_decade() {
        let b = book();
        let mut rng = Rng::new(7);
        for _ in 0..50 {
            assert!(["Alpha", "Beta"].contains(&b.first_name(&mut rng, Sex::Female, Some(1950), Variety::Typical).unwrap().as_str()));
            assert_eq!(b.first_name(&mut rng, Sex::Female, Some(1990), Variety::Typical).unwrap(), "Delta");
            assert!(["Gamma", "Epsilon"].contains(&b.first_name(&mut rng, Sex::Male, None, Variety::Even).unwrap().as_str()));
        }
        assert!(b.first_name(&mut rng, Sex::Male, Some(1800), Variety::Typical).is_none());
    }

    #[test]
    fn typical_favours_common_names_and_even_does_not() {
        let b = book();
        let mut rng = Rng::new(3);
        let mut smiths = |v| (0..2000).filter(|_| b.surname(&mut rng, v).unwrap() == "Smith").count();
        let typical = smiths(Variety::Typical);
        let even = smiths(Variety::Even);
        assert!(typical > 400 && typical < 600, "{typical}");
        assert!(even > 120 && even < 280, "{even}");
    }

    #[test]
    fn full_names_have_both_parts_and_lists_have_no_repeats() {
        let b = book();
        let mut rng = Rng::new(11);
        let w = Wanted { kind: Kind::Full, count: 5, ..Wanted::default() };
        let list = make(&b, &mut rng, &w);
        assert_eq!(list.len(), 5);
        assert!(list.iter().all(|n| n.split(' ').count() == 2));
        let mut sorted = list.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 5);
        // Asking for more than there are gives what there are.
        let all = make(&b, &mut rng, &Wanted { kind: Kind::Surname, count: 50, variety: Variety::Even, ..Wanted::default() });
        assert_eq!(all.len(), 10);
    }

    #[test]
    fn without_first_names_those_kinds_say_so_and_make_nothing() {
        let b = Book::from_texts(SURNAMES, "");
        let w = Wanted { kind: Kind::First, ..Wanted::default() };
        assert!(unavailable(&b, &w).is_some());
        assert!(make(&b, &mut Rng::new(1), &w).is_empty());
        assert!(unavailable(&b, &Wanted { kind: Kind::Surname, ..Wanted::default() }).is_none());
        assert!(unavailable(&b, &Wanted { kind: Kind::Invented, ..Wanted::default() }).is_none());
    }

    #[test]
    fn invented_names_are_made_in_every_style() {
        let b = Book::packed();
        let mut rng = Rng::new(5);
        for style in Style::ALL {
            let list = make(b, &mut rng, &Wanted { kind: Kind::Invented, style, count: 12, ..Wanted::default() });
            assert!(list.len() >= 10, "{style:?}: {list:?}");
            for name in &list {
                assert!(name.chars().next().unwrap().is_uppercase());
                assert!(name.chars().all(|c| c.is_alphabetic()), "{name}");
                assert!((3..=14).contains(&name.chars().count()), "{name}");
            }
        }
    }

    #[test]
    fn like_real_surnames_are_not_real_ones() {
        let b = Book::packed();
        let mut rng = Rng::new(9);
        for _ in 0..100 {
            let n = b.surname_like(&mut rng).unwrap();
            assert!(!b.surnames.iter().any(|(s, _)| s.eq_ignore_ascii_case(&n)), "{n}");
        }
    }

    #[test]
    fn a_family_name_is_a_second_word() {
        let b = Book::packed();
        let list = make(b, &mut Rng::new(2), &Wanted { kind: Kind::Invented, family: true, style: Style::Elvish, count: 4, ..Wanted::default() });
        assert!(list.iter().all(|n| n.split(' ').count() == 2));
    }

    #[test]
    fn tidying_breaks_up_runs() {
        assert_eq!(tidy("aaab"), "aab");
        assert!(!tidy("kthrgzzx").contains("thrgz"));
    }
}
