//! Queries: Tree-sitter's pattern language (`.scm` files such as `highlights.scm`), which finds nodes by shape and
//! captures them by name.
//!
//! This reads the same language as the C library's `query.c` (node patterns, `field:` names, `!field` negations,
//! anonymous `"tokens"`, `_` and `(_)` wildcards, `[alternatives]`, `(grouped siblings)`, the `?` `*` `+`
//! quantifiers, `.` anchors, `@captures`, and the `#eq?` `#match?` `#any-of?` predicates with their `not-` and
//! `any-` forms, and `#set!`) but matches differently: the C library runs every pattern as a state machine over one
//! walk of the tree, while this tries the patterns that can start at each node with a small backtracking matcher.
//! That's simpler, and quick enough for a screenful of highlighting, folding or an outline. Repetitions are greedy.
//! Names the grammar doesn't have make their pattern never match, rather than failing the whole query, so one
//! grammar's query can be shared with another's (TypeScript's with JavaScript's).

use std::collections::HashMap;
use std::rc::Rc;

use super::language::Language;
use super::node::Node;
use super::{FieldId, Symbol, SYM_ERROR};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quantifier {
    One,
    ZeroOrOne,
    ZeroOrMore,
    OneOrMore,
}

#[derive(Clone, Debug)]
enum Kind {
    /// Any of these symbols (several grammar symbols can share a name).
    Symbols(Vec<Symbol>),
    /// `(_)`: any named node.
    AnyNamed,
    /// `_`: any node.
    Any,
    /// `(MISSING)` or `(MISSING name)`.
    Missing(Option<Vec<Symbol>>),
}

#[derive(Clone, Debug)]
enum PatKind {
    Node { kind: Kind, children: Vec<Pat>, negated_fields: Vec<FieldId>, anchor_end: bool },
    Alternation(Vec<Pat>),
    Group { items: Vec<Pat>, anchor_end: bool },
}

#[derive(Clone, Debug)]
struct Pat {
    kind: PatKind,
    quantifier: Quantifier,
    captures: Vec<u32>,
    field: Option<FieldId>,
    /// A `.` anchor before this child pattern.
    anchor_before: bool,
}

#[derive(Clone, Debug)]
enum Arg {
    Capture(u32),
    Text(String),
}

#[derive(Clone, Debug)]
enum Predicate {
    Eq { left: u32, right: Arg, negate: bool, any: bool },
    Match { capture: u32, regex: regex::Regex, negate: bool, any: bool },
    AnyOf { capture: u32, values: Vec<String>, negate: bool },
}

#[derive(Clone, Debug)]
struct Pattern {
    root: Pat,
    predicates: Vec<Predicate>,
    /// `#set!` properties, such as a highlight's priority.
    properties: Vec<(String, Option<String>)>,
}

/// A compiled query.
#[derive(Clone, Debug)]
pub struct Query {
    patterns: Vec<Pattern>,
    capture_names: Vec<String>,
    /// For each symbol, the patterns whose root can match it; patterns that start with a wildcard or a group of
    /// siblings are in `general`.
    by_symbol: HashMap<Symbol, Vec<usize>>,
    general: Vec<usize>,
}

/// One node captured by a match.
#[derive(Clone, Copy, Debug)]
pub struct QueryCapture<'a> {
    pub index: u32,
    pub node: Node<'a>,
}

