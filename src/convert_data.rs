//! Format, Convert: JSON, YAML and TOML into one another, URL encoding and HTML entities.
//!
//! `serde_json::Value` is the middle of the three data formats: each is read into it and written out of it, so any
//! pair works. What a format can't hold is said in words (TOML has no null, and a TOML document is a table), never
//! lost silently.

use serde_json::{Map, Number, Value};

// ---------- Reading and writing the data formats ----------

/// JSON, read strictly.
pub fn read_json(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| crate::i18n::tf!("This isn't JSON: {}", crate::tools::json_error_text(&e)))
}

/// YAML (the first document), which JSON also is.
pub fn read_yaml(text: &str) -> Result<Value, String> {
    let docs = yaml_rust::YamlLoader::load_from_str(text).map_err(|e| crate::i18n::tf!("This isn't YAML that can be read: {e}"))?;
    if docs.len() > 1 {
        return Err(crate::i18n::tf!("There are {} YAML documents here (separated by ---). Select the one to convert.", docs.len()));
    }
    Ok(docs.first().map_or(Value::Null, crate::regex_tester::yaml_to_json))
}

/// TOML as JSON would have it: dates and times become text.
pub fn read_toml(text: &str) -> Result<Value, String> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| crate::i18n::tf!("This isn't TOML that can be read: {e}"))?;
    Ok(toml_to_json(&toml::Value::Table(table)))
}

fn toml_to_json(value: &toml::Value) -> Value {
    match value {
        toml::Value::String(s) => Value::String(s.clone()),
        toml::Value::Integer(n) => Value::from(*n),
        toml::Value::Float(f) => Number::from_f64(*f).map_or_else(|| Value::String(f.to_string()), Value::Number),
        toml::Value::Boolean(b) => Value::Bool(*b),
        toml::Value::Datetime(d) => Value::String(d.to_string()),
        toml::Value::Array(items) => Value::Array(items.iter().map(toml_to_json).collect()),
        toml::Value::Table(table) => Value::Object(table.iter().map(|(k, v)| (k.clone(), toml_to_json(v))).collect()),
    }
}

/// The value as a TOML document: it has to be an object, and nothing in it may be null.
pub fn write_toml(value: &Value) -> Result<String, String> {
    let Value::Object(_) = value else {
        return Err(crate::i18n::tr("A TOML document is a table of keys, so only a JSON object (or the same in YAML) can be written as one. This is a list or a single value.").into());
    };
    let converted = json_to_toml(value, &mut Vec::new())?;
    toml::to_string_pretty(&converted).map_err(|e| crate::i18n::tf!("TOML can't hold this: {e}"))
}

fn json_to_toml(value: &Value, path: &mut Vec<String>) -> Result<toml::Value, String> {
    Ok(match value {
        Value::Null => {
            let at = if path.is_empty() { String::new() } else { path.join(".") };
            return Err(crate::i18n::tf!("TOML has no null, and there is one at \u{201C}{at}\u{201D}. Take it out or give it a value first."));
        }
        Value::Bool(b) => toml::Value::Boolean(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => toml::Value::Integer(i),
            None => toml::Value::Float(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => toml::Value::String(s.clone()),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                path.push(i.to_string());
                out.push(json_to_toml(item, path)?);
                path.pop();
            }
            toml::Value::Array(out)
        }
        Value::Object(map) => {
            let mut table = toml::Table::new();
            for (key, item) in map {
                path.push(key.clone());
                table.insert(key.clone(), json_to_toml(item, path)?);
                path.pop();
            }
            toml::Value::Table(table)
        }
    })
}

/// The value as a YAML document (no leading `---`).
pub fn write_yaml(value: &Value) -> Result<String, String> {
    let yaml = json_to_yaml(value);
    let mut out = String::new();
    yaml_rust::YamlEmitter::new(&mut out).dump(&yaml).map_err(|e| crate::i18n::tf!("YAML can't hold this: {e:?}"))?;
    let body = out.strip_prefix("---").map_or(out.as_str(), |rest| rest.trim_start_matches([' ', '\n']));
    Ok(format!("{}\n", body.trim_end()))
}

fn json_to_yaml(value: &Value) -> yaml_rust::Yaml {
    use yaml_rust::Yaml;
    match value {
        Value::Null => Yaml::Null,
        Value::Bool(b) => Yaml::Boolean(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Yaml::Integer(i),
            None => Yaml::Real(n.to_string()),
        },
        Value::String(s) => Yaml::String(s.clone()),
        Value::Array(items) => Yaml::Array(items.iter().map(json_to_yaml).collect()),
        Value::Object(map) => Yaml::Hash(map.iter().map(|(k, v)| (Yaml::String(k.clone()), json_to_yaml(v))).collect()),
    }
}

