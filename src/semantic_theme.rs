//! What a theme says about semantic colours: VS Code's `semanticTokenColors` (a selector such as `variable.readonly`
//! or `*.deprecated`, with a colour and a style), which a language server's tokens are matched against. A theme that
//! says nothing keeps the defaults in `semantic.rs`, which look names up in the syntax colour scheme's scopes.

use eframe::egui::Color32;
use serde_json::{Map, Value};

/// How a theme wants the tokens that match one selector drawn. A field left `None` isn't the rule's to say.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rule {
    pub colour: Option<Color32>,
    pub italic: Option<bool>,
    pub bold: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
}

/// A selector: a kind of token (or `*` for any) and the modifiers it must have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selector {
    pub kind: String,
    pub modifiers: Vec<String>,
}

impl Selector {
    /// `type`, `type.modifier.modifier`, `*.modifier` or `*`; a `:language` ending is dropped, as one rule then
    /// covers every language.
    pub fn parse(text: &str) -> Option<Selector> {
        let text = text.split(':').next()?.trim();
        let mut parts = text.split('.');
        let kind = parts.next().filter(|k| !k.is_empty())?.to_string();
        let modifiers: Vec<String> = parts.map(str::to_string).collect();
        if modifiers.iter().any(String::is_empty) {
            return None;
        }
        Some(Selector { kind, modifiers })
    }

    /// How well this selector fits a token, if it does: an exact kind beats a broader one (`type` for a class), which
    /// beats `*`, and more modifiers beat fewer.
    fn score(&self, kind: &str, modifiers: &[&str]) -> Option<u32> {
        if !self.modifiers.iter().all(|m| modifiers.contains(&m.as_str())) {
            return None;
        }
        let fit = if self.kind == "*" {
            1
        } else if self.kind == kind {
            3
        } else if broader(kind).contains(&self.kind.as_str()) {
            2
        } else {
            return None;
        };
        Some(fit * 100 + self.modifiers.len() as u32)
    }
}

/// The kinds VS Code counts a kind as a case of, so a theme's `type` colours classes and its `function` methods.
fn broader(kind: &str) -> &'static [&'static str] {
    match kind {
        "class" | "enum" | "interface" | "struct" | "typeParameter" | "builtinType" => &["type"],
        "method" | "member" => &["function"],
        _ => &[],
    }
}

/// All a theme says, in the order it says it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SemanticRules {
    pub rules: Vec<(Selector, Rule)>,
    /// The theme's `semanticHighlighting`: `Some(false)` means it asks for the colours to be left alone.
    pub highlighting: Option<bool>,
}

impl SemanticRules {
    /// From a theme's `semanticTokenColors` and `semanticHighlighting`; colours that are see-through are laid over `back`.
    pub fn parse(colours: &Map<String, Value>, highlighting: Option<bool>, back: Color32) -> SemanticRules {
        let mut rules = Vec::new();
        for (key, value) in colours {
            let Some(selector) = Selector::parse(key) else { continue };
            let rule = parse_rule(value, back);
            if rule != Rule::default() {
                rules.push((selector, rule));
            }
        }
        SemanticRules { rules, highlighting }
    }

