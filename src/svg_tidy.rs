//! Tidying an SVG at the text level: editor leftovers (Inkscape, Sodipodi, Illustrator, Sketch) taken out, comments,
//! empty groups, attributes that only say the default, numbers rounded, colours shortened, the file minified or
//! laid out. Nothing is drawn or re-made: the file is read as markup, changed where it can be changed safely and
//! written out again, so what the tidier doesn't know (other namespaces, scripts, styles) comes through as it was.
//! The window is `assets_host`; one undo puts everything back.

/// What to tidy.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Editor metadata, its namespaces, `<metadata>`, generator comments, the DOCTYPE.
    pub editor: bool,
    pub comments: bool,
    pub empty_groups: bool,
    pub defaults: bool,
    /// Decimal places to round numbers to, when set.
    pub round: Option<u8>,
    pub colours: bool,
    pub declaration: bool,
    pub layout: Layout,
}

impl Default for Options {
    fn default() -> Self {
        Options { editor: true, comments: true, empty_groups: true, defaults: true, round: Some(3), colours: true, declaration: false, layout: Layout::Keep }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Layout {
    /// The spacing the file has.
    #[default]
    Keep,
    /// No spacing between tags.
    Minify,
    /// One tag to a line, indented.
    Pretty,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Keep, Layout::Minify, Layout::Pretty];

    pub fn label(self) -> &'static str {
        match self {
            Layout::Keep => "Keep the layout",
            Layout::Minify => "Minify",
            Layout::Pretty => "Pretty print",
        }
    }
}

#[derive(Clone, Debug)]
enum Node {
    Element(Element),
    Text(String),
    Comment(String),
    /// A declaration, DOCTYPE, processing instruction or CDATA, as written.
    Raw(String),
}

#[derive(Clone, Debug)]
struct Element {
    name: String,
    attrs: Vec<(String, String, char)>,
    children: Vec<Node>,
    /// Written `<x/>`.
    empty: bool,
}

impl Element {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _, _)| n == name).map(|(_, v, _)| v.as_str())
    }
}

fn line_of(text: &str, at: usize) -> usize {
    text[..at.min(text.len())].bytes().filter(|&b| b == b'\n').count() + 1
}

