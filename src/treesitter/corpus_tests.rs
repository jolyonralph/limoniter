//! Each grammar's own test corpus (`test/corpus/*.txt` in its repository, copied to `testdata/`): examples of
//! source and the tree Tree-sitter's C library makes for it. Parsing them with the port and comparing the trees is
//! how the port is checked against the original.

use super::languages;

pub struct Example {
    pub name: String,
    pub input: Vec<u8>,
    pub output: String,
    pub has_fields: bool,
    pub error: bool,
    pub skip: bool,
    pub language: Option<String>,
}

fn delimiter(line: &str, c: char) -> Option<(usize, &str)> {
    let len = line.len() - line.trim_start_matches(c).len();
    if len < 3 {
        return None;
    }
    Some((len, line[len..].trim_end_matches(['\r', '\n'])))
}

fn suffix_matches(first: Option<&str>, suffix: &str) -> bool {
    match (first, suffix.is_empty()) {
        (None, true) => true,
        (Some(f), false) => f == suffix,
        _ => false,
    }
}

fn normalize(raw: &str) -> (String, bool) {
    let mut result = String::new();
    let mut prev_space = false;
    for line in raw.lines() {
        if line.trim_start().starts_with(';') {
            continue;
        }
        for ch in line.chars() {
            if ch.is_whitespace() {
                if !prev_space && !result.is_empty() {
                    result.push(' ');
                    prev_space = true;
                }
            } else {
                if ch == ')' && prev_space {
                    result.pop();
                }
                result.push(ch);
                prev_space = false;
            }
        }
        if !result.is_empty() && !prev_space {
            result.push(' ');
            prev_space = true;
        }
    }
    let result = result.trim_end().to_string();
    let has_fields = result.contains(": (");
    (result, has_fields)
}

/// Drops ` field: ` labels from an S-expression, as the Tree-sitter CLI does when the expected tree has none.
pub fn strip_fields(sexp: &str) -> String {
    let mut result = String::with_capacity(sexp.len());
    let mut remaining = sexp;
    while let Some(pos) = remaining.find(": (") {
        if let Some(space) = remaining[..pos].rfind(' ') {
            let word = &remaining[space + 1..pos];
            if !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                result.push_str(&remaining[..=space]);
                result.push('(');
                remaining = &remaining[pos + 3..];
                continue;
            }
        }
        result.push_str(&remaining[..pos + 3]);
        remaining = &remaining[pos + 3..];
    }
    result.push_str(remaining);
    result
}

struct Header {
    name: String,
    error: bool,
    skip: bool,
    language: Option<String>,
    body_start: usize,
}

fn parse_header(lines: &[&str], first_suffix: Option<&str>, start: usize) -> Option<Header> {
    let (_, suffix) = delimiter(lines[start], '=')?;
    if !suffix_matches(first_suffix, suffix) {
        return None;
    }
    let mut name = String::new();
    let (mut seen_marker, mut error, mut skip, mut language) = (false, false, false, None);
    let mut i = start + 1;
    while i < lines.len() {
        if let Some((_, s)) = delimiter(lines[i], '=')
            && suffix_matches(first_suffix, s)
        {
            break;
        }
        let trimmed = lines[i].trim();
        if trimmed.is_empty() && !seen_marker {
            return None;
        }
        match trimmed.split('(').next().unwrap_or("") {
            ":skip" => (seen_marker, skip) = (true, true),
            ":error" => (seen_marker, error) = (true, true),
            ":language" => {
                seen_marker = true;
                language = trimmed.strip_prefix(":language(").and_then(|s| s.strip_suffix(')')).map(str::to_string);
            }
            ":platform" | ":fail-fast" | ":cst" => seen_marker = true,
            _ if !seen_marker => name.push_str(lines[i]),
            _ => {}
        }
        i += 1;
    }
    if i >= lines.len() {
        return None;
    }
    Some(Header { name: name.trim_end().to_string(), error, skip, language, body_start: i + 1 })
}

fn build(body: &[&str], first_suffix: Option<&str>, header: Header) -> Option<Example> {
    let mut best: Option<usize> = None;
    let mut best_len = 0;
    for (j, line) in body.iter().enumerate() {
        if let Some((len, suffix)) = delimiter(line, '-')
            && suffix_matches(first_suffix, suffix)
            && len + suffix.len() >= best_len
        {
            best = Some(j);
            best_len = len + suffix.len();
        }
    }
    let divider = best?;
    let mut input: Vec<u8> = body[..divider].iter().flat_map(|l| l.bytes()).collect();
    if input.last() == Some(&b'\n') {
        input.pop();
    }
    if input.last() == Some(&b'\r') {
        input.pop();
    }
    let raw: String = body[divider + 1..].concat();
    let (output, has_fields) = normalize(&raw);
    Some(Example {
        name: header.name,
        input,
        output,
        has_fields,
        error: header.error,
        skip: header.skip,
        language: header.language,
    })
}