/// One match of one pattern.
#[derive(Clone, Debug)]
pub struct QueryMatch<'a> {
    pub pattern_index: usize,
    pub captures: Vec<QueryCapture<'a>>,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Open,
    Close,
    OpenBracket,
    CloseBracket,
    Colon,
    Bang,
    Dot,
    Question,
    Star,
    Plus,
    Slash,
    Capture(String),
    Predicate(String),
    Str(String),
    Ident(String),
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let start = i;
        let single = match c {
            b'(' => Some(Token::Open),
            b')' => Some(Token::Close),
            b'[' => Some(Token::OpenBracket),
            b']' => Some(Token::CloseBracket),
            b':' => Some(Token::Colon),
            b'!' => Some(Token::Bang),
            b'.' => Some(Token::Dot),
            b'?' => Some(Token::Question),
            b'*' => Some(Token::Star),
            b'+' => Some(Token::Plus),
            b'/' => Some(Token::Slash),
            _ => None,
        };
        if let Some(t) = single {
            out.push(t);
            i += 1;
            continue;
        }
        match c {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b';' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'@' | b'#' => {
                i += 1;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-' | b'.' | b'?' | b'!'))
                {
                    i += 1;
                }
                let name = source[start + 1..i].to_string();
                out.push(if c == b'@' { Token::Capture(name) } else { Token::Predicate(name) });
            }
            b'"' => {
                i += 1;
                let mut s = String::new();
                loop {
                    let Some(&b) = bytes.get(i) else { return Err("a string in the query isn't closed".into()) };
                    if b == b'"' {
                        i += 1;
                        break;
                    }
                    if b == b'\\' {
                        let n = *bytes.get(i + 1).ok_or("a string in the query ends in \\")?;
                        s.push(match n {
                            b'n' => '\n',
                            b't' => '\t',
                            b'r' => '\r',
                            b'0' => '\0',
                            other => other as char,
                        });
                        i += 2;
                        continue;
                    }
                    let ch = source[i..].chars().next().unwrap_or('\0');
                    s.push(ch);
                    i += ch.len_utf8();
                }
                out.push(Token::Str(s));
            }
            _ if c.is_ascii_alphanumeric() || c == b'_' || c == b'-' => {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-' | b'.')) {
                    i += 1;
                }
                while i > start + 1 && bytes[i - 1] == b'.' {
                    i -= 1;
                }
                out.push(Token::Ident(source[start..i].to_string()));
            }
            _ => return Err(format!("the query can't be read at byte {start}")),
        }
    }
    Ok(out)
}

struct QueryParser<'l> {
    tokens: Vec<Token>,
    pos: usize,
    language: &'l Language,
    capture_names: Vec<String>,
    predicates: Vec<Predicate>,
    properties: Vec<(String, Option<String>)>,
}

fn blank(kind: PatKind) -> Pat {
    Pat { kind, quantifier: Quantifier::One, captures: Vec::new(), field: None, anchor_before: false }
}

fn node_kind(kind: Kind) -> PatKind {
    PatKind::Node { kind, children: Vec::new(), negated_fields: Vec::new(), anchor_end: false }
}