fn parse(text: &str) -> Result<Vec<Node>, String> {
    let bytes = text.as_bytes();
    let mut i = 0;
    // Open elements, innermost last; the outermost list is the document's.
    let mut stack: Vec<Element> = Vec::new();
    let mut top: Vec<Node> = Vec::new();
    macro_rules! push {
        ($node:expr) => {
            match stack.last_mut() {
                Some(parent) => parent.children.push($node),
                None => top.push($node),
            }
        };
    }
    while i < bytes.len() {
        if bytes[i] != b'<' {
            let end = text[i..].find('<').map_or(text.len(), |p| i + p);
            push!(Node::Text(text[i..end].to_string()));
            i = end;
            continue;
        }
        let rest = &text[i..];
        let at = i;
        let bad = |what: &str| crate::i18n::tf!("This isn't SVG I can read: {what} on line {}.", line_of(text, at));
        if rest.starts_with("<!--") {
            let end = rest.find("-->").ok_or_else(|| bad(crate::i18n::tr("a comment that doesn't end")))?;
            push!(Node::Comment(rest[4..end].to_string()));
            i += end + 3;
        } else if rest.starts_with("<![CDATA[") {
            let end = rest.find("]]>").ok_or_else(|| bad(crate::i18n::tr("a CDATA section that doesn't end")))?;
            push!(Node::Raw(rest[..end + 3].to_string()));
            i += end + 3;
        } else if rest.starts_with("<?") {
            let end = rest.find("?>").ok_or_else(|| bad(crate::i18n::tr("an instruction that doesn't end")))?;
            push!(Node::Raw(rest[..end + 2].to_string()));
            i += end + 2;
        } else if rest.starts_with("<!") {
            // A DOCTYPE, which may hold [ ... ] with > inside.
            let mut depth = 0i32;
            let mut end = None;
            for (k, c) in rest.char_indices() {
                match c {
                    '[' => depth += 1,
                    ']' => depth -= 1,
                    '>' if depth <= 0 => {
                        end = Some(k);
                        break;
                    }
                    _ => {}
                }
            }
            let end = end.ok_or_else(|| bad(crate::i18n::tr("a declaration that doesn't end")))?;
            push!(Node::Raw(rest[..=end].to_string()));
            i += end + 1;
        } else if rest.starts_with("</") {
            let end = rest.find('>').ok_or_else(|| bad(crate::i18n::tr("a tag that doesn't end")))?;
            let name = rest[2..end].trim();
            let Some(el) = stack.pop() else { return Err(bad(&crate::i18n::tf!("a closing </{name}> with nothing open"))) };
            if el.name != name {
                return Err(bad(&crate::i18n::tf!("</{name}> where </{}> was expected", el.name)));
            }
            push!(Node::Element(el));
            i += end + 1;
        } else {
            // A start tag.
            let mut k = 1;
            let name_end = rest[k..].find(|c: char| c.is_whitespace() || c == '/' || c == '>').map_or(rest.len(), |p| k + p);
            let name = rest[k..name_end].to_string();
            if name.is_empty() {
                return Err(bad(crate::i18n::tr("a < that starts no tag")));
            }
            k = name_end;
            let mut attrs = Vec::new();
            let empty;
            loop {
                let skipped = rest[k..].len() - rest[k..].trim_start().len();
                k += skipped;
                let Some(c) = rest[k..].chars().next() else { return Err(bad(crate::i18n::tr("a tag that doesn't end"))) };
                if c == '>' {
                    empty = false;
                    k += 1;
                    break;
                }
                if rest[k..].starts_with("/>") {
                    empty = true;
                    k += 2;
                    break;
                }
                let n_end = rest[k..].find(|c: char| c == '=' || c.is_whitespace() || c == '>' || c == '/').map_or(rest.len(), |p| k + p);
                let attr_name = rest[k..n_end].to_string();
                if attr_name.is_empty() {
                    return Err(bad(crate::i18n::tr("a stray character in a tag")));
                }
                k = n_end;
                k += rest[k..].len() - rest[k..].trim_start().len();
                if !rest[k..].starts_with('=') {
                    return Err(bad(&crate::i18n::tf!("the attribute {attr_name} has no value")));
                }
                k += 1;
                k += rest[k..].len() - rest[k..].trim_start().len();
                let quote = rest[k..].chars().next().filter(|c| *c == '"' || *c == '\'').ok_or_else(|| bad(&crate::i18n::tf!("the attribute {attr_name} has no quotes")))?;
                let close = rest[k + 1..].find(quote).ok_or_else(|| bad(&crate::i18n::tf!("the attribute {attr_name} doesn't end")))?;
                attrs.push((attr_name, rest[k + 1..k + 1 + close].to_string(), quote));
                k += close + 2;
            }
            let el = Element { name, attrs, children: Vec::new(), empty };
            i += k;
            if empty {
                push!(Node::Element(el));
            } else {
                stack.push(el);
            }
        }
    }
    if let Some(open) = stack.last() {
        return Err(crate::i18n::tf!("This isn't SVG I can read: <{}> is never closed.", open.name));
    }
    Ok(top)
}

// ---- Numbers, colours, styles ----

