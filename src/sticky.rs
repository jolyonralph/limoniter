//! Sticky headers: the lines of the scopes the top of the view is inside (the function, the class, the `impl`, a
//! short `if` or `for`) stay pinned along the top as the text scrolls, up to a number the person chooses. Where a
//! language server tells the file's symbols (`textDocument/documentSymbol`) the scopes come from those; elsewhere
//! they're found from how the lines are indented, as folding finds them.

use crate::text_buffer::TextBuffer;
use serde_json::Value;

/// How far back a header is looked for.
const LOOK_BACK: usize = 4000;

/// A control-flow scope this short (in lines) is pinned; a longer one is more clutter than help.
const SHORT: usize = 40;

/// A stretch of the file that has a header: the line to pin, and the last line inside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub header: usize,
    pub end: usize,
}

/// The scopes in a server's answer to `documentSymbol`, whether nested (with ranges) or flat, in order of their headers.
pub fn parse_symbols(result: &Value) -> Vec<Scope> {
    fn walk(list: &[Value], out: &mut Vec<Scope>) {
        for symbol in list {
            // Containers and callables; a variable or a constant isn't a scope to be inside.
            let kind = symbol.get("kind").and_then(Value::as_u64).unwrap_or(0);
            let range = symbol.get("range").or_else(|| symbol.pointer("/location/range"));
            if matches!(kind, 2 | 3 | 5 | 6 | 9 | 10 | 11 | 12 | 23)
                && let Some(range) = range
                && let (Some(start), Some(end)) = (range.pointer("/start/line").and_then(Value::as_u64), range.pointer("/end/line").and_then(Value::as_u64))
            {
                // The name's own line, as the range may begin with attributes or comments above it.
                let header = symbol.pointer("/selectionRange/start/line").and_then(Value::as_u64).unwrap_or(start);
                out.push(Scope { header: header as usize, end: end as usize });
            }
            if let Some(children) = symbol.get("children").and_then(Value::as_array) {
                walk(children, out);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(list) = result.as_array() {
        walk(list, &mut out);
    }
    out.sort_by_key(|s| (s.header, std::cmp::Reverse(s.end)));
    out
}

/// Picks how many headers to pin. Each pinned row hides a line of the text, so the headers must be those of the
/// first line still showing: the most `k` for which the line `k` rows down still has `k` headers above it.
/// `headers_for(line)` says a line's headers, outermost first.
fn settle(top: usize, most: usize, headers_for: &dyn Fn(usize) -> Vec<usize>) -> Vec<usize> {
    // The header at row `i` is only worth pinning if its own line is above where the row would show it.
    let scrolled = |found: Vec<usize>| -> Vec<usize> { found.into_iter().enumerate().filter(|(i, line)| *line < top + *i).map(|(_, line)| line).collect() };
    let most = scrolled(headers_for(top)).len().min(most);
    for k in (1..=most).rev() {
        let found = scrolled(headers_for(top + k));
        if found.len() >= k {
            return found[..k].to_vec();
        }
    }
    Vec::new()
}

/// The header lines to pin when the view's first line is `top`, from a server's scopes: the outermost first.
pub fn pinned_from_scopes(scopes: &[Scope], top: usize, most: usize) -> Vec<usize> {
    settle(top, most, &|line| {
        let mut found: Vec<usize> = scopes.iter().filter(|s| s.header < line && s.end >= line).map(|s| s.header).collect();
        found.dedup();
        found
    })
}

fn indent_of(line: &str) -> Option<usize> {
    if line.trim().is_empty() {
        return None;
    }
    let tab = crate::text_buffer::tab_size();
    let mut width = 0;
    for c in line.chars() {
        match c {
            ' ' => width += 1,
            '\t' => width = (width / tab + 1) * tab,
            _ => break,
        }
    }
    Some(width)
}

/// Lines that open nothing worth pinning: comments, and the ones that only close.
fn not_a_header(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') || t.starts_with('#') || t.starts_with(['}', ')', ']'])
}

/// Whether a line opens an `if`, a loop or the like, which is pinned only when short.
fn is_control(line: &str) -> bool {
    let word: String = line.trim_start().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    matches!(word.as_str(), "if" | "else" | "elif" | "for" | "while" | "loop" | "match" | "switch" | "try" | "catch" | "with" | "do" | "unless" | "until" | "foreach")
}

/// The headers of the lines above `line`, outermost first, found by indentation: each earlier line less indented
/// than the one after it. A control-flow line counts when its scope is short.
fn headers_above(buffer: &TextBuffer, line: usize, most: usize) -> Vec<usize> {
    let mut at = line;
    // A blank line takes the next line with something on it.
    let mut indent = loop {
        if at >= buffer.line_count() || at > line + 50 {
            return Vec::new();
        }
        if let Some(i) = indent_of(&buffer.line(at)) {
            break i;
        }
        at += 1;
    };
    let mut found: Vec<usize> = Vec::new();
    let from = line.saturating_sub(LOOK_BACK);
    let mut n = line;
    while n > from && indent > 0 {
        n -= 1;
        let text = buffer.line(n);
        let Some(here) = indent_of(&text) else { continue };
        if here >= indent {
            continue;
        }
        indent = here;
        if not_a_header(&text) {
            continue;
        }
        if is_control(&text) && buffer.fold_end(n).is_none_or(|end| end - n > SHORT) {
            continue;
        }
        found.push(n);
    }
    found.reverse();
    found.truncate(most);
    found
}

/// The header lines to pin for a view starting at `top`: from the server's scopes if it gave any for this text,
/// else from how the lines are indented. The outermost first, at most `most`.
pub fn pinned(buffer: &TextBuffer, scopes: Option<&[Scope]>, top: usize, most: usize) -> Vec<usize> {
    if most == 0 || top == 0 || top >= buffer.line_count() {
        return Vec::new();
    }
    if let Some(scopes) = scopes {
        return pinned_from_scopes(scopes, top, most);
    }
    settle(top, most, &|line| headers_above(buffer, line, usize::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn buffer(text: &str) -> TextBuffer {
        let mut b = TextBuffer::default();
        b.set_content(text.lines().map(String::from).collect());
        b
    }

    // Lines: 0 struct, 1 impl, 2 fn run, 3 let, 4 for, 5 to 12 the loop's body, 13 its end, 14 let, 15 and 16 closing.
    fn source() -> String {
        let body: String = (0..8).map(|i| format!("            a += {i};\n")).collect();
        format!("struct S;\nimpl S {{\n    fn run(&self) {{\n        let a = 1;\n        for i in 0..3 {{\n{body}        }}\n        let b = 2;\n    }}\n}}\n")
    }

    #[test]
    fn indented_scopes_above_the_view_are_pinned_outermost_first() {
        let b = buffer(&source());
        // Three pinned rows cover lines 6 to 8, so the headers are those of line 9: inside the loop.
        assert_eq!(pinned(&b, None, 6, 5), [1, 2, 4]);
        // Limited to two.
        assert_eq!(pinned(&b, None, 6, 2), [1, 2]);
        // Further on, three pinned rows would hide the loop's end, so the loop's header goes.
        assert_eq!(pinned(&b, None, 10, 5), [1, 2]);
        // At the top, or with the setting at nothing, none.
        assert!(pinned(&b, None, 0, 5).is_empty() && pinned(&b, None, 6, 0).is_empty());
    }

    #[test]
    fn a_long_if_or_for_isnt_pinned() {
        let body: String = (0..60).map(|i| format!("        x += {i};\n")).collect();
        let b = buffer(&format!("fn f() {{\n    for i in 0..9 {{\n{body}    }}\n}}\n"));
        assert_eq!(pinned(&b, None, 30, 5), [0], "the function, not the long loop");
    }

    #[test]
    fn a_servers_symbols_make_scopes() {
        let result = json!([{ "name": "S", "kind": 23, "range": { "start": { "line": 1, "character": 0 }, "end": { "line": 11, "character": 1 } }, "selectionRange": { "start": { "line": 1, "character": 5 }, "end": { "line": 1, "character": 6 } },
            "children": [{ "name": "run", "kind": 6, "range": { "start": { "line": 2, "character": 4 }, "end": { "line": 10, "character": 5 } }, "selectionRange": { "start": { "line": 2, "character": 7 }, "end": { "line": 2, "character": 10 } } },
                         { "name": "field", "kind": 8, "range": { "start": { "line": 3, "character": 0 }, "end": { "line": 3, "character": 4 } }, "selectionRange": { "start": { "line": 3, "character": 0 }, "end": { "line": 3, "character": 4 } } }] }]);
        let scopes = parse_symbols(&result);
        assert_eq!(scopes, [Scope { header: 1, end: 11 }, Scope { header: 2, end: 10 }], "a field isn't a scope");
        assert_eq!(pinned_from_scopes(&scopes, 6, 5), [1, 2]);
        assert_eq!(pinned_from_scopes(&scopes, 6, 1), [1]);
        assert_eq!(pinned_from_scopes(&scopes, 10, 5), [1], "a second pinned row would hide the last line the function has");
        assert!(pinned_from_scopes(&scopes, 1, 5).is_empty(), "the header's own line isn't above the view");
    }
}