impl QueryParser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek_at(&self, k: usize) -> Option<&Token> {
        self.tokens.get(self.pos + k)
    }

    fn next(&mut self) -> Result<Token, String> {
        let t = self.tokens.get(self.pos).cloned().ok_or("the query ends too soon")?;
        self.pos += 1;
        Ok(t)
    }

    fn capture_id(&mut self, name: &str) -> u32 {
        if let Some(i) = self.capture_names.iter().position(|n| n == name) {
            return i as u32;
        }
        self.capture_names.push(name.to_string());
        (self.capture_names.len() - 1) as u32
    }

    /// A field's number; a field the grammar doesn't have can never match.
    fn field_id(&self, name: &str) -> FieldId {
        match self.language.field_id_for_name(name) {
            0 => FieldId::MAX,
            id => id,
        }
    }

    fn symbols(&self, name: &str, named: bool) -> Vec<Symbol> {
        self.language.symbols_for_name(name, named)
    }

    /// Reads the quantifier and captures that can follow a pattern.
    fn suffix(&mut self, pat: &mut Pat) {
        pat.quantifier = match self.peek() {
            Some(Token::Question) => Quantifier::ZeroOrOne,
            Some(Token::Star) => Quantifier::ZeroOrMore,
            Some(Token::Plus) => Quantifier::OneOrMore,
            _ => Quantifier::One,
        };
        if pat.quantifier != Quantifier::One {
            self.pos += 1;
        }
        while let Some(Token::Capture(name)) = self.peek() {
            let name = name.clone();
            self.pos += 1;
            let id = self.capture_id(&name);
            pat.captures.push(id);
        }
    }

    fn predicate(&mut self, name: String) -> Result<(), String> {
        let mut args = Vec::new();
        loop {
            match self.next()? {
                Token::Close => break,
                Token::Capture(c) => {
                    let id = self.capture_id(&c);
                    args.push(Arg::Capture(id));
                }
                Token::Str(s) | Token::Ident(s) => args.push(Arg::Text(s)),
                other => return Err(format!("unexpected {other:?} in a predicate")),
            }
        }
        let (negate, rest) = match name.strip_prefix("not-") {
            Some(r) => (true, r),
            None => (false, name.as_str()),
        };
        let (any, base) = match rest.strip_prefix("any-") {
            Some(r) if r != "of?" => (true, r),
            _ => (false, rest),
        };
        match (base, args.as_slice()) {
            ("eq?", [Arg::Capture(left), right]) => {
                self.predicates.push(Predicate::Eq { left: *left, right: right.clone(), negate, any })
            }
            ("match?" | "lua-match?", [Arg::Capture(capture), Arg::Text(re)]) => {
                if let Ok(regex) = regex::Regex::new(re) {
                    self.predicates.push(Predicate::Match { capture: *capture, regex, negate, any });
                }
            }
            ("any-of?", [Arg::Capture(capture), values @ ..]) => {
                let values =
                    values.iter().filter_map(|v| if let Arg::Text(t) = v { Some(t.clone()) } else { None }).collect();
                self.predicates.push(Predicate::AnyOf { capture: *capture, values, negate });
            }
            ("set!", args) => {
                let texts: Vec<String> =
                    args.iter().filter_map(|a| if let Arg::Text(t) = a { Some(t.clone()) } else { None }).collect();
                if let Some(key) = texts.first() {
                    self.properties.push((key.clone(), texts.get(1).cloned()));
                }
            }
            // Other directives (#is?, #strip!, #select-adjacent!…) don't change what matches here.
            _ => {}
        }
        Ok(())
    }

    /// Reads one pattern, with its quantifier and captures.
    fn pattern(&mut self) -> Result<Pat, String> {
        let mut pat = match self.next()? {
            Token::OpenBracket => {
                let mut alternatives = Vec::new();
                while self.peek() != Some(&Token::CloseBracket) {
                    if self.peek().is_none() {
                        return Err("an alternation isn't closed".into());
                    }
                    // An alternative can name the field it must be in.
                    if let (Some(Token::Ident(field)), Some(Token::Colon)) = (self.peek().cloned(), self.peek_at(1)) {
                        self.pos += 2;
                        let mut alternative = self.pattern()?;
                        alternative.field = Some(self.field_id(&field));
                        alternatives.push(alternative);
                    } else {
                        alternatives.push(self.pattern()?);
                    }
                }
                self.pos += 1;
                blank(PatKind::Alternation(alternatives))
            }
            Token::Str(s) => blank(node_kind(Kind::Symbols(self.symbols(&s, false)))),
            Token::Ident(name) if name == "_" => blank(node_kind(Kind::Any)),
            Token::Open => self.parenthesised()?,
            other => return Err(format!("the query has {other:?} where a pattern was expected")),
        };
        self.suffix(&mut pat);
        Ok(pat)
    }

    /// Reads what follows a `(`: a node pattern, a group of sibling patterns, or a predicate.
    fn parenthesised(&mut self) -> Result<Pat, String> {
        match self.peek().cloned() {
            Some(Token::Ident(name)) => {
                self.pos += 1;
                let kind = if name == "_" {
                    Kind::AnyNamed
                } else if name == "MISSING" {
                    match self.peek().cloned() {
                        Some(Token::Ident(n)) => {
                            self.pos += 1;
                            Kind::Missing(Some(self.symbols(&n, true)))
                        }
                        Some(Token::Str(s)) => {
                            self.pos += 1;
                            Kind::Missing(Some(self.symbols(&s, false)))
                        }
                        _ => Kind::Missing(None),
                    }
                } else if self.peek() == Some(&Token::Slash) {
                    // A supertype prefix, `(expression/identifier)`: the node is the one after the slash.
                    self.pos += 1;
                    match self.next()? {
                        Token::Ident(n) => Kind::Symbols(self.symbols(&n, true)),
                        Token::Str(s) => Kind::Symbols(self.symbols(&s, false)),
                        other => return Err(format!("unexpected {other:?} after a supertype")),
                    }
                } else {
                    Kind::Symbols(self.symbols(&name, true))
                };
                let (children, negated_fields, anchor_end) = self.children()?;
                Ok(blank(PatKind::Node { kind, children, negated_fields, anchor_end }))
            }
            Some(Token::Predicate(name)) => {
                self.pos += 1;
                self.predicate(name)?;
                // A predicate isn't a pattern: an empty group, which the caller drops.
                Ok(blank(PatKind::Group { items: Vec::new(), anchor_end: false }))
            }
            _ => {
                let (items, _, anchor_end) = self.children()?;
                Ok(blank(PatKind::Group { items, anchor_end }))
            }
        }
    }

    /// Reads child patterns up to the closing `)`: the patterns, the negated fields, and whether the last child
    /// is anchored to the end.
    fn children(&mut self) -> Result<(Vec<Pat>, Vec<FieldId>, bool), String> {
        let mut children = Vec::new();
        let mut negated = Vec::new();
        let mut anchor_next = false;
        loop {
            match self.peek().cloned() {
                None => return Err("a pattern isn't closed".into()),
                Some(Token::Close) => {
                    self.pos += 1;
                    return Ok((children, negated, anchor_next));
                }
                Some(Token::Dot) => {
                    self.pos += 1;
                    anchor_next = true;
                }
                Some(Token::Bang) => {
                    self.pos += 1;
                    if let Token::Ident(field) = self.next()? {
                        negated.push(self.language.field_id_for_name(&field));
                    }
                }
                Some(Token::Ident(field)) if self.peek_at(1) == Some(&Token::Colon) => {
                    self.pos += 2;
                    let mut child = self.pattern()?;
                    child.field = Some(self.field_id(&field));
                    child.anchor_before = anchor_next;
                    anchor_next = false;
                    children.push(child);
                }
                Some(Token::Open) if matches!(self.peek_at(1), Some(Token::Predicate(_))) => {
                    let Some(Token::Predicate(name)) = self.peek_at(1).cloned() else { unreachable!() };
                    self.pos += 2;
                    self.predicate(name)?;
                }
                _ => {
                    let mut child = self.pattern()?;
                    child.anchor_before = anchor_next;
                    anchor_next = false;
                    if !matches!(&child.kind, PatKind::Group { items, .. } if items.is_empty()) {
                        children.push(child);
                    }
                }
            }
        }
    }
}

