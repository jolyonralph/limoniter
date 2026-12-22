//! Semantic colouring: what a language server knows about each name (a type, a function, a parameter, a constant),
//! laid over the grammar's colours, which only know how a word looks. A server sends tokens as numbers (the line
//! counted from the last token, the column, the length, a kind and some modifiers, in a legend it gives); they're
//! kept by line, each line with a fingerprint of its text, so that after an edit the lines that changed lose their
//! tokens at once (instead of being coloured wrongly) and the rest stay until the server has answered again.

use eframe::egui::Color32;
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
    /// By line, in order.
    pub lines: Vec<LineTokens>,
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

/// How a token is to be drawn: a colour if the theme has one for its kind (else the grammar's stays), italic and struck out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub from: usize,
    pub to: usize,
    pub colour: Option<Color32>,
    pub italic: bool,
    pub strike: bool,
}

/// The scopes a kind of token is looked up by in the syntax colour scheme, the first with a colour of its own winning.
fn scopes_for(kind: &str) -> &'static [&'static str] {
    match kind {
        "namespace" | "module" => &["entity.name.namespace", "entity.name.module", "support.other.namespace"],
        "type" | "class" | "struct" | "enum" | "interface" | "typeParameter" | "builtinType" | "selfTypeKeyword" => &["entity.name.type", "entity.name.class", "support.type", "support.class", "storage.type"],
        "function" | "method" => &["entity.name.function", "support.function", "meta.function-call"],
        "macro" => &["entity.name.function.macro", "support.function.macro", "entity.name.macro", "entity.name.function"],
        "parameter" => &["variable.parameter"],
        "variable" => &["variable.other", "variable"],
        "property" | "field" => &["variable.other.member", "variable.other.property", "support.variable.property", "meta.property"],
        "enumMember" => &["variable.other.enummember", "constant.other.enum", "constant.other", "constant"],
        "decorator" | "attribute" => &["meta.annotation", "entity.name.function.decorator", "storage.type.annotation"],
        _ => &[],
    }
}

thread_local! {
    /// What each kind's colour is in each syntax colour scheme, kept so that the scheme isn't searched every frame.
    static COLOURS: std::cell::RefCell<HashMap<(String, String), Option<Color32>>> = std::cell::RefCell::new(HashMap::new());
}

/// The colour the syntax scheme gives a kind of token, if it gives one that differs from plain text.
pub fn colour_of_kind(kind: &str) -> Option<Color32> {
    if scopes_for(kind).is_empty() {
        return None;
    }
    let scheme = crate::theme::syntax_scheme();
    if let Some(known) = COLOURS.with(|c| c.borrow().get(&(scheme.clone(), kind.to_string())).copied()) {
        return known;
    }
    let found = crate::highlight::engine().and_then(|engine| {
        let theme = engine.scheme(&scheme);
        let highlighter = syntect::highlighting::Highlighter::new(&theme);
        let plain = highlighter.get_default().foreground;
        scopes_for(kind).iter().find_map(|name| {
            let scope = syntect::parsing::Scope::new(name).ok()?;
            let fore = highlighter.style_for_stack(&[scope]).foreground;
            (fore != plain).then(|| Color32::from_rgb(fore.r, fore.g, fore.b))
        })
    });
    COLOURS.with(|c| c.borrow_mut().insert((scheme, kind.to_string()), found));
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
    let char_at = |u: usize| units.partition_point(|x| *x < u).min(units.len() - 1);
    found
        .tokens
        .iter()
        .filter_map(|t| {
            let kind = tokens.legend.kinds.get(t.kind as usize)?;
            let colour = colour_of_kind(kind);
            let strike = tokens.legend.modifier(t.mods, "deprecated");
            let italic = tokens.legend.modifier(t.mods, "readonly") || tokens.legend.modifier(t.mods, "static");
            if colour.is_none() && !strike && !italic {
                return None;
            }
            let (a, z) = (char_at(t.start), char_at(t.start + t.len));
            (a < z).then(|| Span { from: columns[a], to: columns[z], colour, italic, strike })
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