/// A number rounded to `places`, as short as it goes: no trailing zeros, no leading zero.
pub fn round_number(s: &str, places: u8) -> String {
    let Ok(v) = s.parse::<f64>() else { return s.to_string() };
    if !v.is_finite() || v.abs() >= 1e15 {
        return s.to_string();
    }
    let mut t = format!("{:.*}", usize::from(places), v);
    if t.contains('.') {
        t = t.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if t == "-0" || t.is_empty() {
        t = "0".into();
    }
    if let Some(rest) = t.strip_prefix("0.") {
        t = format!(".{rest}");
    } else if let Some(rest) = t.strip_prefix("-0.") {
        t = format!("-.{rest}");
    }
    t
}

/// The length of the number that starts at `s`, if one does.
fn number_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        i += 1;
    }
    let digits_from = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut any = i > digits_from;
    if i < b.len() && b[i] == b'.' {
        let dot = i;
        i += 1;
        let frac = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        any |= i > frac;
        if i == frac && !any {
            return None;
        }
        if i == frac && dot == digits_from {
            return None;
        }
    }
    if !any {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'-' || b[j] == b'+') {
            j += 1;
        }
        if j < b.len() && b[j].is_ascii_digit() {
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            i = j;
        }
    }
    Some(i)
}

/// Every number in the text rounded, the rest left as it is.
fn round_all(s: &str, places: u8) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let c = rest.as_bytes()[0];
        if (c.is_ascii_digit() || c == b'.' || c == b'-' || c == b'+')
            && let Some(len) = number_len(rest)
        {
            out.push_str(&round_number(&rest[..len], places));
            i += len;
        } else {
            let ch = rest.chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

const NUMERIC: &[&str] = &[
    "transform", "gradientTransform", "patternTransform", "viewBox", "points", "x", "y", "width", "height", "cx", "cy", "r", "rx", "ry", "x1", "y1", "x2", "y2", "fx", "fy", "dx", "dy", "stroke-width", "offset",
    "opacity", "fill-opacity", "stroke-opacity", "stop-opacity", "font-size", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset",
];

const COLOUR_PROPS: &[&str] = &["fill", "stroke", "stop-color", "flood-color", "lighting-color", "color"];

const NAMES: &[(&str, &str)] = &[
    ("black", "000000"), ("white", "ffffff"), ("yellow", "ffff00"), ("cyan", "00ffff"), ("aqua", "00ffff"), ("magenta", "ff00ff"), ("fuchsia", "ff00ff"), ("red", "ff0000"), ("blue", "0000ff"), ("lime", "00ff00"),
    ("tan", "d2b48c"), ("gray", "808080"), ("grey", "808080"), ("navy", "000080"), ("teal", "008080"), ("olive", "808000"), ("silver", "c0c0c0"), ("maroon", "800000"), ("purple", "800080"), ("orange", "ffa500"),
    ("pink", "ffc0cb"), ("gold", "ffd700"), ("brown", "a52a2a"), ("green", "008000"), ("snow", "fffafa"), ("ivory", "fffff0"), ("azure", "f0ffff"), ("beige", "f5f5dc"), ("bisque", "ffe4c4"), ("coral", "ff7f50"),
    ("khaki", "f0e68c"), ("linen", "faf0e6"), ("peru", "cd853f"), ("plum", "dda0dd"), ("sienna", "a0522d"), ("tomato", "ff6347"), ("violet", "ee82ee"), ("wheat", "f5deb3"),
];

/// A colour value in its shortest form (a name, #rgb or #rrggbb); anything else comes back as it was.
pub fn shorten_colour(value: &str) -> String {
    let v = value.trim();
    let lower = v.to_ascii_lowercase();
    let hex6: Option<String> = if let Some(h) = lower.strip_prefix('#') {
        if h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()) {
            Some(h.to_string())
        } else if h.len() == 3 && h.bytes().all(|b| b.is_ascii_hexdigit()) {
            Some(h.chars().flat_map(|c| [c, c]).collect())
        } else {
            None
        }
    } else if let Some(args) = lower.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = args.split([',', ' ']).filter(|p| !p.is_empty()).collect();
        let channel = |p: &str| -> Option<u8> {
            if let Some(pc) = p.strip_suffix('%') {
                pc.parse::<f64>().ok().map(|x| (x.clamp(0.0, 100.0) * 2.55).round() as u8)
            } else {
                p.parse::<f64>().ok().filter(|x| (0.0..=255.0).contains(x) && x.fract() == 0.0).map(|x| x as u8)
            }
        };
        match parts.as_slice() {
            [r, g, b] => match (channel(r), channel(g), channel(b)) {
                (Some(r), Some(g), Some(b)) => Some(format!("{r:02x}{g:02x}{b:02x}")),
                _ => None,
            },
            _ => None,
        }
    } else {
        NAMES.iter().find(|(n, _)| *n == lower).map(|(_, h)| (*h).to_string())
    };
    let Some(hex) = hex6 else { return value.to_string() };
    let b = hex.as_bytes();
    let short = if b[0] == b[1] && b[2] == b[3] && b[4] == b[5] { format!("#{}{}{}", b[0] as char, b[2] as char, b[4] as char) } else { format!("#{hex}") };
    match NAMES.iter().find(|(_, h)| *h == hex) {
        Some((name, _)) if name.len() < short.len() => (*name).to_string(),
        _ => short,
    }
}