/// The symbols a root pattern can start at (None: it can start at any node).
fn root_symbols(pat: &Pat) -> Option<Vec<Symbol>> {
    match &pat.kind {
        PatKind::Node { kind: Kind::Symbols(s), .. } => Some(s.clone()),
        PatKind::Node { .. } | PatKind::Group { .. } => None,
        PatKind::Alternation(alts) => {
            let mut all = Vec::new();
            for a in alts {
                all.extend(root_symbols(a)?);
            }
            Some(all)
        }
    }
}

type Captures<'a> = Vec<QueryCapture<'a>>;
type Kids<'a> = [(Node<'a>, Option<&'static str>)];

/// The most ways one pattern may match at one node before the rest are ignored.
const MAX_RESULTS: usize = 64;

struct Matcher<'a, 's> {
    source: &'s [u8],
    cache: HashMap<usize, Rc<Vec<(Node<'a>, Option<&'static str>)>>>,
    language: &'static Language,
}

impl<'a> Matcher<'a, '_> {
    fn children(&mut self, node: Node<'a>) -> Rc<Vec<(Node<'a>, Option<&'static str>)>> {
        self.cache.entry(node.id()).or_insert_with(|| Rc::new(node.children_with_fields())).clone()
    }

    fn kind_matches(&self, kind: &Kind, node: Node<'a>) -> bool {
        match kind {
            Kind::Symbols(symbols) => {
                if node.is_missing() {
                    return false;
                }
                let id = node.kind_id();
                symbols.contains(&id) && (id != SYM_ERROR || node.is_error())
            }
            Kind::AnyNamed => node.is_named(),
            Kind::Any => true,
            Kind::Missing(symbols) => node.is_missing() && symbols.as_ref().is_none_or(|s| s.contains(&node.kind_id())),
        }
    }

    /// Every way a single-node pattern (a node, or alternatives of them) matches `node`, each added to `acc`.
    fn match_node(&mut self, pat: &Pat, node: Node<'a>, field: Option<FieldId>, acc: &Captures<'a>) -> Vec<Captures<'a>> {
        let mut out = Vec::new();
        match &pat.kind {
            PatKind::Node { kind, children, negated_fields, anchor_end } => {
                if !self.kind_matches(kind, node) {
                    return out;
                }
                let mut base = acc.clone();
                for &c in &pat.captures {
                    base.push(QueryCapture { index: c, node });
                }
                if children.is_empty() && negated_fields.is_empty() {
                    out.push(base);
                    return out;
                }
                let kids = self.children(node);
                for &field in negated_fields {
                    let name = self.language.field_name(field);
                    if name.is_some() && kids.iter().any(|(_, f)| *f == name) {
                        return out;
                    }
                }
                let items: Vec<&Pat> = children.iter().collect();
                for (r, end) in self.match_seq(&items, &kids, 0, base, false) {
                    if !*anchor_end || kids[end.min(kids.len())..].iter().all(|(n, _)| !n.is_named()) {
                        out.push(r);
                    }
                }
            }
            PatKind::Alternation(alternatives) => {
                for alternative in alternatives {
                    if alternative.field.is_some() && alternative.field != field {
                        continue;
                    }
                    for mut r in self.match_node(alternative, node, field, acc) {
                        for &c in &pat.captures {
                            r.push(QueryCapture { index: c, node });
                        }
                        out.push(r);
                    }
                    if out.len() >= MAX_RESULTS {
                        break;
                    }
                }
            }
            PatKind::Group { .. } => {}
        }
        out
    }

    /// The siblings an item may match at, from `pos`: just `pos` when the start is fixed, up to the next named
    /// sibling when anchored, otherwise all the rest.
    fn candidates(kids: &Kids<'a>, pos: usize, anchored: bool, fixed: bool) -> std::ops::Range<usize> {
        if pos >= kids.len() {
            return pos..pos;
        }
        if fixed {
            return pos..pos + 1;
        }
        if anchored {
            let mut end = pos;
            while end < kids.len() {
                end += 1;
                if kids[end - 1].0.is_named() {
                    break;
                }
            }
            return pos..end;
        }
        pos..kids.len()
    }

    /// Every way one item, taken once, matches among `kids` from `pos`, with the position after it.
    fn match_once(
        &mut self,
        item: &Pat,
        kids: &Kids<'a>,
        pos: usize,
        acc: &Captures<'a>,
        fixed: bool,
    ) -> Vec<(Captures<'a>, usize)> {
        let mut out = Vec::new();
        if let PatKind::Group { items, .. } = &item.kind {
            let Some(first) = items.first() else { return vec![(acc.clone(), pos)] };
            let mut first = first.clone();
            first.anchor_before |= item.anchor_before;
            let mut seq: Vec<&Pat> = vec![&first];
            seq.extend(items[1..].iter());
            let begin = acc.len();
            for (mut r, end) in self.match_seq(&seq, kids, pos, acc.clone(), fixed) {
                // Captures on a group go on its first node.
                if let Some(node) = r.get(begin).map(|c| c.node) {
                    for &c in &item.captures {
                        r.push(QueryCapture { index: c, node });
                    }
                }
                out.push((r, end));
            }
            return out;
        }
        for j in Matcher::candidates(kids, pos, item.anchor_before, fixed) {
            let (child, field_name) = kids[j];
            let field = field_name.map(|f| self.language.field_id_for_name(f));
            if item.field.is_some() && field != item.field {
                continue;
            }
            for r in self.match_node(item, child, field, acc) {
                out.push((r, j + 1));
            }
            if out.len() >= MAX_RESULTS {
                break;
            }
        }
        out
    }

    /// Every way a sequence of sibling patterns matches among `kids` from `pos`, with where each ends.
    fn match_seq(
        &mut self,
        items: &[&Pat],
        kids: &Kids<'a>,
        pos: usize,
        acc: Captures<'a>,
        fixed: bool,
    ) -> Vec<(Captures<'a>, usize)> {
        let Some((&item, rest)) = items.split_first() else { return vec![(acc, pos)] };
        let mut out = Vec::new();
        match item.quantifier {
            Quantifier::One => {
                for (r, p) in self.match_once(item, kids, pos, &acc, fixed) {
                    out.extend(self.match_seq(rest, kids, p, r, false));
                    if out.len() >= MAX_RESULTS {
                        break;
                    }
                }
            }
            Quantifier::ZeroOrOne => {
                for (r, p) in self.match_once(item, kids, pos, &acc, fixed) {
                    out.extend(self.match_seq(rest, kids, p, r, false));
                }
                if out.is_empty() {
                    out = self.match_seq(rest, kids, pos, acc, fixed);
                }
            }
            Quantifier::ZeroOrMore | Quantifier::OneOrMore => {
                // Greedy: take as many as follow one another, then give them back one at a time until the
                // rest of the sequence matches.
                let mut steps: Vec<(Captures<'a>, usize)> = vec![(acc, pos)];
                loop {
                    let (last, p) = steps.last().cloned().expect("at least the start");
                    let first_step = steps.len() == 1;
                    let next = self.match_once(item, kids, p, &last, fixed && first_step).into_iter().next();
                    match next {
                        Some((r, np)) if np > p => steps.push((r, np)),
                        _ => break,
                    }
                }
                let min = if item.quantifier == Quantifier::OneOrMore { 2 } else { 1 };
                while steps.len() >= min {
                    let (r, p) = steps.pop().expect("checked");
                    let results = self.match_seq(rest, kids, p, r, fixed && steps.is_empty());
                    if !results.is_empty() {
                        out = results;
                        break;
                    }
                }
            }
        }
        out
    }

    fn text(&self, node: Node<'_>) -> &[u8] {
        self.source.get(node.byte_range()).unwrap_or(&[])
    }

    fn satisfies(&self, predicates: &[Predicate], captures: &Captures<'a>) -> bool {
        let nodes = |id: u32| captures.iter().filter(move |c| c.index == id).map(|c| c.node);
        predicates.iter().all(|predicate| match predicate {
            Predicate::Eq { left, right, negate, any } => {
                let lefts: Vec<_> = nodes(*left).collect();
                let test = |n: &Node<'_>| -> bool {
                    let lt = self.text(*n);
                    let eq = match right {
                        Arg::Text(t) => lt == t.as_bytes(),
                        Arg::Capture(r) => nodes(*r).next().is_some_and(|rn| self.text(rn) == lt),
                    };
                    eq != *negate
                };
                lefts.is_empty() || if *any { lefts.iter().any(test) } else { lefts.iter().all(test) }
            }
            Predicate::Match { capture, regex, negate, any } => {
                let found: Vec<_> = nodes(*capture).collect();
                let test = |n: &Node<'_>| regex.is_match(&String::from_utf8_lossy(self.text(*n))) != *negate;
                found.is_empty() || if *any { found.iter().any(test) } else { found.iter().all(test) }
            }
            Predicate::AnyOf { capture, values, negate } => nodes(*capture).all(|n| {
                let text = self.text(n);
                values.iter().any(|v| v.as_bytes() == text) != *negate
            }),
        })
    }
}

