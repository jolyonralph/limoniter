//! What the text view wants of a language server, beyond words and hover: inlay hints and semantic tokens for the lines
//! on screen (and a screenful either side), and the file's symbols for sticky headers. Each is asked for once the
//! server has the latest text, and asked for again when the view scrolls past what was asked for.

use super::*;
use crate::inlay;
use crate::semantic;

/// How many screenfuls either side of the view are asked about.
const SCREENS_AROUND: usize = 1;

impl Limoniter {
    /// The lines to ask about: those on screen and a screenful either side, within the file.
    fn lsp_wanted_lines(&self, index: usize) -> (usize, usize) {
        let doc = &self.docs[index];
        let rows = doc.text_state.rows.max(40);
        let first = doc.text_state.top.saturating_sub(rows * SCREENS_AROUND);
        let last = (doc.text_state.top + rows * (1 + SCREENS_AROUND)).min(doc.text.line_count().saturating_sub(1));
        (first, last)
    }

    /// Goes where an inlay hint that was Ctrl+clicked leads (the definition of the type it names).
    pub(super) fn lsp_follow_hint_click(&mut self) {
        let Some(target) = self.docs.get_mut(self.active).and_then(|d| d.text_state.hint_goto.take()) else { return };
        let col = lsp::from_utf16(&self.line_of_path(&target.path, target.line), target.units);
        self.go_to_place(&target.path.display().to_string(), target.line + 1);
        let doc = &mut self.docs[self.active];
        if !doc.hex_mode {
            doc.text.move_caret(target.line, col, false);
            doc.text.reveal = true;
        }
    }

    /// Asks the server for what the view shows: hints, tokens and symbols, whichever are wanted and aren't there.
    pub(super) fn lsp_ask_for_the_view(&mut self, index: usize, server: usize, path: &Path) {
        let doc = &self.docs[index];
        let (doc_id, version) = (doc.id, doc.text.version());
        // Only once the server has the latest text, and not for a file kept on disk.
        if doc.text.is_disk_backed() || !self.lsp.opened.get(&doc_id).is_some_and(|(_, v, _)| *v == version) {
            return;
        }
        let (first, last) = self.lsp_wanted_lines(index);
        let intel = doc.text.intel.as_deref();
        let uri = lsp::uri(path);
        let end_of = |doc: &Document, line: usize| lsp::to_utf16(&doc.text.line(line), doc.text.line(line).chars().count());
        // Hints.
        if self.lsp.hints && self.lsp.servers[server].1.can("inlayHintProvider") && !self.lsp.pending.iter().any(|(_, _, p)| matches!(p, Pending::Hints(d, ..) if *d == doc_id)) {
            let (have, cover) = intel.map_or((u64::MAX, None), |i| (i.lsp_hints_version, i.lsp_hints_cover));
            // On screen is what must be covered; a screenful either side is asked for with it.
            let (top, bottom) = (self.docs[index].text_state.top, (self.docs[index].text_state.top + self.docs[index].text_state.rows.max(1)).min(self.docs[index].text.line_count().saturating_sub(1)));
            if have != version || cover.is_none_or(|(a, z)| top < a || bottom > z) {
                let end = end_of(&self.docs[index], last);
                let id = self.lsp.servers[server].1.request("textDocument/inlayHint", json!({ "textDocument": { "uri": uri }, "range": { "start": { "line": first, "character": 0 }, "end": { "line": last, "character": end } } }));
                self.lsp.pending.push((server, id, Pending::Hints(doc_id, version, first, last)));
            }
        }
        // Semantic tokens: all of them (or what changed since the last), and, while that is pending or not yet asked for,
        // those of the view, so that the screen is coloured at once. For a long file the view's are all that's asked for.
        let whole_pending = self.lsp.pending.iter().any(|(_, _, p)| matches!(p, Pending::Tokens(d, _, TokenAsk::Whole | TokenAsk::Changes) if *d == doc_id));
        let range_pending = self.lsp.pending.iter().any(|(_, _, p)| matches!(p, Pending::Tokens(d, _, TokenAsk::Lines(..)) if *d == doc_id));
        if self.view.ide.semantic_colours && !(whole_pending && range_pending) {
            let provider = self.lsp.servers[server].1.capability("/semanticTokensProvider").cloned();
            if let Some(provider) = provider {
                let doc = &self.docs[index];
                let tokens = doc.text.intel.as_deref().and_then(|i| i.lsp_tokens.as_ref());
                let cover = doc.text.intel.as_deref().and_then(|i| i.lsp_tokens_cover);
                let has_range = provider.get("range").is_some_and(|r| !r.is_null() && *r != Value::Bool(false));
                let has_delta = provider.pointer("/full/delta").and_then(Value::as_bool).unwrap_or(false);
                let long = doc.text.line_count() > WHOLE_TOKENS_UP_TO && has_range;
                let (top, bottom) = (doc.text_state.top, (doc.text_state.top + doc.text_state.rows.max(1)).min(doc.text.line_count().saturating_sub(1)));
                let view_missing = tokens.is_none_or(|t| t.ranged_at != version) || cover.is_none_or(|(a, z)| top < a || bottom > z);
                // The whole set, or what changed in it since the last answer.
                let whole = if long {
                    None
                } else if tokens.is_none_or(|t| !t.complete) {
                    Some(TokenAsk::Whole)
                } else if tokens.is_some_and(|t| t.version != version) {
                    Some(if has_delta && tokens.is_some_and(|t| t.result_id.is_some() && !t.data.is_empty()) { TokenAsk::Changes } else { TokenAsk::Whole })
                } else {
                    None
                };
                let ask = if whole.is_some() && !whole_pending {
                    whole
                } else if has_range && !range_pending && view_missing && (long || whole.is_some()) {
                    Some(TokenAsk::Lines(first, last))
                } else {
                    None
                };
                if let Some(ask) = ask {
                    let id = match ask {
                        TokenAsk::Whole => self.lsp.servers[server].1.request("textDocument/semanticTokens/full", json!({ "textDocument": { "uri": uri } })),
                        TokenAsk::Changes => {
                            let previous = tokens.and_then(|t| t.result_id.clone()).unwrap_or_default();
                            self.lsp.servers[server].1.request("textDocument/semanticTokens/full/delta", json!({ "textDocument": { "uri": uri }, "previousResultId": previous }))
                        }
                        TokenAsk::Lines(a, z) => {
                            let end = end_of(&self.docs[index], z);
                            self.lsp.servers[server].1.request("textDocument/semanticTokens/range", json!({ "textDocument": { "uri": uri }, "range": { "start": { "line": a, "character": 0 }, "end": { "line": z, "character": end } } }))
                        }
                    };
                    self.lsp.pending.push((server, id, Pending::Tokens(doc_id, version, ask)));
                }
            }
        }
        // Symbols, for the headers pinned at the top.
        if self.view.sticky_scroll && self.lsp.servers[server].1.can("documentSymbolProvider") && !self.lsp.pending.iter().any(|(_, _, p)| matches!(p, Pending::Symbols(d, _) if *d == doc_id)) {
            let have = self.docs[index].text.intel.as_deref().and_then(|i| i.lsp_scopes.as_ref()).map(|(v, _)| *v);
            if have != Some(version) {
                let id = self.lsp.servers[server].1.request("textDocument/documentSymbol", json!({ "textDocument": { "uri": uri } }));
                self.lsp.pending.push((server, id, Pending::Symbols(doc_id, version)));
            }
        }
    }