/// JSON with its object keys in order, at every depth.
pub fn sort_keys(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            Value::Object(keys.into_iter().map(|k| (k.clone(), sort_keys(&map[k]))).collect::<Map<_, _>>())
        }
        Value::Array(items) => Value::Array(items.iter().map(sort_keys).collect()),
        other => other.clone(),
    }
}

fn pretty_json(value: &Value) -> Result<String, String> {
    serde_json::to_string_pretty(value).map(|s| s + "\n").map_err(|e| e.to_string())
}

pub fn json_to_yaml_text(text: &str) -> Result<String, String> {
    write_yaml(&read_json(text)?)
}
pub fn yaml_to_json_text(text: &str) -> Result<String, String> {
    pretty_json(&read_yaml(text)?)
}
pub fn json_to_toml_text(text: &str) -> Result<String, String> {
    write_toml(&read_json(text)?)
}
pub fn toml_to_json_text(text: &str) -> Result<String, String> {
    pretty_json(&read_toml(text)?)
}
pub fn yaml_to_toml_text(text: &str) -> Result<String, String> {
    write_toml(&read_yaml(text)?)
}
pub fn toml_to_yaml_text(text: &str) -> Result<String, String> {
    write_yaml(&read_toml(text)?)
}
pub fn json_sorted_text(text: &str) -> Result<String, String> {
    pretty_json(&sort_keys(&read_json(text)?))
}

// ---------- XML ----------
//
// XML goes through JSON by one convention, the same both ways:
//
// - an element is a member named after it; its attributes are members named `"@name"`;
// - text is the member's value when the element has nothing else, and a member `"#text"` when it also has attributes
//   or child elements (text pieces between children are joined with a space, so where they sat is lost);
// - elements of one name beside each other become an array (an array of one comes back as the single element, as
//   XML can't tell the two apart);
// - namespace prefixes stay in the names (`"svg:rect"`, `"@xlink:href"`) and each `xmlns` declaration is an attribute
//   (`"@xmlns:svg"`), so the namespaces survive the round trip;
// - text that reads as a number, `true` or `false` becomes that in JSON (not `007`, `+5` or `1.50`, which would
//   come back different), and an empty element is `null`;
// - the XML declaration, comments and processing instructions have no place in JSON and are dropped, and the status
//   line says so;
// - going back, JSON needs one root: a document with one top-level member that isn't an array or an attribute uses
//   it, and anything else gets a `<root>`, and the status line says so.

/// What the XML had that JSON can't keep, for the status line.
fn xml_dropped(text: &str, document: &roxmltree::Document) -> Option<String> {
    let declaration = text.trim_start_matches('\u{FEFF}').trim_start().starts_with("<?xml");
    let comments = document.descendants().any(|n| n.is_comment());
    let instructions = document.descendants().any(|n| n.is_pi());
    let mut left: Vec<String> = Vec::new();
    if declaration {
        left.push(crate::i18n::tr("the XML declaration").into());
    }
    if comments {
        left.push(crate::i18n::tr("comments").into());
    }
    if instructions {
        left.push(crate::i18n::tr("processing instructions").into());
    }
    (!left.is_empty()).then(|| crate::i18n::tf!("JSON has no place for {}, so they were left out.", left.join(", ")))
}

/// The element's or attribute's name with its namespace prefix, as written.
fn prefixed(node: roxmltree::Node, namespace: Option<&str>, local: &str) -> String {
    match namespace.and_then(|uri| node.lookup_prefix(uri)) {
        Some(prefix) if !prefix.is_empty() => format!("{prefix}:{local}"),
        _ => local.to_string(),
    }
}

/// XML read as a value by the convention above, and what was dropped on the way.
pub fn read_xml(text: &str) -> Result<(Value, Option<String>), String> {
    let document = roxmltree::Document::parse_with_options(text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| crate::i18n::tf!("This isn't XML: {e}"))?;
    let root = document.root_element();
    let mut top = Map::new();
    top.insert(prefixed(root, root.tag_name().namespace(), root.tag_name().name()), xml_element(root));
    Ok((Value::Object(top), xml_dropped(text, &document)))
}