    /// What the rules that fit a token say, the best fit last so that it wins each thing it says. Nothing is said if
    /// the theme turned semantic highlighting off.
    pub fn resolve(&self, kind: &str, modifiers: &[&str]) -> Rule {
        if self.highlighting == Some(false) {
            return Rule::default();
        }
        let mut found: Vec<(u32, usize, &Rule)> = self.rules.iter().enumerate().filter_map(|(i, (s, r))| s.score(kind, modifiers).map(|score| (score, i, r))).collect();
        found.sort_by_key(|(score, i, _)| (*score, *i));
        let mut out = Rule::default();
        for (.., rule) in found {
            out.colour = rule.colour.or(out.colour);
            out.italic = rule.italic.or(out.italic);
            out.bold = rule.bold.or(out.bold);
            out.underline = rule.underline.or(out.underline);
            out.strike = rule.strike.or(out.strike);
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

/// One rule's value: a colour alone, or an object with `foreground`, `fontStyle` and the single styles.
fn parse_rule(value: &Value, back: Color32) -> Rule {
    let colour = |v: &Value| v.as_str().and_then(crate::vsix_theme::colour).map(|c| crate::vsix_theme::over(c, back));
    match value {
        Value::String(_) => Rule { colour: colour(value), ..Rule::default() },
        Value::Object(map) => {
            let mut rule = Rule { colour: map.get("foreground").and_then(colour), ..Rule::default() };
            if let Some(words) = map.get("fontStyle").and_then(Value::as_str) {
                // An empty fontStyle says "no styles at all".
                let has = |w: &str| words.split_whitespace().any(|x| x == w);
                rule.italic = Some(has("italic"));
                rule.bold = Some(has("bold"));
                rule.underline = Some(has("underline"));
                rule.strike = Some(has("strikethrough"));
            }
            for (key, slot) in [("italic", &mut rule.italic), ("bold", &mut rule.bold), ("underline", &mut rule.underline), ("strikethrough", &mut rule.strike)] {
                if let Some(on) = map.get(key).and_then(Value::as_bool) {
                    *slot = Some(on);
                }
            }
            rule
        }
        _ => Rule::default(),
    }
}

/// The scopes VS Code's fallback map gives a kind of token (with the modifiers that change it), as a syntax colour
/// scheme from TextMate or Sublime would name them; then the older, looser ones Limoniter has always tried.
pub fn fallback_scopes(kind: &str, modifiers: &[&str]) -> Vec<&'static str> {
    let has = |m: &str| modifiers.contains(&m);
    let mut out: Vec<&'static str> = Vec::new();
    match kind {
        "variable" if has("readonly") => out.extend(["variable.other.constant", "constant.other"]),
        "property" | "field" if has("readonly") => out.extend(["variable.other.constant.property", "variable.other.constant"]),
        "variable" if has("defaultLibrary") => out.push("support.variable"),
        "function" | "method" if has("defaultLibrary") => out.push("support.function"),
        "class" | "type" if has("defaultLibrary") => out.extend(["support.class", "support.type"]),
        _ => {}
    }
    out.extend(match kind {
        "namespace" | "module" => &["entity.name.namespace", "entity.name.module", "support.other.namespace"][..],
        "type" | "builtinType" => &["entity.name.type", "support.type", "entity.name.class", "support.class", "storage.type"],
        "class" | "selfTypeKeyword" => &["entity.name.type.class", "entity.name.type", "entity.name.class", "support.class", "support.type", "storage.type"],
        "enum" => &["entity.name.type.enum", "entity.name.type", "entity.name.class", "support.type", "storage.type"],
        "interface" => &["entity.name.type.interface", "entity.name.type", "entity.name.class", "support.type", "storage.type"],
        "struct" => &["entity.name.type.struct", "entity.name.type", "entity.name.class", "support.type", "storage.type"],
        "typeParameter" => &["entity.name.type.parameter", "entity.name.type", "entity.name.class", "support.type", "storage.type"],
        "function" => &["entity.name.function", "support.function", "meta.function-call"],
        "method" => &["entity.name.function.member", "entity.name.function", "support.function", "meta.function-call"],
        "macro" => &["entity.name.function.preprocessor", "entity.name.function.macro", "support.function.macro", "entity.name.macro", "entity.name.function"],
        "parameter" => &["variable.parameter"],
        "variable" => &["variable.other.readwrite", "entity.name.variable", "variable.other", "variable"],
        "property" | "field" => &["variable.other.property", "variable.other.member", "support.variable.property", "meta.property"],
        "enumMember" => &["variable.other.enummember", "constant.other.enum", "constant.other", "constant"],
        "event" => &["variable.other.event"],
        "decorator" | "attribute" => &["entity.name.decorator", "meta.annotation", "entity.name.function.decorator", "storage.type.annotation", "entity.name.function"],
        "label" => &["entity.name.label"],
        _ => &[],
    });
    out
}

/// A Tree-sitter capture name (`type`, `function.method`, `variable.parameter`…) as the kind and modifiers a theme's
/// rules would name, so a capture can take a theme's semantic colour too.
pub fn capture_as_token(capture: &str) -> (&'static str, &'static [&'static str]) {
    match capture.trim_start_matches('@') {
        "type" | "type.builtin" => ("type", &[]),
        "type.definition" => ("type", &["declaration"]),
        "function" | "function.call" => ("function", &[]),
        "function.method" | "function.method.call" | "method" => ("method", &[]),
        "function.builtin" => ("function", &["defaultLibrary"]),
        "function.macro" | "macro" => ("macro", &[]),
        "variable" => ("variable", &[]),
        "variable.parameter" | "parameter" => ("parameter", &[]),
        "variable.builtin" => ("variable", &["defaultLibrary"]),
        "property" | "field" | "variable.member" => ("property", &[]),
        "constant" => ("variable", &["readonly"]),
        "constant.builtin" => ("variable", &["readonly", "defaultLibrary"]),
        "module" | "namespace" => ("namespace", &[]),
        "attribute" | "decorator" => ("decorator", &[]),
        "label" => ("label", &[]),
        "keyword" => ("keyword", &[]),
        "string" => ("string", &[]),
        "number" | "number.float" => ("number", &[]),
        "string.regexp" | "string.regex" => ("regexp", &[]),
        "operator" => ("operator", &[]),
        "constructor" => ("class", &[]),
        _ => ("", &[]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rules(value: Value) -> SemanticRules {
        SemanticRules::parse(value.as_object().unwrap(), None, Color32::BLACK)
    }

    #[test]
    fn selectors_are_a_kind_and_modifiers() {
        assert_eq!(Selector::parse("variable.readonly"), Some(Selector { kind: "variable".into(), modifiers: vec!["readonly".into()] }));
        assert_eq!(Selector::parse("*.deprecated:rust").map(|s| s.kind), Some("*".into()));
        assert_eq!(Selector::parse("a..b"), None);
        assert_eq!(Selector::parse(""), None);
    }

    #[test]
    fn a_readonly_variable_and_a_deprecated_function_take_the_themes_say() {
        let theme = rules(json!({
            "variable": "#aaaaaa",
            "variable.readonly": "#ff0000",
            "function": { "foreground": "#00ff00" },
            "*.deprecated": { "strikethrough": true },
            "type": { "foreground": "#0000ff", "fontStyle": "italic bold" },
        }));
        let constant = theme.resolve("variable", &["readonly", "declaration"]);
        assert_eq!(constant.colour, Some(Color32::from_rgb(255, 0, 0)), "the more exact rule wins");
        assert_eq!(theme.resolve("variable", &[]).colour, Some(Color32::from_rgb(0xaa, 0xaa, 0xaa)));
        let old = theme.resolve("function", &["deprecated"]);
        assert_eq!(old.colour, Some(Color32::from_rgb(0, 255, 0)), "the colour from `function`, the strike from `*.deprecated`");
        assert_eq!(old.strike, Some(true));
        let class = theme.resolve("class", &[]);
        assert_eq!((class.colour, class.italic, class.bold, class.strike), (Some(Color32::from_rgb(0, 0, 255)), Some(true), Some(true), Some(false)), "`type` covers classes");
        assert_eq!(theme.resolve("keyword", &[]), Rule::default());
        assert_eq!(theme.resolve("method", &[]).colour, Some(Color32::from_rgb(0, 255, 0)), "`function` covers methods");
    }

    #[test]
    fn a_theme_can_turn_semantic_colours_off() {
        let off = SemanticRules::parse(json!({ "variable": "#ff0000" }).as_object().unwrap(), Some(false), Color32::BLACK);
        assert_eq!(off.resolve("variable", &[]), Rule::default());
    }

    #[test]
    fn see_through_colours_are_laid_over_the_background() {
        let theme = SemanticRules::parse(json!({ "variable": "#ffffff80" }).as_object().unwrap(), None, Color32::BLACK);
        assert_eq!(theme.resolve("variable", &[]).colour, Some(Color32::from_rgb(128, 128, 128)));
    }

    #[test]
    fn the_fallback_scopes_follow_vs_codes_map() {
        assert_eq!(fallback_scopes("variable", &["readonly"])[0], "variable.other.constant");
        assert_eq!(fallback_scopes("enumMember", &[])[0], "variable.other.enummember");
        assert!(fallback_scopes("keyword", &[]).is_empty());
        assert_eq!(capture_as_token("@function.method"), ("method", &[][..]));
    }
}