impl Query {
    /// Compiles a query for a language.
    pub fn new(language: &Language, source: &str) -> Result<Query, String> {
        let mut parser = QueryParser {
            tokens: tokenize(source)?,
            pos: 0,
            language,
            capture_names: Vec::new(),
            predicates: Vec::new(),
            properties: Vec::new(),
        };
        let mut patterns = Vec::new();
        while parser.peek().is_some() {
            let root = parser.pattern()?;
            let predicates = std::mem::take(&mut parser.predicates);
            let properties = std::mem::take(&mut parser.properties);
            if matches!(&root.kind, PatKind::Group { items, .. } if items.is_empty()) {
                continue;
            }
            patterns.push(Pattern { root, predicates, properties });
        }
        let mut by_symbol: HashMap<Symbol, Vec<usize>> = HashMap::new();
        let mut general = Vec::new();
        for (i, pattern) in patterns.iter().enumerate() {
            match root_symbols(&pattern.root) {
                Some(symbols) => {
                    for s in symbols {
                        let list = by_symbol.entry(s).or_default();
                        if list.last() != Some(&i) {
                            list.push(i);
                        }
                    }
                }
                None => general.push(i),
            }
        }
        Ok(Query { patterns, capture_names: parser.capture_names, by_symbol, general })
    }