/// Reads a corpus file into its examples, as the Tree-sitter CLI does.
pub fn parse_corpus(content: &str) -> Vec<Example> {
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let first_suffix = lines.iter().find_map(|l| match delimiter(l, '=') {
        Some((_, s)) if !s.is_empty() => Some(s.to_string()),
        _ => None,
    });
    let mut out = Vec::new();
    let mut i = 0;
    let mut previous: Option<Header> = None;
    while i < lines.len() {
        let Some(header) = parse_header(&lines, first_suffix.as_deref(), i) else {
            i += 1;
            continue;
        };
        let opening = i;
        i = header.body_start;
        if let Some(prev) = previous.take() {
            let start = prev.body_start;
            if let Some(e) = build(&lines[start..opening], first_suffix.as_deref(), prev) {
                out.push(e);
            }
        }
        previous = Some(header);
    }
    if let Some(prev) = previous {
        let start = prev.body_start;
        if let Some(e) = build(&lines[start..], first_suffix.as_deref(), prev) {
            out.push(e);
        }
    }
    out
}

pub struct CorpusResult {
    pub passed: usize,
    pub failed: Vec<String>,
}

/// Runs every example in `testdata/DIR/` with the language `default_language` (or the one an example names).
pub fn run_corpus(dir: &str, default_language: &str) -> CorpusResult {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/treesitter/testdata").join(dir);
    let mut files: Vec<_> = std::fs::read_dir(&path).expect("corpus folder").flatten().map(|e| e.path()).collect();
    files.sort();
    let mut result = CorpusResult { passed: 0, failed: Vec::new() };
    let mut parser = super::Parser::new();
    for file in files {
        let content = std::fs::read_to_string(&file).expect("corpus file");
        for example in parse_corpus(&content) {
            if example.skip {
                continue;
            }
            let language_name = example.language.as_deref().unwrap_or(default_language);
            let Some(language) = languages::get(language_name) else { continue };
            parser.set_language(language);
            let file_name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let Some(tree) = parser.parse(&example.input, None) else {
                result.failed.push(format!("{file_name}: {}: no tree", example.name));
                continue;
            };
            let root = tree.root_node();
            let ok = if example.error {
                root.has_error()
            } else {
                let actual = root.to_sexp();
                let actual = if example.has_fields { actual } else { strip_fields(&actual) };
                if actual != example.output {
                    result.failed.push(format!(
                        "{file_name}: {}\n  expected: {}\n  actual:   {}",
                        example.name, example.output, actual
                    ));
                    continue;
                }
                true
            };
            if ok {
                result.passed += 1;
            } else {
                result.failed.push(format!("{file_name}: {}: expected an error", example.name));
            }
        }
    }
    result
}

fn check(dir: &str, language: &str, at_least: usize) {
    let result = run_corpus(dir, language);
    for f in &result.failed {
        eprintln!("FAILED {f}");
    }
    eprintln!("{dir}: {} passed, {} failed", result.passed, result.failed.len());
    assert!(result.passed >= at_least, "{dir}: only {} passed", result.passed);
    assert!(result.failed.is_empty(), "{dir}: {} failed", result.failed.len());
}

#[test]
fn corpus_json() {
    check("json", "json", 6);
}

#[test]
fn corpus_rust() {
    check("rust", "rust", 151);
}

#[test]
fn corpus_c() {
    check("c", "c", 85);
}

#[test]
fn corpus_cpp() {
    check("cpp", "cpp", 105);
}

#[test]
fn corpus_python() {
    check("python", "python", 117);
}

#[test]
fn corpus_javascript() {
    check("javascript", "javascript", 116);
}

#[test]
fn corpus_typescript() {
    check("typescript", "typescript", 112);
}

#[test]
fn corpus_go() {
    check("go", "go", 67);
}

#[test]
fn corpus_java() {
    check("java", "java", 108);
}

#[test]
fn corpus_bash() {
    check("bash", "bash", 100);
}

#[test]
fn corpus_php() {
    check("php", "php", 161);
}

#[test]
fn corpus_html() {
    check("html", "html", 20);
}

#[test]
fn corpus_css() {
    check("css", "css", 40);
}