/// A `style` attribute tidied: editor properties dropped, numbers rounded, colours shortened, defaults left.
fn tidy_style(style: &str, o: &Options) -> String {
    let mut out: Vec<String> = Vec::new();
    for decl in style.split(';') {
        let decl = decl.trim();
        if decl.is_empty() {
            continue;
        }
        let Some((prop, value)) = decl.split_once(':') else {
            out.push(decl.to_string());
            continue;
        };
        let (prop, value) = (prop.trim(), value.trim());
        if o.editor && (prop.starts_with("-inkscape-") || prop == "enable-background") {
            continue;
        }
        let mut value = value.to_string();
        if let Some(places) = o.round
            && NUMERIC.contains(&prop)
        {
            value = round_all(&value, places);
        }
        if o.colours && COLOUR_PROPS.contains(&prop) {
            value = shorten_colour(&value);
        }
        out.push(format!("{prop}:{value}"));
    }
    out.join(";")
}

// ---- Path data ----

/// Path data rewritten with numbers rounded (when asked) and the fewest separators. None when it can't be read.
fn tidy_path(d: &str, places: Option<u8>) -> Option<String> {
    let b = d.as_bytes();
    let mut i = 0;
    let mut out = String::new();
    let mut last_number: Option<String> = None;
    let skip = |i: &mut usize| {
        while *i < b.len() && (b[*i].is_ascii_whitespace() || b[*i] == b',') {
            *i += 1;
        }
    };
    let put = |out: &mut String, token: String, last: &mut Option<String>| {
        if let Some(prev) = last.as_ref() {
            let sep = !(token.starts_with('-') || (token.starts_with('.') && prev.contains('.')));
            if sep {
                out.push(' ');
            }
        }
        out.push_str(&token);
        *last = Some(token);
    };
    let mut command: Option<u8> = None;
    skip(&mut i);
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphabetic() {
            if !b"MmLlHhVvCcSsQqTtAaZz".contains(&c) {
                return None;
            }
            command = Some(c);
            out.push(c as char);
            last_number = None;
            i += 1;
            skip(&mut i);
            if c == b'Z' || c == b'z' {
                // Nothing follows a close but the next command.
                if i < b.len() && !b[i].is_ascii_alphabetic() {
                    return None;
                }
            }
            continue;
        }
        let cmd = command?;
        let arity = match cmd.to_ascii_uppercase() {
            b'M' | b'L' | b'T' => 2,
            b'H' | b'V' => 1,
            b'C' => 6,
            b'S' | b'Q' => 4,
            b'A' => 7,
            _ => return None,
        };
        for n in 0..arity {
            skip(&mut i);
            // An arc's two flags are single digits that may touch the next number.
            let flag = cmd.eq_ignore_ascii_case(&b'A') && (n == 3 || n == 4);
            let len = if flag {
                if i < b.len() && (b[i] == b'0' || b[i] == b'1') { 1 } else { return None }
            } else {
                number_len(&d[i..])?
            };
            let text = &d[i..i + len];
            i += len;
            let token = match places {
                Some(p) if !flag => round_number(text, p),
                _ if flag => text.to_string(),
                _ => text.trim_start_matches('+').to_string(),
            };
            if flag {
                // Flags go in with a space either side: always safe.
                if last_number.is_some() {
                    out.push(' ');
                }
                out.push_str(&token);
                last_number = Some("0".into());
                if n == 4 {
                    // The next number needs its separator whatever it starts with.
                    last_number = Some("0.".into());
                }
            } else {
                put(&mut out, token, &mut last_number);
            }
        }
        skip(&mut i);
    }
    Some(out)
}

