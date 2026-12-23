//! Semantic colouring: what a language server knows about each name (a type, a function, a parameter, a constant),
//! laid over the grammar's colours, which only know how a word looks. A server sends tokens as numbers (the line
//! counted from the last token, the column, the length, a kind and some modifiers, in a legend it gives); they're
//! kept by line, each line with a fingerprint of its text, so that after an edit the lines that changed lose their
//! tokens at once (instead of being coloured wrongly) and the rest stay until the server has answered again.

use eframe::egui::Color32;
use crate::semantic_theme::SemanticRules;
use serde_json::Value;
use std::collections::HashMap;

/// What a server calls its kinds of token and their modifiers: the numbers in its tokens index these.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Legend {
    pub kinds: Vec<String>,
    pub modifiers: Vec<String>,
}

impl Legend {
    /// From a server's `semanticTokensProvider`.
    pub fn from_provider(provider: &Value) -> Legend {
        let names = |key: &str| provider.pointer(&format!("/legend/{key}")).and_then(Value::as_array).map(|list| list.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
        Legend { kinds: names("tokenTypes"), modifiers: names("tokenModifiers") }
    }

    /// The names of the modifiers a token has.
    pub fn modifier_names(&self, mods: u32) -> Vec<&str> {
        self.modifiers.iter().enumerate().filter(|(bit, _)| *bit < 32 && mods & (1 << bit) != 0).map(|(_, m)| m.as_str()).collect()
    }

    #[cfg(test)]
    fn modifier(&self, mods: u32, name: &str) -> bool {
        self.modifiers.iter().position(|m| m == name).is_some_and(|bit| bit < 32 && mods & (1 << bit) != 0)
    }
}

/// One token: where it starts and how long it is (in UTF-16 units), its kind (an index in the legend) and its modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub start: usize,
    pub len: usize,
    pub kind: u32,
    pub mods: u32,
}

/// The tokens on one line, with a fingerprint of the line's text when they were placed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineTokens {
    pub line: usize,
    pub hash: u64,
    pub tokens: Vec<Token>,
}

/// A document's tokens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub legend: Legend,
    /// What the server calls this answer, to ask for what has changed since.
    pub result_id: Option<String>,
    /// The numbers as the server sent them (so a delta can be applied), and the document version they're for.
    pub data: Vec<u32>,
    pub version: u64,
    /// Whether a full answer (or a delta on one) is in here, so that `data` and `result_id` are the server's whole set.
    /// Until then only what a range answer gave is.
    pub complete: bool,
    /// The document version the last range answer was for.
    pub ranged_at: u64,
    /// By line, in order.
    pub lines: Vec<LineTokens>,
}

impl Tokens {
    /// The one set of tokens after a range answer for lines `first` to `last` of document version `version`: the
    /// lines asked about are replaced, the rest stay (each guarded by its fingerprint), and a full set's numbers and
    /// result id are kept, so that a delta still applies to them.
    pub fn after_range(previous: Option<Tokens>, legend: Legend, version: u64, first: usize, last: usize, ranged: Vec<LineTokens>) -> Tokens {
        let mut tokens = previous.unwrap_or_default();
        tokens.legend = legend;
        tokens.lines.retain(|l| l.line < first || l.line > last);
        tokens.lines.extend(ranged);
        tokens.lines.sort_by_key(|l| l.line);
        if !tokens.complete {
            tokens.version = version;
        }
        tokens.ranged_at = version;
        tokens
    }

    /// The set after a full answer, or a delta applied to the full set: it replaces every line, ranges included.
    pub fn after_full(legend: Legend, result_id: Option<String>, data: Vec<u32>, version: u64, lines: Vec<LineTokens>, ranged_at: u64) -> Tokens {
        Tokens { legend, result_id, data, version, complete: true, ranged_at, lines }
    }
}