/// Text as the JSON value it reads as: a number, true, false, or else a string. Numbers that wouldn't come back
/// written the same (leading zeros, a `+`, very long ones) stay strings.
fn typed(text: &str) -> Value {
    match text {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        _ => {}
    }
    if let Ok(number) = serde_json::from_str::<Number>(text)
        && number.to_string() == text
    {
        return Value::Number(number);
    }
    Value::String(text.to_string())
}

fn xml_element(node: roxmltree::Node) -> Value {
    let mut map = Map::new();
    // Namespaces declared here (not the ones inherited), so they can be declared again.
    let inherited: Vec<(Option<&str>, &str)> = node.parent().filter(|p| p.is_element()).map(|p| p.namespaces().map(|n| (n.name(), n.uri())).collect()).unwrap_or_default();
    for ns in node.namespaces() {
        if ns.name() == Some("xml") || inherited.contains(&(ns.name(), ns.uri())) {
            continue;
        }
        let key = ns.name().map_or_else(|| "@xmlns".to_string(), |p| format!("@xmlns:{p}"));
        map.insert(key, Value::String(ns.uri().to_string()));
    }
    for attribute in node.attributes() {
        map.insert(format!("@{}", prefixed(node, attribute.namespace(), attribute.name())), typed(attribute.value()));
    }
    let mut pieces: Vec<&str> = Vec::new();
    for child in node.children() {
        if child.is_element() {
            let name = prefixed(child, child.tag_name().namespace(), child.tag_name().name());
            let value = xml_element(child);
            match map.get_mut(&name) {
                Some(Value::Array(items)) => items.push(value),
                Some(existing) => {
                    let first = existing.take();
                    *existing = Value::Array(vec![first, value]);
                }
                None => {
                    map.insert(name, value);
                }
            }
        } else if child.is_text() {
            let piece = child.text().unwrap_or("").trim();
            if !piece.is_empty() {
                pieces.push(piece);
            }
        }
    }
    let text = pieces.join(" ");
    if map.is_empty() {
        return if text.is_empty() { Value::Null } else { typed(&text) };
    }
    if !text.is_empty() {
        map.insert("#text".into(), Value::String(text));
    }
    Value::Object(map)
}

/// A value as XML, laid out with two spaces of indent, and a note if a `<root>` had to be made.
pub fn write_xml(value: &Value) -> (String, Option<String>) {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let mut note = None;
    match value {
        // One member at the top, not an array or an attribute: that's the root element.
        Value::Object(map) if map.len() == 1 && !map.keys().next().is_some_and(|k| k.starts_with('@') || k == "#text") && !map.values().any(Value::is_array) => {
            let (name, inner) = map.iter().next().expect("one member");
            write_element(&mut out, name, inner, 0);
        }
        Value::Array(items) => {
            note = Some(crate::i18n::tr("A JSON list has no single root, so the items are inside a <root> element.").to_string());
            out += "<root>\n";
            for item in items {
                write_element(&mut out, "item", item, 1);
            }
            out += "</root>\n";
        }
        Value::Object(map) => {
            note = Some(crate::i18n::tr("XML needs one root element and this JSON doesn't have exactly one, so everything is inside a <root> element.").to_string());
            // Attributes and text at the top belong to the root.
            write_element(&mut out, "root", &Value::Object(map.clone()), 0);
        }
        other => write_element(&mut out, "root", other, 0),
    }
    (out, note)
}

/// A JSON member's name made into an XML name: letters, digits, `_`, `-`, `.` and `:`, not starting with a digit, a
/// `-` or a `.`. `xmlns` and `xml:` names (namespaces) are kept for attributes.
fn xml_name(name: &str, attribute: bool) -> String {
    let mut out: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':') { c } else { '_' }).collect();
    let lower = out.to_ascii_lowercase();
    let namespace_name = attribute && (lower == "xmlns" || lower.starts_with("xmlns:") || lower.starts_with("xml:"));
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.' || c == ':') || (lower.starts_with("xml") && !namespace_name) {
        out.insert(0, '_');
    }
    out
}

fn xml_escape(text: &str, in_attribute: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' if in_attribute => out += "&quot;",
            '\n' if in_attribute => out += "&#10;",
            '\t' if in_attribute => out += "&#9;",
            '\r' => out += "&#13;",
            other => out.push(other),
        }
    }
    out
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn is_attribute_key(key: &str) -> bool {
    key.len() > 1 && key.starts_with('@')
}