// ---- The tidy ----

const INHERITED_DEFAULTS: &[(&str, &[&str])] = &[
    ("fill-opacity", &["1"]),
    ("stroke-opacity", &["1"]),
    ("stroke", &["none"]),
    ("stroke-width", &["1"]),
    ("stroke-linecap", &["butt"]),
    ("stroke-linejoin", &["miter"]),
    ("stroke-miterlimit", &["4"]),
    ("fill-rule", &["nonzero"]),
    ("clip-rule", &["nonzero"]),
    ("fill", &["black", "#000", "#000000"]),
    ("stroke-dasharray", &["none"]),
    ("stroke-dashoffset", &["0"]),
    ("visibility", &["visible"]),
];

/// Where the editors' own names begin.
const EDITOR_PREFIXES: &[&str] = &["inkscape", "sodipodi", "rdf", "cc", "dc", "dcterms", "sketch", "i", "a", "x", "xmp", "xmpMM", "illustrator", "ns", "adobe"];

fn prefix_of(name: &str) -> Option<&str> {
    name.split_once(':').map(|(p, _)| p)
}

struct Walk<'a> {
    o: &'a Options,
    /// Whether the drawing leans on things (style sheets, uses, symbols) that make a default attribute mean something.
    unsafe_defaults: bool,
}

fn any_element(nodes: &[Node], f: &dyn Fn(&Element) -> bool) -> bool {
    nodes.iter().any(|n| matches!(n, Node::Element(e) if f(e) || any_element(&e.children, f)))
}

