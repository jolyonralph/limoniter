//! Tests of the runtime itself: editing and reparsing, nodes, queries, and how fast it is.

use super::{languages, InputEdit, Parser, Query, Tree};
use std::time::Instant;

fn parse(language: &str, text: &[u8], old: Option<&Tree>) -> Tree {
    let mut parser = Parser::new();
    parser.set_language(languages::get(language).expect("the language"));
    parser.parse(text, old).expect("a tree")
}

/// A tiny repeatable random number source, so failures can be run again.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// Makes random edits, each reparsed with the edited old tree, and checks the tree is the same as a fresh parse.
fn edits_match_fresh_parses(language: &str, source: &str, edits: usize, seed: u64) {
    let mut random = Random(seed);
    let mut text = source.as_bytes().to_vec();
    let mut tree = parse(language, &text, None);
    let pieces: [&[u8]; 8] = [b"x", b" ", b"\n", b"(", b"}", b"\"", b"1", b"foo("];
    for step in 0..edits {
        let start = random.below(text.len() + 1);
        let removed = if random.below(3) == 0 { random.below(4).min(text.len() - start) } else { 0 };
        let inserted = pieces[random.below(pieces.len())];
        let mut new_text = text[..start].to_vec();
        new_text.extend_from_slice(inserted);
        new_text.extend_from_slice(&text[start + removed..]);
        // The samples are ASCII, but keep to valid UTF-8 as an editor would.
        if std::str::from_utf8(&new_text).is_err() {
            continue;
        }
        let edit = InputEdit::from_texts(&text, &new_text, start, start + removed, start + inserted.len());
        tree.edit(&edit);
        let reparsed = parse(language, &new_text, Some(&tree));
        let fresh = parse(language, &new_text, None);
        assert_eq!(
            reparsed.root_node().to_sexp(),
            fresh.root_node().to_sexp(),
            "{language}: edit {step} (seed {seed}) at {start}: the reparse differs from a fresh parse of\n{}",
            String::from_utf8_lossy(&new_text)
        );
        text = new_text;
        tree = reparsed;
    }
}

const RUST_SAMPLE: &str = r##"use std::collections::HashMap;

/// A counter of words.
pub struct Counter {
    counts: HashMap<String, usize>,
}

impl Counter {
    pub fn add(&mut self, word: &str) -> usize {
        let entry = self.counts.entry(word.to_string()).or_insert(0);
        *entry += 1;
        *entry
    }

    fn most(&self) -> Option<(&str, usize)> {
        self.counts.iter().max_by_key(|(_, n)| **n).map(|(w, n)| (w.as_str(), *n))
    }
}

fn main() {
    let mut counter = Counter { counts: HashMap::new() };
    for word in "a b a c".split(' ') {
        counter.add(word);
    }
    println!("{:?}", counter.most());
    let raw = r#"quoted "text""#;
    let _ = (raw, 1.5e3, 'c', b"bytes");
}
"##;

const PYTHON_SAMPLE: &str = "import os\n\nclass Walker:\n    \"\"\"Walks folders.\"\"\"\n\n    def __init__(self, root):\n        self.root = root\n\n    def files(self):\n        for folder, _, names in os.walk(self.root):\n            for name in names:\n                if name.endswith('.py'):\n                    yield f\"{folder}/{name}\"\n\nif __name__ == '__main__':\n    print(list(Walker('.').files()))\n";

const JS_SAMPLE: &str = "const add = (a, b) => a + b\nlet total = 0\nfor (const n of [1, 2, 3]) {\n  total = add(total, n)\n}\nclass Box {\n  constructor(x) { this.x = x }\n  get double() { return this.x * 2 }\n}\nconsole.log(`total ${total}`, new Box(2).double)\n";

#[test]
fn rust_edits_reparse_like_fresh_parses() {
    edits_match_fresh_parses("rust", RUST_SAMPLE, 150, 0x9e37_79b9_7f4a_7c15);
}

#[test]
fn python_edits_reparse_like_fresh_parses() {
    edits_match_fresh_parses("python", PYTHON_SAMPLE, 150, 0x2545_f491_4f6c_dd1d);
}

#[test]
fn javascript_edits_reparse_like_fresh_parses() {
    edits_match_fresh_parses("javascript", JS_SAMPLE, 150, 0x5851_f42d_4c95_7f2d);
}

#[test]
fn nodes_know_their_fields_parents_and_places() {
    let text = b"fn add(a: i32) -> i32 { a + 1 }";
    let tree = parse("rust", text, None);
    let root = tree.root_node();
    assert_eq!(root.kind(), "source_file");
    let function = root.named_child(0).expect("the function");
    assert_eq!(function.kind(), "function_item");
    let name = function.child_by_field_name("name").expect("its name");
    assert_eq!(name.utf8_text(text), "add");
    assert_eq!(name.parent().map(|p| p.kind()), Some("function_item"));
    let body = function.child_by_field_name("body").expect("its body");
    assert_eq!(body.start_byte(), 22);
    assert_eq!(body.end_byte(), text.len());
    let one = root.descendant_for_byte_range(28, 29).expect("the 1");
    assert_eq!(one.kind(), "integer_literal");
    assert!(!root.has_error());
}