fn write_element(out: &mut String, name: &str, value: &Value, depth: usize) {
    let indent = "  ".repeat(depth);
    let name = xml_name(name, false);
    match value {
        Value::Array(items) => {
            for item in items {
                write_element(out, &name, item, depth);
            }
        }
        Value::Object(map) => {
            *out += &format!("{indent}<{name}");
            for (key, inner) in map.iter().filter(|(k, _)| is_attribute_key(k)) {
                *out += &format!(" {}=\"{}\"", xml_name(&key[1..], true), xml_escape(&scalar_text(inner), true));
            }
            let text = map.get("#text").map(scalar_text);
            let children: Vec<(&String, &Value)> = map.iter().filter(|(k, _)| !is_attribute_key(k) && *k != "#text").collect();
            if children.is_empty() {
                match text {
                    Some(text) if !text.is_empty() => *out += &format!(">{}</{name}>\n", xml_escape(&text, false)),
                    _ => *out += "/>\n",
                }
                return;
            }
            *out += ">\n";
            if let Some(text) = text {
                *out += &format!("{indent}  {}\n", xml_escape(&text, false));
            }
            for (key, inner) in children {
                write_element(out, key, inner, depth + 1);
            }
            *out += &format!("{indent}</{name}>\n");
        }
        Value::Null => *out += &format!("{indent}<{name}/>\n"),
        scalar => *out += &format!("{indent}<{name}>{}</{name}>\n", xml_escape(&scalar_text(scalar), false)),
    }
}

/// Empty elements are `null` in JSON, which TOML can't hold: they become empty text, and the note says so.
fn nulls_to_empty(value: &Value, found: &mut bool) -> Value {
    match value {
        Value::Null => {
            *found = true;
            Value::String(String::new())
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| nulls_to_empty(v, found)).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), nulls_to_empty(v, found))).collect()),
        other => other.clone(),
    }
}

fn join_notes(notes: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let all: Vec<String> = notes.into_iter().flatten().collect();
    (!all.is_empty()).then(|| all.join(" "))
}

pub fn xml_to_json_text(text: &str) -> Result<(String, Option<String>), String> {
    let (value, note) = read_xml(text)?;
    Ok((pretty_json(&value)?, note))
}
pub fn json_to_xml_text(text: &str) -> Result<(String, Option<String>), String> {
    Ok(write_xml(&read_json(text)?))
}
pub fn xml_to_yaml_text(text: &str) -> Result<(String, Option<String>), String> {
    let (value, note) = read_xml(text)?;
    Ok((write_yaml(&value)?, note))
}
pub fn yaml_to_xml_text(text: &str) -> Result<(String, Option<String>), String> {
    Ok(write_xml(&read_yaml(text)?))
}
pub fn xml_to_toml_text(text: &str) -> Result<(String, Option<String>), String> {
    let (value, note) = read_xml(text)?;
    let mut emptied = false;
    let value = nulls_to_empty(&value, &mut emptied);
    let said = emptied.then(|| crate::i18n::tr("TOML has no null, so empty elements became empty text.").to_string());
    Ok((write_toml(&value)?, join_notes([note, said])))
}
pub fn toml_to_xml_text(text: &str) -> Result<(String, Option<String>), String> {
    Ok(write_xml(&read_toml(text)?))
}

// ---------- URL encoding ----------

/// Percent-encodes the text's UTF-8 bytes, leaving the unreserved characters (letters, digits, `-` `.` `_` `~`). With
/// `form`, a space becomes `+`, as HTML forms send it.
pub fn url_encode(text: &str, form: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            b' ' if form => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Percent-decodes; with `form`, `+` is a space. What it decodes to must be UTF-8 text.
pub fn url_decode(text: &str, form: bool) -> Result<String, String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let pair = bytes.get(i + 1..i + 3).and_then(|p| std::str::from_utf8(p).ok()).and_then(|p| u8::from_str_radix(p, 16).ok());
                let Some(byte) = pair else {
                    let at = text[..i].chars().count() + 1;
                    return Err(crate::i18n::tf!("The % at character {at} isn't followed by two hexadecimal digits."));
                };
                out.push(byte);
                i += 3;
            }
            b'+' if form => {
                out.push(b' ');
                i += 1;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| crate::i18n::tr("It decodes, but to bytes that aren't UTF-8 text, so it can't be put in the document.").into())
}

// ---------- HTML entities ----------