/// Turns the server's numbers into tokens by line: (line, token) in order.
pub fn decode(data: &[u32]) -> Vec<(usize, Token)> {
    let (mut line, mut start) = (0usize, 0usize);
    let (chunks, _) = data.as_chunks::<5>();
    chunks
        .iter()
        .map(|t| {
            if t[0] > 0 {
                line += t[0] as usize;
                start = 0;
            }
            start += t[1] as usize;
            (line, Token { start, len: t[2] as usize, kind: t[3], mods: t[4] })
        })
        .collect()
}

/// Groups decoded tokens by line, giving each line the fingerprint of its text.
pub fn group(decoded: &[(usize, Token)], line_hash: &dyn Fn(usize) -> Option<u64>) -> Vec<LineTokens> {
    let mut out: Vec<LineTokens> = Vec::new();
    for (line, token) in decoded {
        match out.last_mut() {
            Some(last) if last.line == *line => last.tokens.push(*token),
            _ => {
                let Some(hash) = line_hash(*line) else { continue };
                out.push(LineTokens { line: *line, hash, tokens: vec![*token] });
            }
        }
    }
    out
}

/// Applies a delta's edits (start, how many numbers to delete, the numbers to put there) to the numbers kept.
pub fn apply_delta(data: &mut Vec<u32>, edits: &Value) -> bool {
    let Some(list) = edits.as_array() else { return false };
    // From the last back, so the places of the earlier ones hold.
    let mut parsed: Vec<(usize, usize, Vec<u32>)> = Vec::new();
    for edit in list {
        let (Some(start), Some(delete)) = (edit.get("start").and_then(Value::as_u64), edit.get("deleteCount").and_then(Value::as_u64)) else { return false };
        let new = edit.get("data").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_u64().map(|n| n as u32)).collect()).unwrap_or_default();
        parsed.push((start as usize, delete as usize, new));
    }
    parsed.sort_by_key(|(start, ..)| std::cmp::Reverse(*start));
    for (start, delete, new) in parsed {
        if start + delete > data.len() {
            return false;
        }
        data.splice(start..start + delete, new);
    }
    true
}

/// The numbers in an answer to a full or range request.
pub fn data_of(result: &Value) -> Option<Vec<u32>> {
    Some(result.get("data")?.as_array()?.iter().filter_map(|v| v.as_u64().map(|n| n as u32)).collect())
}

/// How a token is to be drawn: a colour if the theme has one for its kind (else the grammar's stays), italic, bold, underlined and struck out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub from: usize,
    pub to: usize,
    pub colour: Option<Color32>,
    pub italic: bool,
    pub strike: bool,
    pub bold: bool,
    pub underline: bool,
}

/// How a token ends up looking: a colour if the theme or the syntax scheme has one for it (else the grammar's stays),
/// and the styles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub colour: Option<Color32>,
    pub italic: bool,
    pub strike: bool,
    pub bold: bool,
    pub underline: bool,
}

/// Works out a token's look: what the theme's own semantic rules say first; where they say nothing, the syntax scheme's
/// colour for the scopes VS Code's fallback map names, and Limoniter's usual styles (readonly and static in italics,
/// deprecated struck out). `scheme_colour` finds a scope's colour in the syntax scheme.
pub fn look_of(rules: Option<&SemanticRules>, scheme_colour: &dyn Fn(&str) -> Option<Color32>, kind: &str, modifiers: &[&str]) -> Look {
    let said = rules.map(|r| r.resolve(kind, modifiers)).unwrap_or_default();
    let colour = said.colour.or_else(|| crate::semantic_theme::fallback_scopes(kind, modifiers).into_iter().find_map(scheme_colour));
    let has = |m: &str| modifiers.contains(&m);
    Look { colour, italic: said.italic.unwrap_or(has("readonly") || has("static")), strike: said.strike.unwrap_or(has("deprecated")), bold: said.bold.unwrap_or(false), underline: said.underline.unwrap_or(false) }
}