    pub fn capture_names(&self) -> &[String] {
        &self.capture_names
    }

    pub fn pattern_count(&self) -> usize {
        self.patterns.len()
    }

    /// A `#set!` property of a pattern.
    pub fn property(&self, pattern_index: usize, key: &str) -> Option<&str> {
        self.patterns.get(pattern_index)?.properties.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.as_deref())
    }

    /// Whether a pattern has a `#set!` property at all, with a value or without (`#set! injection.combined`).
    pub fn has_property(&self, pattern_index: usize, key: &str) -> bool {
        self.patterns.get(pattern_index).is_some_and(|p| p.properties.iter().any(|(k, _)| k == key))
    }

    /// Every match of every pattern at the nodes under `node` that overlap `range` (bytes), in the order the
    /// nodes come in the text, then by pattern.
    pub fn matches<'a>(&self, node: Node<'a>, source: &[u8], range: std::ops::Range<usize>) -> Vec<QueryMatch<'a>> {
        let mut matcher = Matcher { source, cache: HashMap::new(), language: node.tree.language };
        let mut out = Vec::new();
        let mut stack = vec![node];
        let mut candidates: Vec<usize> = Vec::new();
        while let Some(n) = stack.pop() {
            let (start, end) = (n.start_byte(), n.end_byte());
            if end < range.start || start > range.end || (end == range.start && start < end && range.start < range.end) {
                continue;
            }
            candidates.clear();
            if let Some(list) = self.by_symbol.get(&n.kind_id()) {
                candidates.extend_from_slice(list);
            }
            candidates.extend_from_slice(&self.general);
            candidates.sort_unstable();
            for &index in &candidates {
                let pattern = &self.patterns[index];
                let results: Vec<Captures<'a>> = match &pattern.root.kind {
                    PatKind::Group { items, anchor_end } => {
                        // A top-level group of siblings: matched among this node's children, at each start.
                        let kids = matcher.children(n);
                        let seq: Vec<&Pat> = items.iter().collect();
                        let mut all = Vec::new();
                        for first in 0..kids.len() {
                            for (mut r, end) in matcher.match_seq(&seq, &kids, first, Vec::new(), true) {
                                if *anchor_end && kids[end.min(kids.len())..].iter().any(|(k, _)| k.is_named()) {
                                    continue;
                                }
                                if let Some(node) = r.first().map(|c| c.node) {
                                    for &c in &pattern.root.captures {
                                        r.push(QueryCapture { index: c, node });
                                    }
                                }
                                all.push(r);
                            }
                        }
                        all
                    }
                    _ => matcher.match_node(&pattern.root, n, None, &Vec::new()),
                };
                for captures in results {
                    if matcher.satisfies(&pattern.predicates, &captures) {
                        out.push(QueryMatch { pattern_index: index, captures });
                    }
                }
            }
            let children = matcher.children(n);
            for (child, _) in children.iter().rev() {
                stack.push(*child);
            }
            if matcher.cache.len() > 4096 {
                matcher.cache.clear();
            }
        }
        out
    }

    /// Every capture of every match, ordered by where the captured node starts, longer nodes first, then by
    /// pattern; each with the index of the pattern that made it.
    pub fn captures<'a>(
        &self,
        node: Node<'a>,
        source: &[u8],
        range: std::ops::Range<usize>,
    ) -> Vec<(QueryCapture<'a>, usize)> {
        let mut out: Vec<(QueryCapture<'a>, usize)> = Vec::new();
        for m in self.matches(node, source, range) {
            for c in m.captures {
                out.push((c, m.pattern_index));
            }
        }
        out.sort_by_key(|(c, p)| (c.node.start_byte(), std::cmp::Reverse(c.node.end_byte()), *p));
        out
    }
}