/// The named entities known: the HTML 4 set for Latin-1, punctuation, symbols and Greek, which is what is met in
/// practice.
const ENTITIES: &[(&str, char)] = &[
    ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("nbsp", '\u{A0}'), ("iexcl", '¡'), ("cent", '¢'), ("pound", '£'), ("curren", '¤'),
    ("yen", '¥'), ("brvbar", '¦'), ("sect", '§'), ("uml", '¨'), ("copy", '©'), ("ordf", 'ª'), ("laquo", '«'), ("not", '¬'), ("shy", '\u{AD}'), ("reg", '®'),
    ("macr", '¯'), ("deg", '°'), ("plusmn", '±'), ("sup2", '²'), ("sup3", '³'), ("acute", '´'), ("micro", 'µ'), ("para", '¶'), ("middot", '·'), ("cedil", '¸'),
    ("sup1", '¹'), ("ordm", 'º'), ("raquo", '»'), ("frac14", '¼'), ("frac12", '½'), ("frac34", '¾'), ("iquest", '¿'), ("Agrave", 'À'), ("Aacute", 'Á'),
    ("Acirc", 'Â'), ("Atilde", 'Ã'), ("Auml", 'Ä'), ("Aring", 'Å'), ("AElig", 'Æ'), ("Ccedil", 'Ç'), ("Egrave", 'È'), ("Eacute", 'É'), ("Ecirc", 'Ê'),
    ("Euml", 'Ë'), ("Igrave", 'Ì'), ("Iacute", 'Í'), ("Icirc", 'Î'), ("Iuml", 'Ï'), ("ETH", 'Ð'), ("Ntilde", 'Ñ'), ("Ograve", 'Ò'), ("Oacute", 'Ó'),
    ("Ocirc", 'Ô'), ("Otilde", 'Õ'), ("Ouml", 'Ö'), ("times", '×'), ("Oslash", 'Ø'), ("Ugrave", 'Ù'), ("Uacute", 'Ú'), ("Ucirc", 'Û'), ("Uuml", 'Ü'),
    ("Yacute", 'Ý'), ("THORN", 'Þ'), ("szlig", 'ß'), ("agrave", 'à'), ("aacute", 'á'), ("acirc", 'â'), ("atilde", 'ã'), ("auml", 'ä'), ("aring", 'å'),
    ("aelig", 'æ'), ("ccedil", 'ç'), ("egrave", 'è'), ("eacute", 'é'), ("ecirc", 'ê'), ("euml", 'ë'), ("igrave", 'ì'), ("iacute", 'í'), ("icirc", 'î'),
    ("iuml", 'ï'), ("eth", 'ð'), ("ntilde", 'ñ'), ("ograve", 'ò'), ("oacute", 'ó'), ("ocirc", 'ô'), ("otilde", 'õ'), ("ouml", 'ö'), ("divide", '÷'),
    ("oslash", 'ø'), ("ugrave", 'ù'), ("uacute", 'ú'), ("ucirc", 'û'), ("uuml", 'ü'), ("yacute", 'ý'), ("thorn", 'þ'), ("yuml", 'ÿ'), ("OElig", 'Œ'),
    ("oelig", 'œ'), ("Scaron", 'Š'), ("scaron", 'š'), ("Yuml", 'Ÿ'), ("fnof", 'ƒ'), ("circ", 'ˆ'), ("tilde", '˜'), ("ensp", '\u{2002}'), ("emsp", '\u{2003}'),
    ("thinsp", '\u{2009}'), ("ndash", '–'), ("mdash", '—'), ("lsquo", '‘'), ("rsquo", '’'), ("sbquo", '‚'), ("ldquo", '“'), ("rdquo", '”'), ("bdquo", '„'),
    ("dagger", '†'), ("Dagger", '‡'), ("bull", '•'), ("hellip", '…'), ("permil", '‰'), ("prime", '′'), ("Prime", '″'), ("lsaquo", '‹'), ("rsaquo", '›'),
    ("euro", '€'), ("trade", '™'), ("larr", '←'), ("uarr", '↑'), ("rarr", '→'), ("darr", '↓'), ("harr", '↔'), ("rArr", '⇒'), ("hArr", '⇔'), ("forall", '∀'),
    ("part", '∂'), ("exist", '∃'), ("empty", '∅'), ("nabla", '∇'), ("isin", '∈'), ("notin", '∉'), ("sum", '∑'), ("minus", '−'), ("radic", '√'),
    ("infin", '∞'), ("and", '∧'), ("or", '∨'), ("cap", '∩'), ("cup", '∪'), ("int", '∫'), ("there4", '∴'), ("asymp", '≈'), ("ne", '≠'), ("equiv", '≡'),
    ("le", '≤'), ("ge", '≥'), ("sub", '⊂'), ("sup", '⊃'), ("loz", '◊'), ("spades", '♠'), ("clubs", '♣'), ("hearts", '♥'), ("diams", '♦'),
    ("Alpha", 'Α'), ("Beta", 'Β'), ("Gamma", 'Γ'), ("Delta", 'Δ'), ("Epsilon", 'Ε'), ("Zeta", 'Ζ'), ("Eta", 'Η'), ("Theta", 'Θ'), ("Iota", 'Ι'),
    ("Kappa", 'Κ'), ("Lambda", 'Λ'), ("Mu", 'Μ'), ("Nu", 'Ν'), ("Xi", 'Ξ'), ("Omicron", 'Ο'), ("Pi", 'Π'), ("Rho", 'Ρ'), ("Sigma", 'Σ'), ("Tau", 'Τ'),
    ("Upsilon", 'Υ'), ("Phi", 'Φ'), ("Chi", 'Χ'), ("Psi", 'Ψ'), ("Omega", 'Ω'), ("alpha", 'α'), ("beta", 'β'), ("gamma", 'γ'), ("delta", 'δ'),
    ("epsilon", 'ε'), ("zeta", 'ζ'), ("eta", 'η'), ("theta", 'θ'), ("iota", 'ι'), ("kappa", 'κ'), ("lambda", 'λ'), ("mu", 'μ'), ("nu", 'ν'), ("xi", 'ξ'),
    ("omicron", 'ο'), ("pi", 'π'), ("rho", 'ρ'), ("sigma", 'σ'), ("tau", 'τ'), ("upsilon", 'υ'), ("phi", 'φ'), ("chi", 'χ'), ("psi", 'ψ'), ("omega", 'ω'),
];