thread_local! {
    /// What each kind of token (with its modifiers) looks like in each syntax colour scheme, kept so that the scheme
    /// isn't searched every frame.
    static LOOKS: std::cell::RefCell<HashMap<(String, String), Look>> = std::cell::RefCell::new(HashMap::new());
}

/// The look the current theme gives a kind of token with some modifiers.
pub fn look(kind: &str, modifiers: &[&str]) -> Look {
    let scheme = crate::theme::syntax_scheme();
    let key = (scheme.clone(), format!("{kind}.{}", modifiers.join(".")));
    if let Some(known) = LOOKS.with(|c| c.borrow().get(&key).copied()) {
        return known;
    }
    let rules = crate::vsix::semantic_rules(&scheme);
    let found = match crate::highlight::engine() {
        Some(engine) => {
            let theme = engine.scheme(&scheme);
            let highlighter = syntect::highlighting::Highlighter::new(&theme);
            let plain = highlighter.get_default().foreground;
            let colour = |name: &str| {
                let scope = syntect::parsing::Scope::new(name).ok()?;
                let fore = highlighter.style_for_stack(&[scope]).foreground;
                (fore != plain).then(|| Color32::from_rgb(fore.r, fore.g, fore.b))
            };
            look_of(rules.as_deref(), &colour, kind, modifiers)
        }
        None => look_of(rules.as_deref(), &|_| None, kind, modifiers),
    };
    LOOKS.with(|c| c.borrow_mut().insert(key, found));
    found
}