impl Walk<'_> {
    fn tidy_nodes(&self, nodes: &mut Vec<Node>, parent: &str, inherited_set: &[String]) {
        let o = self.o;
        nodes.retain(|n| match n {
            Node::Comment(c) => {
                let t = c.trim_start();
                !(o.comments || (o.editor && (t.starts_with("Generator") || t.starts_with("Created with") || t.starts_with("Uploaded to"))))
            }
            Node::Raw(r) => {
                !(o.editor && (r.starts_with("<!DOCTYPE") || r.starts_with("<?xpacket") || r.starts_with("<?adobe")) || o.declaration && r.starts_with("<?xml ") && parent.is_empty())
            }
            Node::Element(e) => !(o.editor && (e.name == "metadata" || prefix_of(&e.name).is_some_and(|p| EDITOR_PREFIXES.contains(&p)))),
            Node::Text(_) => true,
        });
        for n in nodes.iter_mut() {
            if let Node::Element(e) = n {
                self.tidy_element(e, inherited_set);
            }
        }
        if o.empty_groups {
            nodes.retain(|n| match n {
                Node::Element(e) if e.name == "g" || e.name == "defs" => e.children.iter().any(|c| match c {
                    Node::Text(t) => !t.trim().is_empty(),
                    _ => true,
                }),
                _ => true,
            });
        }
    }

    fn tidy_element(&self, e: &mut Element, inherited_set: &[String]) {
        let o = self.o;
        let root = e.name == "svg" && inherited_set.is_empty();
        let is_style = e.name == "style" || e.name == "script";
        // Attributes first.
        let mut kept = Vec::new();
        for (name, value, quote) in std::mem::take(&mut e.attrs) {
            let editor_attr = o.editor && (prefix_of(&name).is_some_and(|p| EDITOR_PREFIXES.contains(&p) && p != "x") || name == "data-name" || (root && (name == "enable-background" || name == "version" || name == "baseProfile")));
            if editor_attr || (o.editor && name.starts_with("xmlns:") && EDITOR_PREFIXES.contains(&&name[6..])) {
                continue;
            }
            if o.defaults && self.is_default(e, &name, &value, inherited_set) {
                continue;
            }
            let value = self.tidy_value(&e.name, &name, value);
            if name == "style" && value.is_empty() {
                continue;
            }
            kept.push((name, value, quote));
        }
        e.attrs = kept;
        // What this element sets, for those inside it.
        let mut set: Vec<String> = inherited_set.to_vec();
        for (n, v, _) in &e.attrs {
            if INHERITED_DEFAULTS.iter().any(|(p, _)| p == n) {
                set.push(n.clone());
            }
            if n == "style" {
                set.extend(v.split(';').filter_map(|d| d.split_once(':')).map(|(p, _)| p.trim().to_string()));
            }
        }
        if is_style {
            return;
        }
        let mut children = std::mem::take(&mut e.children);
        self.tidy_nodes(&mut children, &e.name, &set);
        e.children = children;
    }

    fn is_default(&self, e: &Element, name: &str, value: &str, inherited_set: &[String]) -> bool {
        let v = value.trim();
        // Not inherited, so the same wherever the element is.
        match name {
            "opacity" | "stop-opacity" if v == "1" || v == "1.0" => return true,
            "display" if v == "inline" => return true,
            "x" | "y" if matches!(e.name.as_str(), "rect" | "use" | "image") && matches!(v, "0" | "0px") => return true,
            "x" | "y" if e.name == "svg" && inherited_set.is_empty() && matches!(v, "0" | "0px") => return true,
            _ => {}
        }
        if self.unsafe_defaults || inherited_set.iter().any(|s| s == name) {
            return false;
        }
        INHERITED_DEFAULTS.iter().any(|(p, values)| *p == name && values.contains(&v))
    }

    fn tidy_value(&self, element: &str, name: &str, value: String) -> String {
        let o = self.o;
        if name == "style" {
            return tidy_style(&value, o);
        }
        if (name == "d" && element == "path") && (o.round.is_some() || o.layout == Layout::Minify) {
            return tidy_path(&value, o.round).unwrap_or(value);
        }
        if let Some(places) = o.round
            && NUMERIC.contains(&name)
        {
            return round_all(&value, places);
        }
        if o.colours && COLOUR_PROPS.contains(&name) {
            return shorten_colour(&value);
        }
        value
    }
}

/// The namespaces declared that nothing uses.
fn drop_unused_namespaces(nodes: &mut [Node]) {
    fn used(nodes: &[Node], out: &mut Vec<String>) {
        for n in nodes {
            if let Node::Element(e) = n {
                out.extend(prefix_of(&e.name).map(str::to_string));
                for (a, _, _) in &e.attrs {
                    if !a.starts_with("xmlns:") {
                        out.extend(prefix_of(a).map(str::to_string));
                    }
                }
                used(&e.children, out);
            }
        }
    }
    fn strip(nodes: &mut [Node], used: &[String]) {
        for n in nodes {
            if let Node::Element(e) = n {
                e.attrs.retain(|(a, _, _)| !a.strip_prefix("xmlns:").is_some_and(|p| !used.iter().any(|u| u == p)));
                strip(&mut e.children, used);
            }
        }
    }
    let mut u = Vec::new();
    used(nodes, &mut u);
    strip(nodes, &u);
}