/// The text with `& < > " '` as entities. With `all`, every character past ASCII becomes its named entity where it
/// has one and a decimal reference where not.
pub fn html_encode(text: &str, all: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if all && !c.is_ascii() => match ENTITIES.iter().find(|(_, ch)| *ch == c) {
                Some((name, _)) => {
                    out.push('&');
                    out.push_str(name);
                    out.push(';');
                }
                None => out.push_str(&format!("&#{};", c as u32)),
            },
            c => out.push(c),
        }
    }
    out
}

/// Entities back to characters: named, decimal (`&#233;`) and hexadecimal (`&#xE9;`). What isn't an entity, or isn't
/// one that's known, stays as written.
pub fn html_decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest.find(';').filter(|end| *end <= 12).and_then(|end| {
            let name = &rest[1..end];
            let c = if let Some(number) = name.strip_prefix('#') {
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => number.parse().ok(),
                };
                code.and_then(char::from_u32)
            } else {
                ENTITIES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
            };
            c.map(|c| (c, end + 1))
        });
        match decoded {
            Some((c, used)) => {
                out.push(c);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_goes_to_yaml_and_back() {
        let json = r#"{"name":"x","n":[1,2.5,true],"o":{"k":"v"}}"#;
        let yaml = json_to_yaml_text(json).unwrap();
        assert!(yaml.starts_with("name: x\n"), "{yaml}");
        assert_eq!(read_yaml(&yaml).unwrap(), read_json(json).unwrap());
        let back = yaml_to_json_text(&yaml).unwrap();
        assert_eq!(read_json(&back).unwrap(), read_json(json).unwrap());
    }

    #[test]
    fn yaml_strings_that_look_like_other_things_stay_strings() {
        let value = serde_json::json!({"a": "true", "b": "123", "c": "", "d": "x: y"});
        assert_eq!(read_yaml(&write_yaml(&value).unwrap()).unwrap(), value);
    }

    #[test]
    fn json_goes_to_toml_and_back_with_tables_after_values() {
        let json = r#"{"t":{"a":1},"title":"x","list":[1,2],"arr":[{"p":1},{"p":2}]}"#;
        let toml = json_to_toml_text(json).unwrap();
        assert_eq!(read_toml(&toml).unwrap(), read_json(json).unwrap(), "{toml}");
        assert!(toml.find("title").unwrap() < toml.find("[t]").unwrap());
    }

    #[test]
    fn toml_without_null_or_a_table_is_said_plainly() {
        let e = json_to_toml_text(r#"{"a":{"b":null}}"#).unwrap_err();
        assert!(e.contains("no null") && e.contains("a.b"), "{e}");
        assert!(json_to_toml_text("[1,2]").unwrap_err().contains("table"));
        assert!(yaml_to_toml_text("- a\n- b").is_err());
    }

    #[test]
    fn toml_dates_become_text() {
        let json = toml_to_json_text("when = 1979-05-27T07:32:00Z\n").unwrap();
        assert!(json.contains("\"1979-05-27T07:32:00Z\""), "{json}");
    }

    #[test]
    fn yaml_to_toml_and_toml_to_yaml() {
        let toml = yaml_to_toml_text("a: 1\nb:\n  c: [x, y]\n").unwrap();
        assert_eq!(toml_to_yaml_text(&toml).unwrap(), "a: 1\nb:\n  c:\n    - x\n    - y\n");
    }

    #[test]
    fn keys_are_sorted_at_every_depth() {
        let sorted = json_sorted_text(r#"{"b":{"z":1,"a":2},"a":[{"y":1,"x":2}]}"#).unwrap();
        assert!(sorted.find("\"a\"").unwrap() < sorted.find("\"b\"").unwrap());
        assert!(sorted.find("\"x\"").unwrap() < sorted.find("\"y\"").unwrap());
        assert!(sorted.find("\"a\": 2").unwrap() < sorted.find("\"z\"").unwrap());
    }

    #[test]
    fn bad_input_is_a_message() {
        assert!(json_to_yaml_text("{").is_err());
        assert!(toml_to_json_text("= =").is_err());
        assert!(yaml_to_json_text("a: [").is_err());
    }

    #[test]
    fn url_encoding_both_ways() {
        assert_eq!(url_encode("a b&c=é/~", false), "a%20b%26c%3D%C3%A9%2F~");
        assert_eq!(url_encode("a b", true), "a+b");
        assert_eq!(url_decode("a%20b+c%C3%A9", false).unwrap(), "a b+cé");
        assert_eq!(url_decode("a%20b+c", true).unwrap(), "a b c");
        assert!(url_decode("100%", false).unwrap_err().contains("character 4"));
        assert!(url_decode("%FF", false).is_err());
    }

    #[test]
    fn html_entities_both_ways() {
        assert_eq!(html_encode("<a href=\"x\">Tom & 'Jerry'</a>", false), "&lt;a href=&quot;x&quot;&gt;Tom &amp; &#39;Jerry&#39;&lt;/a&gt;");
        assert_eq!(html_encode("é€😀", true), "&eacute;&euro;&#128512;");
        assert_eq!(html_decode("&lt;b&gt; &amp; &eacute;&#233;&#xE9; &#x1F600; &bogus; & &amp"), "<b> & ééé 😀 &bogus; & &amp");
    }

    fn xml_json(xml: &str) -> Value {
        read_xml(xml).unwrap().0
    }

    #[test]
    fn xml_follows_the_stated_convention() {
        let xml = "<library open=\"true\"><name>Central &amp; West</name><book id=\"1\">Dune</book><book id=\"2\">Emma</book><note/><code>007</code></library>";
        assert_eq!(
            xml_json(xml),
            serde_json::json!({"library": {"@open": true, "name": "Central & West", "book": [{"@id": 1, "#text": "Dune"}, {"@id": 2, "#text": "Emma"}], "note": null, "code": "007"}})
        );
    }

    #[test]
    fn xml_round_trips_to_the_same_tree() {
        let xml = "<a x=\"1\"><b>t</b><b k=\"v\">u<c/></b><d>1.50</d><e>false</e><f></f></a>";
        let (json, _) = read_xml(xml).unwrap();
        let (again, note) = write_xml(&json);
        assert!(note.is_none());
        assert_eq!(read_xml(&again).unwrap().0, json);
        // And through the text forms and YAML and TOML.
        let yaml = xml_to_yaml_text(xml).unwrap().0;
        assert_eq!(read_xml(&yaml_to_xml_text(&yaml).unwrap().0).unwrap().0, json);
    }

    #[test]
    fn an_array_of_one_comes_back_as_one_element() {
        let (xml, _) = json_to_xml_text(r#"{"a": {"b": [1]}}"#).unwrap();
        assert!(xml.contains("<b>1</b>"), "{xml}");
        assert_eq!(xml_json(&xml), serde_json::json!({"a": {"b": 1}}));
    }

    #[test]
    fn several_top_level_members_get_a_root_and_say_so() {
        let (xml, note) = json_to_xml_text(r#"{"a": 1, "b": 2}"#).unwrap();
        assert!(xml.contains("<root>\n  <a>1</a>\n  <b>2</b>\n</root>"), "{xml}");
        assert!(note.unwrap().contains("<root>"));
        let (xml, note) = json_to_xml_text("[1, 2]").unwrap();
        assert!(xml.contains("<root>\n  <item>1</item>\n  <item>2</item>\n</root>"));
        assert!(note.is_some());
        // One member that is an array can't be the root either.
        let (xml, note) = json_to_xml_text(r#"{"a": [1, 2]}"#).unwrap();
        assert!(xml.contains("<root>\n  <a>1</a>\n  <a>2</a>\n</root>"), "{xml}");
        assert!(note.is_some());
        // One plain member is the root and nothing is said.
        let (xml, note) = json_to_xml_text(r#"{"a": {"@x": 1}}"#).unwrap();
        assert!(xml.ends_with("<a x=\"1\"/>\n") && note.is_none(), "{xml}");
        assert!(json_to_xml_text("{").unwrap_err().starts_with("This isn't JSON"));
    }

    #[test]
    fn mixed_content_keeps_its_text_together() {
        let json = xml_json("<p id=\"1\">Hello <b>big</b> world <i>x</i>!</p>");
        assert_eq!(json, serde_json::json!({"p": {"@id": 1, "b": "big", "i": "x", "#text": "Hello world !"}}));
    }

    #[test]
    fn entities_and_cdata_are_read_and_written_back_escaped() {
        let json = xml_json("<!DOCTYPE a [<!ENTITY me \"Mx\">]><a t=\"&lt;&quot;&#65;\">&amp;&#x42; &me; <![CDATA[<raw> & text]]></a>");
        assert_eq!(json, serde_json::json!({"a": {"@t": "<\"A", "#text": "&B Mx <raw> & text"}}));
        let (xml, _) = write_xml(&json);
        assert!(xml.contains("t=\"&lt;&quot;A\"") && xml.contains("&amp;B Mx &lt;raw&gt; &amp; text"), "{xml}");
        assert_eq!(read_xml(&xml).unwrap().0, json);
    }

    #[test]
    fn empty_elements_are_null_and_come_back_empty() {
        assert_eq!(xml_json("<a><b/><c></c><d>  </d></a>"), serde_json::json!({"a": {"b": null, "c": null, "d": null}}));
        let (xml, _) = write_xml(&serde_json::json!({"a": {"b": null, "c": ""}}));
        assert!(xml.contains("<b/>") && xml.contains("<c></c>"), "{xml}");
    }

    #[test]
    fn namespaces_and_their_attributes_survive() {
        let xml = "<svg:svg xmlns:svg=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns=\"urn:d\"><svg:use xlink:href=\"#a\" xml:lang=\"en\"/><svg:use/></svg:svg>";
        let json = xml_json(xml);
        let svg = &json["svg:svg"];
        assert_eq!(svg["@xmlns:svg"], "http://www.w3.org/2000/svg");
        assert_eq!(svg["@xmlns"], "urn:d");
        assert_eq!(svg["svg:use"][0]["@xlink:href"], "#a");
        assert_eq!(svg["svg:use"][0]["@xml:lang"], "en");
        let (back, _) = write_xml(&json);
        assert!(back.contains("xmlns:svg=\"http://www.w3.org/2000/svg\""), "{back}");
        assert!(back.contains("xlink:href=\"#a\"") && back.contains("xml:lang=\"en\""), "{back}");
        assert_eq!(read_xml(&back).unwrap().0, json);
    }

    #[test]
    fn declaration_comments_and_instructions_are_dropped_and_said() {
        let (json, note) = read_xml("<?xml version=\"1.0\"?>\n<!-- c --><a><!-- d --><b>1</b><?pi x?></a>").unwrap();
        assert_eq!(json, serde_json::json!({"a": {"b": 1}}));
        let note = note.unwrap();
        assert!(note.contains("declaration") && note.contains("comments") && note.contains("instructions"), "{note}");
        assert!(read_xml("<a/>").unwrap().1.is_none());
        assert!(read_xml("<a>").unwrap_err().starts_with("This isn't XML"));
    }

    #[test]
    fn xml_to_toml_makes_empty_elements_text_and_says_so() {
        let (toml, note) = xml_to_toml_text("<a><b/><c>x</c></a>").unwrap();
        assert_eq!(read_toml(&toml).unwrap(), serde_json::json!({"a": {"b": "", "c": "x"}}));
        assert!(note.unwrap().contains("TOML has no null"));
        let (xml, _) = toml_to_xml_text("[a]\nb = 1\n").unwrap();
        assert!(xml.contains("<a>\n  <b>1</b>\n</a>"), "{xml}");
    }
}