/// The spans to draw over a line's own colours, in the line's columns, while the line is as it was when its tokens came.
pub fn spans_on_line(tokens: &Tokens, line: usize, text: &str) -> Vec<Span> {
    let Ok(at) = tokens.lines.binary_search_by_key(&line, |l| l.line) else { return Vec::new() };
    let found = &tokens.lines[at];
    if found.hash != crate::inlay::line_hash(text) {
        return Vec::new();
    }
    // Units to characters to columns.
    let mut columns = Vec::with_capacity(text.len() + 1);
    let mut column = 0;
    let mut units = Vec::with_capacity(text.len() + 1);
    let mut unit = 0;
    for c in text.chars() {
        columns.push(column);
        units.push(unit);
        column = crate::text_buffer::next_visual(column, c);
        unit += c.len_utf16();
    }
    columns.push(column);
    units.push(unit);
    let mut looks: HashMap<(u32, u32), Look> = HashMap::new();
    let char_at = |u: usize| units.partition_point(|x| *x < u).min(units.len() - 1);
    found
        .tokens
        .iter()
        .filter_map(|t| {
            let kind = tokens.legend.kinds.get(t.kind as usize)?;
            let Look { colour, italic, strike, bold, underline } = *looks.entry((t.kind, t.mods)).or_insert_with(|| look(kind, &tokens.legend.modifier_names(t.mods)));
            if colour.is_none() && !strike && !italic && !bold && !underline {
                return None;
            }
            let (a, z) = (char_at(t.start), char_at(t.start + t.len));
            (a < z).then(|| Span { from: columns[a], to: columns[z], colour, italic, strike, bold, underline })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_become_tokens_by_line() {
        // Line 0: a token at 4, another 6 further on; line 2: one at 1.
        let data = [0, 4, 3, 1, 0, 0, 6, 2, 2, 5, 2, 1, 4, 0, 0];
        let tokens = decode(&data);
        assert_eq!(tokens.iter().map(|(l, t)| (*l, t.start, t.len, t.kind)).collect::<Vec<_>>(), [(0, 4, 3, 1), (0, 10, 2, 2), (2, 1, 4, 0)]);
        let lines = group(&tokens, &|l| Some(l as u64));
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].tokens.len(), 2);
    }

    #[test]
    fn a_delta_changes_the_numbers_kept() {
        let mut data = vec![0, 0, 1, 0, 0, 1, 0, 2, 0, 0, 1, 0, 3, 0, 0];
        // Replace the second token with two, and delete the third.
        let edits = json!([{ "start": 5, "deleteCount": 5, "data": [1, 0, 4, 1, 0, 0, 5, 1, 1, 0] }, { "start": 10, "deleteCount": 5, "data": [] }]);
        assert!(apply_delta(&mut data, &edits));
        assert_eq!(data, [0, 0, 1, 0, 0, 1, 0, 4, 1, 0, 0, 5, 1, 1, 0]);
        assert!(!apply_delta(&mut data, &json!([{ "start": 99, "deleteCount": 1 }])));
    }

    #[test]
    fn the_legend_comes_from_the_provider_and_modifiers_are_bits() {
        let legend = Legend::from_provider(&json!({ "legend": { "tokenTypes": ["type", "function"], "tokenModifiers": ["declaration", "deprecated", "readonly"] } }));
        assert_eq!(legend.kinds, ["type", "function"]);
        assert!(legend.modifier(0b010, "deprecated") && !legend.modifier(0b010, "readonly") && legend.modifier(0b100, "readonly"));
    }

    #[test]
    fn a_themes_bold_and_underline_reach_the_spans() {
        let rules = SemanticRules::parse(serde_json::json!({ "class": { "bold": true, "underline": true }, "function": { "foreground": "#00ff00" } }).as_object().unwrap(), None, Color32::BLACK);
        let none = |_: &str| None;
        let class = look_of(Some(&rules), &none, "class", &[]);
        assert!(class.bold && class.underline && class.colour.is_none());
        let function = look_of(Some(&rules), &none, "function", &[]);
        assert!(!function.bold && !function.underline);
    }

    #[test]
    fn a_theme_colours_a_readonly_variable_and_strikes_out_a_deprecated_function() {
        let rules = SemanticRules::parse(
            serde_json::json!({ "variable.readonly": "#ff0000", "function": "#00ff00", "*.deprecated": { "strikethrough": true }, "variable": { "italic": false } }).as_object().unwrap(),
            None,
            Color32::BLACK,
        );
        let none = |_: &str| None;
        let constant = look_of(Some(&rules), &none, "variable", &["readonly"]);
        assert_eq!(constant.colour, Some(Color32::from_rgb(255, 0, 0)));
        assert!(!constant.italic, "the theme turns the usual italics off");
        let old = look_of(Some(&rules), &none, "function", &["deprecated"]);
        assert_eq!(old.colour, Some(Color32::from_rgb(0, 255, 0)));
        assert!(old.strike);
        // Without the theme's rules, the usual styles.
        assert!(look_of(None, &none, "variable", &["readonly"]).italic);
        assert!(look_of(None, &none, "function", &["deprecated"]).strike);
    }

    #[test]
    fn without_a_say_in_the_theme_the_scopes_colour_it() {
        let scheme = |scope: &str| (scope == "variable.other.constant").then_some(Color32::from_rgb(1, 2, 3));
        assert_eq!(look_of(None, &scheme, "variable", &["readonly"]).colour, Some(Color32::from_rgb(1, 2, 3)), "the readonly scope first");
        assert_eq!(look_of(None, &scheme, "variable", &[]).colour, None);
        let only_other = |scope: &str| (scope == "variable.other").then_some(Color32::from_rgb(4, 5, 6));
        assert_eq!(look_of(None, &only_other, "variable", &["readonly"]).colour, Some(Color32::from_rgb(4, 5, 6)), "then the plainer ones");
        // A theme's rule for the kind beats the scheme, and a rule for another kind changes nothing.
        let rules = SemanticRules::parse(serde_json::json!({ "variable": "#0000ff" }).as_object().unwrap(), None, Color32::BLACK);
        assert_eq!(look_of(Some(&rules), &scheme, "variable", &["readonly"]).colour, Some(Color32::from_rgb(0, 0, 255)));
        assert_eq!(look_of(Some(&rules), &scheme, "function", &[]).colour, None);
    }

    fn line(n: usize, tokens: &[(usize, u32)]) -> LineTokens {
        LineTokens { line: n, hash: n as u64, tokens: tokens.iter().map(|(start, kind)| Token { start: *start, len: 2, kind: *kind, mods: 0 }).collect() }
    }

    #[test]
    fn ranges_fill_in_until_the_full_answer_and_a_delta_then_applies_to_it() {
        let legend = Legend { kinds: vec!["type".into(), "function".into()], modifiers: vec![] };
        // Nothing yet: a range for lines 2 to 3 answers first.
        let set = Tokens::after_range(None, legend.clone(), 1, 2, 3, vec![line(2, &[(0, 0)]), line(3, &[(1, 1)])]);
        assert!(!set.complete && set.data.is_empty());
        assert_eq!(set.lines.iter().map(|l| l.line).collect::<Vec<_>>(), [2, 3]);
        // The full answer arrives, and is the set (its numbers: line 0 col 0, line 2 col 0, line 3 col 1).
        let data = vec![0, 0, 2, 0, 0, 2, 0, 2, 0, 0, 1, 1, 2, 1, 0];
        let lines = group(&decode(&data), &|l| Some(l as u64));
        let full = Tokens::after_full(legend.clone(), Some("a".into()), data, 1, lines, set.ranged_at);
        assert!(full.complete);
        assert_eq!(full.lines.iter().map(|l| l.line).collect::<Vec<_>>(), [0, 2, 3]);
        // The text changes (version 2): a range answers for lines 3 to 4 before the delta. It changes those lines and
        // leaves the full set's numbers and id as they were.
        let ranged = Tokens::after_range(Some(full.clone()), legend.clone(), 2, 3, 4, vec![line(3, &[(5, 0)]), line(4, &[(0, 1)])]);
        assert!(ranged.complete && ranged.version == 1 && ranged.ranged_at == 2, "still the full set of version 1, with a range of version 2 in it");
        assert_eq!(ranged.result_id.as_deref(), Some("a"));
        assert_eq!(ranged.data, full.data);
        assert_eq!(ranged.lines.iter().map(|l| (l.line, l.tokens[0].start)).collect::<Vec<_>>(), [(0, 0), (2, 0), (3, 5), (4, 0)]);
        // The delta is applied to the full set's numbers, and the whole set is what it says.
        let mut data = ranged.data.clone();
        assert!(apply_delta(&mut data, &json!([{ "start": 10, "deleteCount": 5, "data": [1, 5, 2, 0, 0, 1, 0, 2, 1, 0] }])));
        let lines = group(&decode(&data), &|l| Some(l as u64));
        let merged = Tokens::after_full(legend, Some("b".into()), data, 2, lines, ranged.ranged_at);
        assert_eq!(merged.lines.iter().map(|l| (l.line, l.tokens[0].start)).collect::<Vec<_>>(), [(0, 0), (2, 0), (3, 5), (4, 0)]);
        assert_eq!(merged.version, 2);
    }

    #[test]
    fn spans_are_in_columns_and_only_while_the_line_is_unchanged() {
        crate::highlight::load_now();
        let text = "\tlet é: Foo = 1;";
        let tokens = Tokens {
            legend: Legend { kinds: vec!["type".into()], modifiers: vec!["deprecated".into()] },
            lines: vec![LineTokens { line: 3, hash: crate::inlay::line_hash(text), tokens: vec![Token { start: 8, len: 3, kind: 0, mods: 1 }] }],
            ..Default::default()
        };
        let spans = spans_on_line(&tokens, 3, text);
        let tab = crate::text_buffer::visual_len("\t");
        assert_eq!(spans.len(), 1);
        assert_eq!((spans[0].from, spans[0].to), (tab + 7, tab + 10), "Foo starts after \"let é: \": the é is one unit");
        assert!(spans[0].strike && !spans[0].italic);
        assert!(spans_on_line(&tokens, 3, "\tlet é: Foo = 12;").is_empty(), "the line was edited");
        assert!(spans_on_line(&tokens, 4, text).is_empty());
    }
}