// ---- Writing ----

/// Elements whose text is content: spacing inside them stays.
fn keeps_space(e: &Element) -> bool {
    matches!(e.name.as_str(), "text" | "tspan" | "textPath" | "style" | "script" | "pre" | "title" | "desc") || e.attr("xml:space") == Some("preserve")
}

fn write_attrs(out: &mut String, e: &Element, collapse: bool) {
    for (n, v, q) in &e.attrs {
        out.push(' ');
        out.push_str(n);
        out.push('=');
        let v = if collapse && n != "d" { v.split_whitespace().collect::<Vec<_>>().join(" ") } else { v.clone() };
        let q = if v.contains(*q) { if *q == '"' { '\'' } else { '"' } } else { *q };
        out.push(q);
        out.push_str(&v);
        out.push(q);
    }
}

fn write_node(out: &mut String, n: &Node, layout: Layout, depth: usize, indent: bool) {
    match n {
        Node::Text(t) => out.push_str(t),
        Node::Comment(c) => {
            out.push_str("<!--");
            out.push_str(c);
            out.push_str("-->");
        }
        Node::Raw(r) => out.push_str(r),
        Node::Element(e) => {
            out.push('<');
            out.push_str(&e.name);
            write_attrs(out, e, layout == Layout::Minify);
            let blank = e.children.iter().all(|c| matches!(c, Node::Text(t) if t.trim().is_empty()));
            if e.children.is_empty() && e.empty || (layout != Layout::Keep && blank && !keeps_space(e)) {
                out.push_str("/>");
                return;
            }
            out.push('>');
            let mixed = keeps_space(e) || e.children.iter().any(|c| matches!(c, Node::Text(t) if !t.trim().is_empty()));
            if layout == Layout::Keep || mixed {
                for c in &e.children {
                    write_node(out, c, if mixed { Layout::Keep } else { layout }, depth + 1, false);
                }
            } else {
                for c in e.children.iter().filter(|c| !matches!(c, Node::Text(_))) {
                    if indent {
                        out.push('\n');
                        out.push_str(&"  ".repeat(depth + 1));
                    }
                    write_node(out, c, layout, depth + 1, indent);
                }
                if indent {
                    out.push('\n');
                    out.push_str(&"  ".repeat(depth));
                }
            }
            out.push_str("</");
            out.push_str(&e.name);
            out.push('>');
        }
    }
}

/// The tidied SVG.
pub fn tidy(text: &str, o: &Options) -> Result<String, String> {
    let mut nodes = parse(text)?;
    if !any_element(&nodes, &|e| e.name == "svg") {
        return Err(crate::i18n::tr("This isn't an SVG drawing: there is no <svg> element.").to_string());
    }
    let walk = Walk { o, unsafe_defaults: any_element(&nodes, &|e| matches!(e.name.as_str(), "style" | "use" | "symbol" | "marker" | "pattern" | "mask" | "clipPath" | "filter")) };
    walk.tidy_nodes(&mut nodes, "", &[]);
    if o.editor {
        drop_unused_namespaces(&mut nodes);
    }
    let mut out = String::new();
    let indent = o.layout == Layout::Pretty;
    let tidy_layout = o.layout != Layout::Keep;
    let mut first = true;
    for n in &nodes {
        if tidy_layout {
            // Between top-level pieces: nothing, or a line.
            if matches!(n, Node::Text(t) if t.trim().is_empty()) {
                continue;
            }
            if !first && indent {
                out.push('\n');
            }
        }
        write_node(&mut out, n, o.layout, 0, indent);
        first = false;
    }
    if indent {
        out.push('\n');
    }
    Ok(out)
}

/// Whether the text looks like an SVG (for offering the tidy).
pub fn looks_like_svg(text: &str) -> bool {
    text.contains("<svg")
}

#[cfg(test)]
#[path = "svg_tidy_tests.rs"]
mod tests;