#[test]
fn errors_are_recovered_from() {
    let tree = parse("rust", b"fn main() { let x = ; }", None);
    assert!(tree.root_node().has_error());
    assert_eq!(tree.root_node().named_child(0).map(|n| n.kind()), Some("function_item"));
}

#[test]
fn queries_capture_with_fields_alternatives_quantifiers_and_predicates() {
    let text = b"fn main() { let Big = 1; let small = foo(2, 3); }";
    let tree = parse("rust", text, None);
    let language = languages::get("rust").expect("rust");
    let query = Query::new(
        language,
        r#"
        (function_item name: (identifier) @function)
        ((identifier) @constant (#match? @constant "^[A-Z]"))
        (call_expression function: (identifier) @call arguments: (arguments (integer_literal)+ @numbers))
        ["let" "fn"] @keyword
        ((identifier) @named (#eq? @named "small"))
        ((identifier) @either (#any-of? @either "foo" "nothing"))
        "#,
    )
    .expect("the query compiles");
    let names = query.capture_names().to_vec();
    let captured: Vec<(String, String)> = query
        .captures(tree.root_node(), text, 0..text.len())
        .into_iter()
        .map(|(c, _)| (names[c.index as usize].clone(), c.node.utf8_text(text).to_string()))
        .collect();
    let has = |name: &str, text: &str| captured.iter().any(|(n, t)| n == name && t == text);
    assert!(has("function", "main"), "{captured:?}");
    assert!(has("constant", "Big"));
    assert!(!has("constant", "small"));
    assert!(has("call", "foo"));
    assert!(has("numbers", "2") && has("numbers", "3"));
    assert!(has("keyword", "let") && has("keyword", "fn"));
    assert!(has("named", "small") && !has("named", "Big"));
    assert!(has("either", "foo"));
}

#[test]
fn queries_anchor_and_negate_fields() {
    let text = b"fn a() {} fn b() -> u8 { 1 }";
    let tree = parse("rust", text, None);
    let language = languages::get("rust").expect("rust");
    let query = Query::new(language, "(function_item !return_type name: (identifier) @plain)\n(block . (integer_literal) @first)")
        .expect("compiles");
    let names = query.capture_names().to_vec();
    let captured: Vec<(String, String)> = query
        .captures(tree.root_node(), text, 0..text.len())
        .into_iter()
        .map(|(c, _)| (names[c.index as usize].clone(), c.node.utf8_text(text).to_string()))
        .collect();
    assert_eq!(captured, vec![("plain".to_string(), "a".to_string()), ("first".to_string(), "1".to_string())]);
}

/// A Rust file of about 10,000 lines, from the sample repeated with the names changed.
fn big_rust_file() -> String {
    let mut text = String::new();
    let mut n = 0;
    while text.lines().count() < 10_000 {
        text.push_str(&RUST_SAMPLE.replace("Counter", &format!("Counter{n}")).replace("fn main", &format!("fn main{n}")));
        n += 1;
    }
    text
}

#[test]
fn a_ten_thousand_line_file_parses_and_reparses_quickly() {
    let text = big_rust_file();
    let lines = text.lines().count();
    let began = Instant::now();
    let mut tree = parse("rust", text.as_bytes(), None);
    let full = began.elapsed();
    assert!(!tree.root_node().has_error());
    // One character typed in the middle.
    let at = text.len() / 2;
    let at = (at..text.len()).find(|&i| text.as_bytes()[i] == b'\n').expect("a line end");
    let mut new_text = text.clone();
    new_text.insert(at, 'x');
    tree.edit(&InputEdit::from_texts(text.as_bytes(), new_text.as_bytes(), at, at, at + 1));
    let began = Instant::now();
    let reparsed = parse("rust", new_text.as_bytes(), Some(&tree));
    let edit = began.elapsed();
    let memory = reparsed.memory_size();
    eprintln!(
        "Tree-sitter speed: {lines} lines ({} KB) parsed in {:.1} ms, one-character edit reparsed in {:.2} ms, tree {} KB",
        text.len() / 1024,
        full.as_secs_f64() * 1000.0,
        edit.as_secs_f64() * 1000.0,
        memory / 1024
    );
    // A letter typed into a name in the middle, which leaves the code correct (the edit above makes an error,
    // and recovering from it reparses more).
    let at = text[text.len() / 2..].find("Counter").expect("a name") + text.len() / 2 + 3;
    let mut valid_text = text.clone();
    valid_text.insert(at, 'x');
    let mut tree = parse("rust", text.as_bytes(), None);
    tree.edit(&InputEdit::from_texts(text.as_bytes(), valid_text.as_bytes(), at, at, at + 1));
    let began = Instant::now();
    let valid = parse("rust", valid_text.as_bytes(), Some(&tree));
    let valid_edit = began.elapsed();
    assert!(!valid.root_node().has_error());
    eprintln!("Tree-sitter speed: a letter typed into a name reparsed in {:.2} ms", valid_edit.as_secs_f64() * 1000.0);
    // Loose limits, so a busy machine doesn't fail the test; the times printed are what's reported.
    assert!(full.as_secs_f64() < 5.0);
    assert!(edit < full);
}