    /// Takes in the hints for some lines: placed in columns against the lines as they are now. If the text has moved on
    /// since they were asked for, they're not kept: the next frame asks again.
    pub(super) fn lsp_took_hints(&mut self, doc_id: u64, version: u64, asked: (usize, usize), result: &Value) {
        let Some(doc) = self.docs.iter_mut().find(|d| d.id == doc_id) else { return };
        if doc.text.version() != version {
            return;
        }
        let mut found = inlay::parse(result);
        let text = &doc.text;
        inlay::place(&mut found, &|line| (line < text.line_count()).then(|| text.line(line).to_string()));
        let intel = doc.text.intel.get_or_insert_with(Box::default);
        // Hints from the same text for other lines stay, when what was asked for joins what was.
        let joins = intel.lsp_hints_version == version && intel.lsp_hints_cover.is_some_and(|(a, z)| asked.0 <= z + 1 && a <= asked.1 + 1);
        if joins {
            let (a, z) = intel.lsp_hints_cover.unwrap_or(asked);
            intel.lsp_hints.retain(|h| h.line < asked.0 || h.line > asked.1);
            intel.lsp_hints.extend(found);
            intel.lsp_hints.sort_by_key(|h| (h.line, h.col));
            intel.lsp_hints_cover = Some((a.min(asked.0), z.max(asked.1)));
        } else {
            intel.lsp_hints = found;
            intel.lsp_hints_cover = Some(asked);
        }
        intel.lsp_hints_version = version;
    }

    /// Takes in semantic tokens: each line's kept with a fingerprint of its text, so a line edited since is left alone.
    pub(super) fn lsp_took_tokens(&mut self, doc_id: u64, version: u64, ask: TokenAsk, server: usize, result: &Value) {
        let legend = self.lsp.servers[server].1.capability("/semanticTokensProvider").map(semantic::Legend::from_provider).unwrap_or_default();
        let Some(doc) = self.docs.iter_mut().find(|d| d.id == doc_id) else { return };
        if doc.text.version() != version {
            return;
        }
        let text = &doc.text;
        let hash_of = |line: usize| (line < text.line_count()).then(|| inlay::line_hash(&text.line(line)));
        let previous = text.intel.as_deref().and_then(|i| i.lsp_tokens.clone());
        let result_id = result.get("resultId").and_then(Value::as_str).map(str::to_string);
        let data = match ask {
            TokenAsk::Changes => match result.get("edits") {
                Some(edits) => {
                    let mut data = previous.map(|t| t.data).unwrap_or_default();
                    if !semantic::apply_delta(&mut data, edits) {
                        return;
                    }
                    data
                }
                None => semantic::data_of(result).unwrap_or_default(),
            },
            _ => semantic::data_of(result).unwrap_or_default(),
        };
        let lines = semantic::group(&semantic::decode(&data), &hash_of);
        let intel = doc.text.intel.get_or_insert_with(Box::default);
        match ask {
            TokenAsk::Lines(first, last) => {
                // One set: the lines asked about are replaced, the rest (and a full answer's numbers) stay.
                let previous = intel.lsp_tokens.take();
                let covered = intel.lsp_tokens_cover.filter(|_| previous.as_ref().is_some_and(|t| t.ranged_at == version));
                intel.lsp_tokens = Some(semantic::Tokens::after_range(previous, legend, version, first, last, lines));
                intel.lsp_tokens_cover = Some(covered.map_or((first, last), |(a, z)| if first <= z + 1 && a <= last + 1 { (a.min(first), z.max(last)) } else { (first, last) }));
            }
            _ => {
                let ranged_at = intel.lsp_tokens.as_ref().map_or(version, |t| t.ranged_at);
                intel.lsp_tokens = Some(semantic::Tokens::after_full(legend, result_id, data, version, lines, ranged_at));
            }
        }
    }
}

impl Limoniter {
    /// For pictures of the window: gives the document in front the hints and names a server would, guessed from its
    /// words: a type after each `let name`, `count:` before a call's first number, functions and types coloured.
    pub(in crate::app) fn ide_demo(&mut self) {
        let doc = &mut self.docs[self.active];
        let lines: Vec<String> = doc.text.all_lines().iter().map(|l| l.to_string()).collect();
        let mut hints = Vec::new();
        let mut found: Vec<(usize, Vec<semantic::Token>)> = Vec::new();
        for (n, line) in lines.iter().enumerate() {
            let chars: Vec<char> = line.chars().collect();
            if let Some(at) = line.find("let ") {
                let name: String = line[at + 4..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                let after = line[at + 4 + name.len()..].trim_start();
                if !name.is_empty() && let Some(value) = after.strip_prefix('=') {
                    let guess = if value.trim_start().starts_with(|c: char| c.is_ascii_digit()) { ": i32" } else if value.trim_start().starts_with('"') { ": &str" } else { ": Vec<u8>" };
                    hints.push(inlay::Hint { line: n, units: line[..at + 4 + name.len()].chars().count(), col: 0, label: guess.into(), kind: inlay::Kind::Type, pad_left: true, pad_right: false, tooltip: Some("What the server worked out".into()), target: None, hash: 0 });
                }
            }
            let mut tokens = Vec::new();
            let mut i = 0;
            while i < chars.len() {
                if chars[i].is_alphabetic() || chars[i] == '_' {
                    let start = i;
                    while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                        i += 1;
                    }
                    let word: String = chars[start..i].iter().collect();
                    if chars.get(i) == Some(&'(') {
                        tokens.push(semantic::Token { start, len: i - start, kind: 1, mods: 0 });
                        if chars.get(i + 1).is_some_and(char::is_ascii_digit) {
                            hints.push(inlay::Hint { line: n, units: i + 1, col: 0, label: "count:".into(), kind: inlay::Kind::Parameter, pad_left: false, pad_right: true, tooltip: None, target: None, hash: 0 });
                        }
                    } else if word.chars().next().is_some_and(char::is_uppercase) {
                        tokens.push(semantic::Token { start, len: i - start, kind: 0, mods: 0 });
                    }
                } else {
                    i += 1;
                }
            }
            if !tokens.is_empty() {
                found.push((n, tokens));
            }
        }
        let text = &doc.text;
        inlay::place(&mut hints, &|line| lines.get(line).cloned());
        let version = text.version();
        let legend = semantic::Legend { kinds: vec!["type".into(), "function".into()], modifiers: vec![] };
        let tokens = semantic::Tokens { legend, result_id: None, data: Vec::new(), version, complete: true, ranged_at: version, lines: found.into_iter().map(|(line, tokens)| semantic::LineTokens { line, hash: inlay::line_hash(&lines[line]), tokens }).collect() };
        let intel = doc.text.intel.get_or_insert_with(Box::default);
        // Marked as a server's, so what's known about the code isn't cleared.
        intel.lsp = true;
        intel.lsp_hints = hints;
        intel.lsp_hints_version = version;
        intel.lsp_hints_cover = Some((0, lines.len()));
        intel.lsp_tokens = Some(tokens);
    }
}
