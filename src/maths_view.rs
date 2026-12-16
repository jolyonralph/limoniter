//! Maths drawn in place: a small piece of TeX (the part that notes and READMEs use) laid out as boxes and drawn with
//! egui's text and lines. It is Limoniter's own, so there's no crate behind it.
//!
//! What it reads: letters and digits (letters in italic, digits upright), `\frac`, `^` and `_` (with braces),
//! `\sqrt` (and `\sqrt[n]`), `\sum`, `\prod` and `\int` with limits, Greek letters, the usual operators, relations and
//! arrows, `\left` and `\right` with brackets that grow, `\text{}`, `\mathbf{}` and the other faces, accents, spacing
//! commands and matrices (`pmatrix`, `bmatrix`, `vmatrix`, `cases`, `aligned`...). What it doesn't know is drawn as
//! its own source in red, and never dropped: an unknown command stays where it was, and a formula that can't be
//! read at all (a brace never closed) is drawn whole as source.
//!
//! The layout (`layout`) needs only a way to measure text, so it runs without a window and the tests look at the
//! boxes it makes. `cached` and `paint` are the window's side.

use crate::theme;
use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Stroke};
use std::collections::HashMap;
use std::sync::Arc;

/// How a piece of text is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    Italic,
    Upright,
    Bold,
    Mono,
}

/// One thing in a laid-out formula. `x` is from the formula's left, `y` from its top.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Text whose baseline is at `y`.
    Text { x: f32, y: f32, text: String, size: f32, face: Face, red: bool },
    /// A filled bar (a fraction's, a root's, an overline).
    Rule { x: f32, y: f32, w: f32, h: f32 },
    /// A line through points (a root's sign, a bracket that has grown).
    Line { points: Vec<(f32, f32)>, width: f32 },
}

/// A formula laid out.
#[derive(Clone, Debug)]
pub struct Formula {
    pub width: f32,
    pub height: f32,
    /// How far down the baseline is.
    pub baseline: f32,
    pub items: Vec<Item>,
    /// Whether anything in it was not understood (and is drawn red).
    #[allow(dead_code, reason = "the tests look at it")]
    pub has_unknown: bool,
}

// ---------------------------------------------------------------------------------------------------------------
// Reading

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Accent {
    Hat,
    Bar,
    Vec,
    Tilde,
    Dot,
    DoubleDot,
    Under,
}

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Atom { text: String, class: Class, face: Face },
    Group(Vec<Node>),
    Frac(Vec<Node>, Vec<Node>),
    Script { base: Box<Node>, sup: Option<Vec<Node>>, sub: Option<Vec<Node>> },
    Sqrt { index: Option<Vec<Node>>, body: Vec<Node> },
    /// A sum, product or integral (drawn large), or a named operator such as `lim` that takes limits.
    BigOp { symbol: String, limits: bool, large: bool },
    Delim { open: String, close: String, body: Vec<Node> },
    Font(Face, Vec<Node>),
    Text(String),
    Matrix { open: String, close: String, rows: Vec<Vec<Vec<Node>>>, aligned: bool },
    Accent(Accent, Vec<Node>),
    Space(f32),
    Unknown(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stop {
    End,
    Brace,
    Right,
    Amp,
    Row,
    EndEnv,
}

struct Parser {
    c: Vec<char>,
    i: usize,
}

fn atom(text: &str, class: Class, face: Face) -> Node {
    Node::Atom { text: text.to_string(), class, face }
}

/// A command that stands for a symbol: what's drawn, its class, and whether it's slanted.
fn symbol(name: &str) -> Option<(&'static str, Class, Face)> {
    use Class::*;
    let greek = [
        ("alpha", "α"), ("beta", "β"), ("gamma", "γ"), ("delta", "δ"), ("epsilon", "ε"), ("varepsilon", "ϵ"), ("zeta", "ζ"), ("eta", "η"), ("theta", "θ"), ("vartheta", "ϑ"), ("iota", "ι"), ("kappa", "κ"), ("lambda", "λ"), ("mu", "μ"), ("nu", "ν"), ("xi", "ξ"), ("pi", "π"), ("varpi", "ϖ"), ("rho", "ρ"), ("varrho", "ϱ"), ("sigma", "σ"), ("varsigma", "ς"), ("tau", "τ"), ("upsilon", "υ"), ("phi", "φ"), ("varphi", "ϕ"), ("chi", "χ"), ("psi", "ψ"), ("omega", "ω"),
    ];
    if let Some((_, glyph)) = greek.iter().find(|(n, _)| *n == name) {
        return Some((glyph, Ord, Face::Italic));
    }
    let capitals = [("Gamma", "Γ"), ("Delta", "Δ"), ("Theta", "Θ"), ("Lambda", "Λ"), ("Xi", "Ξ"), ("Pi", "Π"), ("Sigma", "Σ"), ("Upsilon", "Υ"), ("Phi", "Φ"), ("Psi", "Ψ"), ("Omega", "Ω")];
    if let Some((_, glyph)) = capitals.iter().find(|(n, _)| *n == name) {
        return Some((glyph, Ord, Face::Upright));
    }
    let others: &[(&str, &str, Class)] = &[
        ("cdot", "·", Bin), ("times", "×", Bin), ("pm", "±", Bin), ("mp", "∓", Bin), ("div", "÷", Bin), ("ast", "∗", Bin), ("star", "⋆", Bin), ("circ", "∘", Bin), ("bullet", "•", Bin), ("cup", "∪", Bin), ("cap", "∩", Bin), ("oplus", "⊕", Bin), ("otimes", "⊗", Bin), ("land", "∧", Bin), ("wedge", "∧", Bin), ("lor", "∨", Bin), ("vee", "∨", Bin), ("setminus", "∖", Bin),
        ("le", "≤", Rel), ("leq", "≤", Rel), ("ge", "≥", Rel), ("geq", "≥", Rel), ("ne", "≠", Rel), ("neq", "≠", Rel), ("approx", "≈", Rel), ("equiv", "≡", Rel), ("sim", "∼", Rel), ("simeq", "≃", Rel), ("cong", "≅", Rel), ("propto", "∝", Rel), ("in", "∈", Rel), ("notin", "∉", Rel), ("ni", "∋", Rel), ("subset", "⊂", Rel), ("subseteq", "⊆", Rel), ("supset", "⊃", Rel), ("supseteq", "⊇", Rel), ("ll", "≪", Rel), ("gg", "≫", Rel), ("perp", "⊥", Rel), ("parallel", "∥", Rel), ("mid", "∣", Rel),
        ("to", "→", Rel), ("rightarrow", "→", Rel), ("leftarrow", "←", Rel), ("gets", "←", Rel), ("leftrightarrow", "↔", Rel), ("Rightarrow", "⇒", Rel), ("Leftarrow", "⇐", Rel), ("Leftrightarrow", "⇔", Rel), ("iff", "⇔", Rel), ("implies", "⇒", Rel), ("mapsto", "↦", Rel), ("uparrow", "↑", Rel), ("downarrow", "↓", Rel),
        ("infty", "∞", Ord), ("partial", "∂", Ord), ("nabla", "∇", Ord), ("forall", "∀", Ord), ("exists", "∃", Ord), ("emptyset", "∅", Ord), ("varnothing", "∅", Ord), ("neg", "¬", Ord), ("lnot", "¬", Ord), ("hbar", "ℏ", Ord), ("ell", "ℓ", Ord), ("Re", "ℜ", Ord), ("Im", "ℑ", Ord), ("aleph", "ℵ", Ord), ("angle", "∠", Ord), ("prime", "′", Ord), ("degree", "°", Ord), ("ldots", "…", Ord), ("dots", "…", Ord), ("cdots", "⋯", Ord), ("vdots", "⋮", Ord), ("ddots", "⋱", Ord), ("triangle", "△", Ord), ("square", "□", Ord), ("top", "⊤", Ord), ("bot", "⊥", Ord),
        ("langle", "⟨", Open), ("rangle", "⟩", Close), ("lfloor", "⌊", Open), ("rfloor", "⌋", Close), ("lceil", "⌈", Open), ("rceil", "⌉", Close), ("lbrace", "{", Open), ("rbrace", "}", Close), ("{", "{", Open), ("}", "}", Close),
        ("|", "‖", Ord), ("Vert", "‖", Ord), ("vert", "|", Ord), ("%", "%", Ord), ("$", "$", Ord), ("#", "#", Ord), ("&", "&", Ord), ("_", "_", Ord),
    ];
    others.iter().find(|(n, _, _)| *n == name).map(|(_, glyph, class)| (*glyph, *class, Face::Upright))
}

/// Names that are written upright, and whether they take their limits below in display maths.
fn function(name: &str) -> Option<bool> {
    match name {
        "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan" | "sinh" | "cosh" | "tanh" | "coth" | "log" | "ln" | "lg" | "exp" | "dim" | "ker" | "deg" | "arg" | "hom" => Some(false),
        "lim" | "max" | "min" | "sup" | "inf" | "limsup" | "liminf" | "det" | "gcd" | "Pr" => Some(true),
        _ => None,
    }
}

fn blackboard(c: char) -> char {
    match c {
        'R' => 'ℝ',
        'N' => 'ℕ',
        'Z' => 'ℤ',
        'Q' => 'ℚ',
        'C' => 'ℂ',
        'P' => 'ℙ',
        'H' => 'ℍ',
        other => other,
    }
}

impl Parser {
    fn new(text: &str) -> Self {
        Self { c: text.chars().collect(), i: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    fn skip_space(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.i += 1;
        }
    }

    /// The name after a backslash: letters, or one other character.
    fn name(&mut self) -> String {
        let mut name = String::new();
        while let Some(c) = self.peek().filter(|c| c.is_ascii_alphabetic()) {
            name.push(c);
            self.i += 1;
        }
        if name.is_empty()
            && let Some(c) = self.peek()
        {
            name.push(c);
            self.i += 1;
        }
        name
    }

    /// Text between braces, as it is written (for `\text`), with the braces inside it kept in step.
    fn raw_group(&mut self) -> Result<String, ()> {
        self.skip_space();
        if self.peek() != Some('{') {
            return Err(());
        }
        self.i += 1;
        let mut depth = 1;
        let mut text = String::new();
        while let Some(c) = self.peek() {
            self.i += 1;
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(text);
                    }
                }
                _ => {}
            }
            text.push(c);
        }
        Err(())
    }

    /// One argument: a braced group, or one character or command.
    fn arg(&mut self) -> Result<Vec<Node>, ()> {
        self.skip_space();
        match self.peek() {
            None => Err(()),
            Some('{') => {
                self.i += 1;
                let (nodes, stop) = self.seq(false)?;
                if stop == Stop::Brace { Ok(nodes) } else { Err(()) }
            }
            Some('}') => Err(()),
            Some('\\') => {
                self.i += 1;
                let name = self.name();
                Ok(vec![self.command(&name, false)?])
            }
            Some(c) => {
                self.i += 1;
                Ok(vec![self.plain(c)])
            }
        }
    }

    fn plain(&mut self, c: char) -> Node {
        match c {
            'a'..='z' | 'A'..='Z' => atom(&c.to_string(), Class::Ord, Face::Italic),
            '0'..='9' => {
                let mut digits = c.to_string();
                while let Some(next) = self.peek() {
                    let more = next.is_ascii_digit() || (next == '.' && self.c.get(self.i + 1).is_some_and(char::is_ascii_digit));
                    if !more {
                        break;
                    }
                    digits.push(next);
                    self.i += 1;
                }
                atom(&digits, Class::Ord, Face::Upright)
            }
            '+' => atom("+", Class::Bin, Face::Upright),
            '-' => atom("−", Class::Bin, Face::Upright),
            '*' => atom("∗", Class::Bin, Face::Upright),
            '=' | '<' | '>' | ':' => atom(&c.to_string(), Class::Rel, Face::Upright),
            '(' | '[' => atom(&c.to_string(), Class::Open, Face::Upright),
            ')' | ']' => atom(&c.to_string(), Class::Close, Face::Upright),
            ',' | ';' => atom(&c.to_string(), Class::Punct, Face::Upright),
            '~' => Node::Space(0.28),
            other => atom(&other.to_string(), Class::Ord, Face::Upright),
        }
    }

    /// A delimiter after `\left` or `\right`: its glyph, or nothing for a dot.
    fn delimiter(&mut self) -> Result<String, ()> {
        self.skip_space();
        let c = self.peek().ok_or(())?;
        self.i += 1;
        if c == '\\' {
            let name = self.name();
            return match name.as_str() {
                "langle" => Ok("⟨".into()),
                "rangle" => Ok("⟩".into()),
                "lfloor" => Ok("⌊".into()),
                "rfloor" => Ok("⌋".into()),
                "lceil" => Ok("⌈".into()),
                "rceil" => Ok("⌉".into()),
                "{" | "lbrace" => Ok("{".into()),
                "}" | "rbrace" => Ok("}".into()),
                "|" | "Vert" => Ok("‖".into()),
                "vert" => Ok("|".into()),
                _ => Err(()),
            };
        }
        match c {
            '(' | ')' | '[' | ']' | '|' | '/' => Ok(c.to_string()),
            '.' => Ok(String::new()),
            _ => Err(()),
        }
    }

    /// Things after a node that make it a script's base: `^`, `_` and `'`.
    fn scripts(&mut self, base: Node) -> Result<Node, ()> {
        let (mut sup, mut sub): (Option<Vec<Node>>, Option<Vec<Node>>) = (None, None);
        loop {
            self.skip_space();
            match self.peek() {
                Some('^') => {
                    self.i += 1;
                    let arg = self.arg()?;
                    sup.get_or_insert_with(Vec::new).extend(arg);
                }
                Some('_') => {
                    self.i += 1;
                    sub = Some(self.arg()?);
                }
                Some('\'') => {
                    self.i += 1;
                    sup.get_or_insert_with(Vec::new).push(atom("′", Class::Ord, Face::Upright));
                }
                _ => break,
            }
        }
        if sup.is_none() && sub.is_none() {
            return Ok(base);
        }
        Ok(Node::Script { base: Box::new(base), sup, sub })
    }

    /// Nodes up to something that ends them. `matrix` says whether `&` and `\\` are a table's.
    fn seq(&mut self, matrix: bool) -> Result<(Vec<Node>, Stop), ()> {
        let mut nodes = Vec::new();
        loop {
            self.skip_space();
            let Some(c) = self.peek() else { return Ok((nodes, Stop::End)) };
            let node = match c {
                '}' => {
                    self.i += 1;
                    return Ok((nodes, Stop::Brace));
                }
                '&' => {
                    self.i += 1;
                    if matrix {
                        return Ok((nodes, Stop::Amp));
                    }
                    Node::Unknown("&".into())
                }
                '{' => {
                    self.i += 1;
                    let (inner, stop) = self.seq(false)?;
                    if stop != Stop::Brace {
                        return Err(());
                    }
                    Node::Group(inner)
                }
                '^' | '_' | '\'' => Node::Group(Vec::new()),
                '\\' => {
                    self.i += 1;
                    let name = self.name();
                    match name.as_str() {
                        "right" => return Ok((nodes, Stop::Right)),
                        "\\" if matrix => return Ok((nodes, Stop::Row)),
                        "end" if matrix => return Ok((nodes, Stop::EndEnv)),
                        _ => self.command(&name, matrix)?,
                    }
                }
                other => {
                    self.i += 1;
                    self.plain(other)
                }
            };
            let node = self.scripts(node)?;
            nodes.push(node);
        }
    }

    fn command(&mut self, name: &str, _matrix: bool) -> Result<Node, ()> {
        if let Some((glyph, class, face)) = symbol(name) {
            return Ok(atom(glyph, class, face));
        }
        if let Some(limits) = function(name) {
            return Ok(if limits { Node::BigOp { symbol: name.to_string(), limits: true, large: false } } else { atom(name, Class::Op, Face::Upright) });
        }
        Ok(match name {
            "frac" | "dfrac" | "tfrac" => {
                let (a, b) = (self.arg()?, self.arg()?);
                Node::Frac(a, b)
            }
            "binom" => {
                let (a, b) = (self.arg()?, self.arg()?);
                Node::Matrix { open: "(".into(), close: ")".into(), rows: vec![vec![a], vec![b]], aligned: false }
            }
            "sqrt" => {
                self.skip_space();
                let index = if self.peek() == Some('[') {
                    self.i += 1;
                    let start = self.i;
                    while self.peek().is_some_and(|c| c != ']') {
                        self.i += 1;
                    }
                    let text: String = self.c[start..self.i].iter().collect();
                    self.i += 1;
                    Some(Parser::new(&text).seq(false)?.0)
                } else {
                    None
                };
                Node::Sqrt { index, body: self.arg()? }
            }
            "sum" | "prod" | "coprod" | "bigcup" | "bigcap" | "bigoplus" | "bigotimes" => {
                let glyph = match name {
                    "sum" => "∑",
                    "prod" => "∏",
                    "coprod" => "∐",
                    "bigcup" => "⋃",
                    "bigcap" => "⋂",
                    "bigoplus" => "⨁",
                    _ => "⨂",
                };
                Node::BigOp { symbol: glyph.into(), limits: true, large: true }
            }
            "int" | "iint" | "oint" => Node::BigOp { symbol: (match name { "int" => "∫", "iint" => "∬", _ => "∮" }).into(), limits: false, large: true },
            "left" => {
                let open = self.delimiter()?;
                let (body, stop) = self.seq(false)?;
                if stop != Stop::Right {
                    return Err(());
                }
                let close = self.delimiter()?;
                Node::Delim { open, close, body }
            }
            "text" | "mbox" | "textrm" | "textnormal" => Node::Text(self.raw_group()?),
            "textit" => Node::Font(Face::Italic, vec![Node::Text(self.raw_group()?)]),
            "textbf" => Node::Font(Face::Bold, vec![Node::Text(self.raw_group()?)]),
            "mathbf" | "boldsymbol" | "bm" => Node::Font(Face::Bold, self.arg()?),
            "mathrm" | "operatorname" | "mathsf" => Node::Font(Face::Upright, self.arg()?),
            "mathit" | "mathcal" | "mathscr" | "mathfrak" => Node::Font(Face::Italic, self.arg()?),
            "mathtt" => Node::Font(Face::Mono, self.arg()?),
            "mathbb" => {
                let mut inner = self.arg()?;
                fn blacken(nodes: &mut [Node]) {
                    for node in nodes {
                        match node {
                            Node::Atom { text, face, .. } => {
                                *text = text.chars().map(blackboard).collect();
                                *face = Face::Upright;
                            }
                            Node::Group(inner) => blacken(inner),
                            _ => {}
                        }
                    }
                }
                blacken(&mut inner);
                Node::Group(inner)
            }
            "hat" | "widehat" => Node::Accent(Accent::Hat, self.arg()?),
            "bar" | "overline" => Node::Accent(Accent::Bar, self.arg()?),
            "vec" | "overrightarrow" => Node::Accent(Accent::Vec, self.arg()?),
            "tilde" | "widetilde" => Node::Accent(Accent::Tilde, self.arg()?),
            "dot" => Node::Accent(Accent::Dot, self.arg()?),
            "ddot" => Node::Accent(Accent::DoubleDot, self.arg()?),
            "underline" => Node::Accent(Accent::Under, self.arg()?),
            "," => Node::Space(0.17),
            ":" | ">" => Node::Space(0.22),
            ";" | " " => Node::Space(0.28),
            "!" => Node::Space(-0.17),
            "quad" => Node::Space(1.0),
            "qquad" => Node::Space(2.0),
            "displaystyle" | "textstyle" | "scriptstyle" | "limits" | "nolimits" | "big" | "Big" | "bigg" | "Bigg" => Node::Space(0.0),
            "begin" => return self.environment(),
            other => Node::Unknown(format!("\\{other}")),
        })
    }

    fn environment(&mut self) -> Result<Node, ()> {
        let name = self.raw_group()?;
        let base = name.trim_end_matches('*');
        let (open, close, aligned) = match base {
            "matrix" | "array" | "smallmatrix" => ("", "", false),
            "pmatrix" => ("(", ")", false),
            "bmatrix" => ("[", "]", false),
            "Bmatrix" => ("{", "}", false),
            "vmatrix" => ("|", "|", false),
            "Vmatrix" => ("‖", "‖", false),
            "cases" => ("{", "", true),
            "aligned" | "align" | "split" | "gathered" | "gather" | "eqnarray" => ("", "", true),
            _ => return Ok(Node::Unknown(format!("\\begin{{{name}}}"))),
        };
        if base == "array" {
            // The column layout after `\begin{array}` is read and ignored.
            let _ = self.raw_group();
        }
        let mut rows: Vec<Vec<Vec<Node>>> = vec![vec![]];
        loop {
            let (cell, stop) = self.seq(true)?;
            rows.last_mut().ok_or(())?.push(cell);
            match stop {
                Stop::Amp => {}
                Stop::Row => rows.push(vec![]),
                Stop::EndEnv => {
                    let closing = self.raw_group()?;
                    if closing != name {
                        return Err(());
                    }
                    break;
                }
                _ => return Err(()),
            }
        }
        // A row with nothing in it, left by a closing `\\`, isn't a row.
        if rows.last().is_some_and(|row| row.iter().all(Vec::is_empty)) && rows.len() > 1 {
            rows.pop();
        }
        Ok(Node::Matrix { open: open.into(), close: close.into(), rows, aligned })
    }
}

fn parse(src: &str) -> Result<Vec<Node>, ()> {
    let mut parser = Parser::new(src);
    let (nodes, stop) = parser.seq(false)?;
    if stop == Stop::End { Ok(nodes) } else { Err(()) }
}

// ---------------------------------------------------------------------------------------------------------------
// Laying out

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Style {
    Display,
    Text,
    Script,
    ScriptScript,
}

impl Style {
    fn scale(self) -> f32 {
        match self {
            Style::Display | Style::Text => 1.0,
            Style::Script => 0.7,
            Style::ScriptScript => 0.5,
        }
    }

    fn script(self) -> Style {
        match self {
            Style::Display | Style::Text => Style::Script,
            _ => Style::ScriptScript,
        }
    }

    fn fraction(self) -> Style {
        match self {
            Style::Display => Style::Text,
            Style::Text => Style::Script,
            _ => Style::ScriptScript,
        }
    }

    fn spaced(self) -> bool {
        matches!(self, Style::Display | Style::Text)
    }
}

/// A box of things: its width, how far it reaches above and below its baseline, and what's in it, placed from the
/// baseline (y down).
#[derive(Clone, Debug, Default)]
struct Boxed {
    w: f32,
    asc: f32,
    desc: f32,
    items: Vec<Item>,
    unknown: bool,
}

impl Boxed {
    fn put(&mut self, other: Boxed, dx: f32, dy: f32) {
        self.unknown |= other.unknown;
        for item in other.items {
            self.items.push(match item {
                Item::Text { x, y, text, size, face, red } => Item::Text { x: x + dx, y: y + dy, text, size, face, red },
                Item::Rule { x, y, w, h } => Item::Rule { x: x + dx, y: y + dy, w, h },
                Item::Line { points, width } => Item::Line { points: points.into_iter().map(|(x, y)| (x + dx, y + dy)).collect(), width },
            });
        }
    }
}

type Measure<'a> = &'a dyn Fn(&str, f32, Face) -> f32;

struct Lay<'a> {
    base: f32,
    measure: Measure<'a>,
}

/// How much room goes between two things next to each other, in the size of the text.
fn gap(before: Class, after: Class) -> f32 {
    use Class::*;
    const THIN: f32 = 0.17;
    const MEDIUM: f32 = 0.22;
    const THICK: f32 = 0.28;
    match (before, after) {
        (Open, _) | (_, Close) | (_, Punct) => 0.0,
        (Punct, _) => THIN,
        (Rel, Rel) => 0.0,
        (Rel, _) | (_, Rel) => THICK,
        (Bin, _) | (_, Bin) => MEDIUM,
        (Op, Ord | Op | Open) | (Ord | Close, Op) => THIN,
        _ => 0.0,
    }
}

/// How far a text's letters reach above and below the baseline, in units of its size.
fn reach(text: &str) -> (f32, f32) {
    let (mut asc, mut desc) = (0.0_f32, 0.0_f32);
    for c in text.chars() {
        let (a, d) = match c {
            'a' | 'c' | 'e' | 'm' | 'n' | 'o' | 'r' | 's' | 'u' | 'v' | 'w' | 'x' | 'z' => (0.5, 0.0),
            'g' | 'p' | 'q' | 'y' => (0.5, 0.22),
            'j' => (0.7, 0.22),
            '+' | '−' | '=' | '<' | '>' | '±' | '∓' | '×' | '·' | '∗' | '∘' | '•' | '≤' | '≥' | '≠' | '≈' | '≡' | '→' | '←' | '↔' | '⇒' | '⇐' | '⇔' | '↦' | '∼' | '≃' | '∈' | '∉' | '∋' | '⊂' | '⊆' | '⊃' | '⊇' | '∪' | '∩' | '⋯' | '…' | '÷' | ':' => (0.6, 0.0),
            ',' | ';' => (0.1, 0.18),
            '(' | ')' | '[' | ']' | '{' | '}' | '|' | '‖' | '⟨' | '⟩' | '⌊' | '⌋' | '⌈' | '⌉' | '/' => (0.75, 0.25),
            _ => (0.72, 0.0),
        };
        asc = asc.max(a);
        desc = desc.max(d);
    }
    (asc, desc)
}

const AXIS: f32 = 0.25;

impl Lay<'_> {
    fn size(&self, style: Style) -> f32 {
        self.base * style.scale()
    }

    fn text_box(&self, text: &str, size: f32, face: Face, red: bool) -> Boxed {
        let (asc, desc) = reach(text);
        Boxed { w: (self.measure)(text, size, face), asc: asc * size, desc: desc * size, items: vec![Item::Text { x: 0.0, y: 0.0, text: text.to_string(), size, face, red }], unknown: red }
    }

    fn seq(&self, nodes: &[Node], style: Style, face: Option<Face>) -> Boxed {
        let size = self.size(style);
        let mut parts: Vec<(Boxed, Class)> = nodes.iter().map(|node| self.node(node, style, face)).collect();
        // A sign with nothing before it, or after another sign, or with nothing after it, is a plain mark rather than an
        // operator between two things.
        for number in 0..parts.len() {
            if parts[number].1 == Class::Bin && (number == 0 || matches!(parts[number - 1].1, Class::Bin | Class::Rel | Class::Open | Class::Punct | Class::Op)) {
                parts[number].1 = Class::Ord;
            }
        }
        for number in 0..parts.len() {
            if parts[number].1 == Class::Bin && (number + 1 == parts.len() || matches!(parts[number + 1].1, Class::Rel | Class::Close | Class::Punct)) {
                parts[number].1 = Class::Ord;
            }
        }
        let mut out = Boxed::default();
        let mut previous: Option<Class> = None;
        for (part, class) in parts {
            // Space itself has nothing in it, and doesn't change what the next thing is next to.
            let spacer = part.items.is_empty();
            if !spacer {
                if let Some(before) = previous.filter(|_| style.spaced()) {
                    out.w += gap(before, class) * size;
                }
                previous = Some(class);
            }
            out.asc = out.asc.max(part.asc);
            out.desc = out.desc.max(part.desc);
            let width = part.w;
            out.put(part, out.w, 0.0);
            out.w += width;
        }
        out
    }

    fn node(&self, node: &Node, style: Style, face: Option<Face>) -> (Boxed, Class) {
        let size = self.size(style);
        match node {
            Node::Atom { text, class, face: own } => (self.text_box(text, size, face.unwrap_or(*own), false), *class),
            Node::Group(inner) => (self.seq(inner, style, face), Class::Ord),
            Node::Font(own, inner) => (self.seq(inner, style, Some(*own)), Class::Ord),
            Node::Text(text) => (self.text_box(text, size, face.unwrap_or(Face::Upright), false), Class::Ord),
            Node::Unknown(text) => (self.text_box(text, size, Face::Mono, true), Class::Ord),
            Node::Space(amount) => (Boxed { w: amount * size, ..Boxed::default() }, Class::Ord),
            Node::Frac(top, bottom) => (self.fraction(top, bottom, style, face), Class::Ord),
            Node::Sqrt { index, body } => (self.root(index.as_deref(), body, style, face), Class::Ord),
            Node::BigOp { .. } => (self.big_op(node, style, None, None, face), Class::Op),
            Node::Script { base, sup, sub } => {
                let class = match &**base {
                    Node::BigOp { .. } => Class::Op,
                    Node::Atom { class, .. } if *class != Class::Bin => *class,
                    _ => Class::Ord,
                };
                let boxed = match &**base {
                    Node::BigOp { .. } => self.big_op(base, style, sup.as_deref(), sub.as_deref(), face),
                    _ => {
                        let (inner, _) = self.node(base, style, face);
                        self.attach(inner, sup.as_deref(), sub.as_deref(), style, face)
                    }
                };
                (boxed, class)
            }
            Node::Delim { open, close, body } => {
                let inner = self.seq(body, style, face);
                (self.delimited(inner, open, close, style), Class::Ord)
            }
            Node::Matrix { open, close, rows, aligned } => {
                let table = self.table(rows, *aligned, style, face);
                (self.delimited(table, open, close, style), Class::Ord)
            }
            Node::Accent(kind, body) => (self.accent(*kind, body, style, face), Class::Ord),
        }
    }

    fn fraction(&self, top: &[Node], bottom: &[Node], style: Style, face: Option<Face>) -> Boxed {
        let size = self.size(style);
        let part = style.fraction();
        let (numerator, denominator) = (self.seq(top, part, face), self.seq(bottom, part, face));
        let bar = (0.06 * size).max(1.0);
        let space = 0.16 * size;
        let pad = 0.1 * size;
        let axis = AXIS * size;
        let width = numerator.w.max(denominator.w) + 2.0 * pad;
        let bar_top = -axis - bar / 2.0;
        let top_base = bar_top - space - numerator.desc;
        let bottom_base = bar_top + bar + space + denominator.asc;
        let mut out = Boxed { w: width, asc: -top_base + numerator.asc, desc: bottom_base + denominator.desc, ..Boxed::default() };
        out.put(numerator.clone(), (width - numerator.w) / 2.0, top_base);
        out.put(denominator.clone(), (width - denominator.w) / 2.0, bottom_base);
        out.items.push(Item::Rule { x: 0.0, y: bar_top, w: width, h: bar });
        out
    }

    fn root(&self, index: Option<&[Node]>, body: &[Node], style: Style, face: Option<Face>) -> Boxed {
        let size = self.size(style);
        let inner = self.seq(body, style, face);
        let thick = (0.06 * size).max(1.0);
        let space = 0.14 * size;
        let top = -(inner.asc.max(0.5 * size) + space + thick);
        let bottom = inner.desc;
        let height = bottom - top;
        let sign = 0.6 * size;
        let index_box = index.map(|nodes| self.seq(nodes, Style::ScriptScript, face));
        let lead = index_box.as_ref().map_or(0.0, |boxed| (boxed.w - 0.2 * size).max(0.0));
        let points = vec![
            (lead, top + height * 0.58),
            (lead + 0.12 * size, top + height * 0.52),
            (lead + 0.3 * size, bottom),
            (lead + sign, top + thick / 2.0),
            (lead + sign + inner.w + 0.1 * size, top + thick / 2.0),
        ];
        let mut out = Boxed { w: lead + sign + inner.w + 0.12 * size, asc: -top, desc: bottom, ..Boxed::default() };
        out.items.push(Item::Line { points, width: thick });
        out.put(inner, lead + sign + 0.02 * size, 0.0);
        if let Some(boxed) = index_box {
            out.put(boxed, 0.0, top + height * 0.4);
        }
        out
    }

    /// A sum, product or integral, or a named operator, with limits above and below it (display maths) or beside it.
    fn big_op(&self, node: &Node, style: Style, sup: Option<&[Node]>, sub: Option<&[Node]>, face: Option<Face>) -> Boxed {
        let Node::BigOp { symbol, limits, large } = node else { return Boxed::default() };
        let size = self.size(style);
        let glyph = if *large {
            let grown = if style == Style::Display { if symbol == "∫" || symbol == "∮" || symbol == "∬" { 1.7 } else { 1.45 } } else { 1.1 };
            let glyph_size = size * grown;
            // Centred on the axis, as the glyph's own middle is about a third of its size above its baseline.
            let height = 0.95 * glyph_size;
            let axis = AXIS * size;
            let mut boxed = Boxed { w: (self.measure)(symbol, glyph_size, Face::Upright), asc: height / 2.0 + axis, desc: height / 2.0 - axis, ..Boxed::default() };
            boxed.items.push(Item::Text { x: 0.0, y: -axis + 0.34 * glyph_size, text: symbol.clone(), size: glyph_size, face: Face::Upright, red: false });
            boxed
        } else {
            self.text_box(symbol, size, face.unwrap_or(Face::Upright), false)
        };
        if sup.is_none() && sub.is_none() {
            return glyph;
        }
        if *limits && style == Style::Display {
            let script = Style::ScriptScript;
            let _ = script;
            let above = sup.map(|nodes| self.seq(nodes, Style::Script, face));
            let below = sub.map(|nodes| self.seq(nodes, Style::Script, face));
            let space = 0.12 * size;
            let width = glyph.w.max(above.as_ref().map_or(0.0, |b| b.w)).max(below.as_ref().map_or(0.0, |b| b.w));
            let mut out = Boxed { w: width, asc: glyph.asc, desc: glyph.desc, ..Boxed::default() };
            if let Some(boxed) = above {
                let base = -(glyph.asc + space + boxed.desc);
                out.asc = -base + boxed.asc;
                let x = (width - boxed.w) / 2.0;
                out.put(boxed, x, base);
            }
            if let Some(boxed) = below {
                let base = glyph.desc + space + boxed.asc;
                out.desc = base + boxed.desc;
                let x = (width - boxed.w) / 2.0;
                out.put(boxed, x, base);
            }
            let x = (width - glyph.w) / 2.0;
            out.put(glyph, x, 0.0);
            return out;
        }
        self.attach(glyph, sup, sub, style, face)
    }

    /// Puts a raised and a lowered box beside a base.
    fn attach(&self, base: Boxed, sup: Option<&[Node]>, sub: Option<&[Node]>, style: Style, face: Option<Face>) -> Boxed {
        let size = self.size(style);
        let script = style.script();
        let above = sup.map(|nodes| self.seq(nodes, script, face));
        let below = sub.map(|nodes| self.seq(nodes, script, face));
        let mut raise = (0.4 * size).max(base.asc - 0.3 * size);
        let mut drop = (0.2 * size).max(base.desc + 0.1 * size);
        if let (Some(up), Some(down)) = (&above, &below) {
            // They're kept clear of each other.
            let wanted = 0.15 * size;
            let room = (drop - down.asc) - (-raise + up.desc);
            if room < wanted {
                drop += wanted - room;
            }
        }
        let x = base.w + 0.04 * size;
        let mut out = Boxed { w: x, asc: base.asc, desc: base.desc, ..Boxed::default() };
        let mut width = 0.0_f32;
        if let Some(boxed) = &above {
            raise = raise.max(0.0);
            out.asc = out.asc.max(raise + boxed.asc);
            width = width.max(boxed.w);
        }
        if let Some(boxed) = &below {
            out.desc = out.desc.max(drop + boxed.desc);
            width = width.max(boxed.w);
        }
        out.put(base, 0.0, 0.0);
        if let Some(boxed) = above {
            out.put(boxed, x, -raise);
        }
        if let Some(boxed) = below {
            out.put(boxed, x, drop);
        }
        out.w = x + width + 0.05 * size;
        out
    }

    /// Brackets round a box, as tall as the box needs.
    fn delimited(&self, inner: Boxed, open: &str, close: &str, style: Style) -> Boxed {
        if open.is_empty() && close.is_empty() {
            return inner;
        }
        let size = self.size(style);
        let axis = AXIS * size;
        let half = (inner.asc - axis).max(inner.desc + axis).max(0.5 * size);
        let left = self.bracket(open, half, size, false);
        let right = self.bracket(close, half, size, true);
        let mut out = Boxed { w: left.w + inner.w + right.w, asc: inner.asc.max(left.asc), desc: inner.desc.max(left.desc), ..Boxed::default() };
        let (lw, iw) = (left.w, inner.w);
        out.put(left, 0.0, 0.0);
        out.put(inner, lw, 0.0);
        out.put(right, lw + iw, 0.0);
        out
    }

    /// One bracket for a box whose half-height round the axis is `half`.
    fn bracket(&self, glyph: &str, half: f32, size: f32, closing: bool) -> Boxed {
        if glyph.is_empty() {
            return Boxed::default();
        }
        let axis = AXIS * size;
        let (top, bottom) = (-axis - half, -axis + half);
        let height = bottom - top;
        if height <= 1.3 * size {
            return self.text_box(glyph, size, Face::Upright, false);
        }
        let width = match glyph {
            "|" => 0.25 * size,
            "‖" => 0.4 * size,
            _ => 0.42 * size,
        };
        let stroke = (0.07 * size).max(1.0);
        let mid = (top + bottom) / 2.0;
        let flip = |points: Vec<(f32, f32)>| -> Vec<(f32, f32)> { points.into_iter().map(|(x, y)| (if closing { width - x } else { x }, y)).collect() };
        let mut lines: Vec<Vec<(f32, f32)>> = Vec::new();
        match glyph {
            "(" | ")" => {
                let points = (0..=10)
                    .map(|n| {
                        let t = n as f32 / 10.0;
                        let bend = (2.0 * t - 1.0).powi(2);
                        (width * (0.15 + 0.7 * bend), top + height * t)
                    })
                    .collect();
                lines.push(flip(points));
            }
            "[" | "]" => lines.push(flip(vec![(width * 0.8, top), (width * 0.25, top), (width * 0.25, bottom), (width * 0.8, bottom)])),
            "{" | "}" => lines.push(flip(vec![(width * 0.85, top), (width * 0.55, top + height * 0.05), (width * 0.55, mid - height * 0.07), (width * 0.15, mid), (width * 0.55, mid + height * 0.07), (width * 0.55, bottom - height * 0.05), (width * 0.85, bottom)])),
            "|" => lines.push(vec![(width * 0.5, top), (width * 0.5, bottom)]),
            "‖" => {
                lines.push(vec![(width * 0.3, top), (width * 0.3, bottom)]);
                lines.push(vec![(width * 0.7, top), (width * 0.7, bottom)]);
            }
            "⟨" | "⟩" => lines.push(flip(vec![(width * 0.8, top), (width * 0.2, mid), (width * 0.8, bottom)])),
            "⌊" | "⌋" => lines.push(flip(vec![(width * 0.25, top), (width * 0.25, bottom), (width * 0.8, bottom)])),
            "⌈" | "⌉" => lines.push(flip(vec![(width * 0.25, bottom), (width * 0.25, top), (width * 0.8, top)])),
            _ => lines.push(vec![(width * 0.5, top), (width * 0.5, bottom)]),
        }
        Boxed { w: width, asc: -top, desc: bottom, items: lines.into_iter().map(|points| Item::Line { points, width: stroke }).collect(), unknown: false }
    }

    fn table(&self, rows: &[Vec<Vec<Node>>], aligned: bool, style: Style, face: Option<Face>) -> Boxed {
        let size = self.size(style);
        let inner_style = if style == Style::Display { Style::Text } else { style };
        let cells: Vec<Vec<Boxed>> = rows.iter().map(|row| row.iter().map(|cell| self.seq(cell, inner_style, face)).collect()).collect();
        let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
        let mut widths = vec![0.0_f32; columns];
        for row in &cells {
            for (width, cell) in widths.iter_mut().zip(row) {
                *width = width.max(cell.w);
            }
        }
        let column_gap = if aligned { 0.0 } else { 1.0 * size };
        let row_gap = 0.3 * size;
        let heights: Vec<(f32, f32)> = cells.iter().map(|row| (row.iter().map(|c| c.asc).fold(0.7 * size, f32::max), row.iter().map(|c| c.desc).fold(0.25 * size, f32::max))).collect();
        let total_width: f32 = widths.iter().sum::<f32>() + column_gap * columns.saturating_sub(1) as f32;
        let total_height: f32 = heights.iter().map(|(a, d)| a + d).sum::<f32>() + row_gap * cells.len().saturating_sub(1) as f32;
        // Centred on the axis.
        let axis = AXIS * size;
        let mut out = Boxed { w: total_width, asc: total_height / 2.0 + axis, desc: total_height / 2.0 - axis, ..Boxed::default() };
        let mut y = -out.asc;
        for (row, (asc, desc)) in cells.into_iter().zip(heights) {
            let base = y + asc;
            let mut x = 0.0;
            for (number, cell) in row.into_iter().enumerate() {
                let room = widths[number];
                // Columns of an aligned set of equations alternate right and left.
                let shift = if aligned { if number % 2 == 0 { room - cell.w } else { 0.0 } } else { (room - cell.w) / 2.0 };
                out.put(cell, x + shift, base);
                x += room + column_gap;
            }
            y += asc + desc + row_gap;
        }
        out
    }

    fn accent(&self, kind: Accent, body: &[Node], style: Style, face: Option<Face>) -> Boxed {
        let size = self.size(style);
        let inner = self.seq(body, style, face);
        let thick = (0.06 * size).max(1.0);
        let width = inner.w;
        let centre = width / 2.0;
        let mut out = Boxed { w: width, asc: inner.asc, desc: inner.desc, ..Boxed::default() };
        let above = -(inner.asc + 0.1 * size);
        match kind {
            Accent::Hat => {
                out.items.push(Item::Line { points: vec![(centre - 0.18 * size, above + 0.12 * size), (centre, above), (centre + 0.18 * size, above + 0.12 * size)], width: thick });
                out.asc = -above + thick;
            }
            Accent::Bar => {
                out.items.push(Item::Rule { x: 0.0, y: above - thick, w: width, h: thick });
                out.asc = -above + thick;
            }
            Accent::Vec => {
                let y = above - 0.04 * size;
                out.items.push(Item::Line { points: vec![(0.0, y), (width, y)], width: thick });
                out.items.push(Item::Line { points: vec![(width - 0.12 * size, y - 0.08 * size), (width, y), (width - 0.12 * size, y + 0.08 * size)], width: thick });
                out.asc = -above + 0.1 * size;
            }
            Accent::Tilde => {
                let y = above;
                let points = (0..=8).map(|n| (centre - 0.2 * size + 0.4 * size * n as f32 / 8.0, y - 0.05 * size * (n as f32 / 8.0 * std::f32::consts::TAU).sin())).collect();
                out.items.push(Item::Line { points, width: thick });
                out.asc = -above + 0.1 * size;
            }
            Accent::Dot | Accent::DoubleDot => {
                let dot = 0.08 * size;
                let count = if kind == Accent::Dot { 1 } else { 2 };
                for n in 0..count {
                    let x = centre + (n as f32 - (count as f32 - 1.0) / 2.0) * 0.2 * size - dot / 2.0;
                    out.items.push(Item::Rule { x, y: above - dot, w: dot, h: dot });
                }
                out.asc = -above + dot;
            }
            Accent::Under => {
                let y = inner.desc + 0.08 * size;
                out.items.push(Item::Rule { x: 0.0, y, w: width, h: thick });
                out.desc = y + thick;
            }
        }
        out.put(inner, 0.0, 0.0);
        out
    }
}

/// Lays a formula out at a text size. `display` is for a formula on a line of its own (limits above and below, bigger
/// sums and fractions); a formula in a line of text is smaller. `measure` says how wide some text is.
pub fn layout(src: &str, size: f32, display: bool, measure: Measure) -> Formula {
    let lay = Lay { base: size, measure };
    let style = if display { Style::Display } else { Style::Text };
    let boxed = match parse(src) {
        Ok(nodes) => lay.seq(&nodes, style, None),
        Err(()) => {
            let text = src.trim();
            lay.text_box(text, size, Face::Mono, true)
        }
    };
    let top = boxed.asc;
    let height = (boxed.asc + boxed.desc).max(size);
    let mut items = boxed.items;
    for item in &mut items {
        match item {
            Item::Text { y, .. } | Item::Rule { y, .. } => *y += top,
            Item::Line { points, .. } => points.iter_mut().for_each(|(_, y)| *y += top),
        }
    }
    Formula { width: boxed.w, height, baseline: top, items, has_unknown: boxed.unknown }
}

// ---------------------------------------------------------------------------------------------------------------
// In the window

fn family(face: Face) -> FontFamily {
    match face {
        Face::Mono => FontFamily::Monospace,
        Face::Bold => crate::preview::bold_family().unwrap_or(FontFamily::Proportional),
        _ => FontFamily::Proportional,
    }
}

/// Lays a formula out using the window's fonts, remembering it by what it says and how big it is.
pub fn cached(ctx: &egui::Context, src: &str, size: f32, display: bool) -> Arc<Formula> {
    thread_local! {
        static REMEMBERED: std::cell::RefCell<HashMap<(String, u32, bool), Arc<Formula>>> = std::cell::RefCell::new(HashMap::new());
    }
    let key = (src.to_string(), size.to_bits(), display);
    if let Some(found) = REMEMBERED.with(|memory| memory.borrow().get(&key).cloned()) {
        return found;
    }
    let measure = |text: &str, size: f32, face: Face| ctx.fonts_mut(|fonts| fonts.layout_no_wrap(text.to_string(), FontId::new(size, family(face)), Color32::WHITE).size().x);
    let formula = Arc::new(layout(src, size, display, &measure));
    REMEMBERED.with(|memory| {
        let mut memory = memory.borrow_mut();
        if memory.len() > 300 {
            memory.clear();
        }
        memory.insert(key, formula.clone());
    });
    formula
}

/// Draws a formula with its top left corner at `origin`.
pub fn paint(painter: &egui::Painter, formula: &Formula, origin: Pos2, colour: Color32) {
    let red = theme::mistake();
    for item in &formula.items {
        match item {
            Item::Text { x, y, text, size, face, red: is_red } => {
                let colour = if *is_red { red } else { colour };
                let look = crate::rich_view::Look { italic: *face == Face::Italic, strong: *face == Face::Bold, mono: *face == Face::Mono, colour: Some(colour), ..Default::default() };
                let job = egui::text::LayoutJob::single_section(text.clone(), crate::rich_view::text_format(look, *size, false));
                let galley = painter.layout_job(job);
                // Where the baseline is within the galley, so that `y` is the baseline.
                let ascent = galley.rows.first().and_then(|row| row.row.glyphs.first()).map_or(galley.size().y * 0.8, |glyph| glyph.pos.y);
                painter.galley(Pos2::new(origin.x + x, origin.y + y - ascent), galley, colour);
            }
            Item::Rule { x, y, w, h } => {
                painter.rect_filled(egui::Rect::from_min_size(Pos2::new(origin.x + x, origin.y + y), egui::vec2(*w, *h)), 0.0, colour);
            }
            Item::Line { points, width } => {
                let points: Vec<Pos2> = points.iter().map(|(x, y)| Pos2::new(origin.x + x, origin.y + y)).collect();
                painter.add(egui::Shape::line(points, Stroke::new(*width, colour)));
            }
        }
    }
}

/// A formula in a line of text: spaces to make room for it in the text, to be drawn over, and the size of the font those
/// spaces are in (taller when the formula is).
pub struct StandIn {
    pub formula: Arc<Formula>,
    pub spaces: String,
    pub font_size: f32,
}

pub fn stand_in(ctx: &egui::Context, src: &str, size: f32) -> StandIn {
    let formula = cached(ctx, src, size, false);
    let tall = (formula.baseline / (0.9 * size)).max((formula.height - formula.baseline) / (0.28 * size)).clamp(1.0, 3.0);
    let font_size = size * tall;
    let space = ctx.fonts_mut(|fonts| fonts.layout_no_wrap(" ".to_string(), FontId::new(font_size, FontFamily::Proportional), Color32::WHITE).size().x).max(1.0);
    let count = (formula.width / space).ceil().max(1.0) as usize;
    StandIn { formula, spaces: " ".repeat(count), font_size }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(text: &str, size: f32, face: Face) -> f32 {
        crate::diagram::text_width(text, size, face == Face::Bold)
    }

    fn lay(src: &str) -> Formula {
        layout(src, 20.0, true, &measure)
    }

    fn texts(formula: &Formula) -> Vec<(&str, f32, f32, f32)> {
        formula.items.iter().filter_map(|item| match item {
            Item::Text { x, y, text, size, .. } => Some((text.as_str(), *x, *y, *size)),
            _ => None,
        }).collect()
    }

    fn find(formula: &Formula, text: &str) -> (f32, f32, f32) {
        let found = texts(formula).into_iter().find(|t| t.0 == text).unwrap_or_else(|| panic!("no {text:?} in {:?}", formula.items));
        (found.1, found.2, found.3)
    }

    fn bars(formula: &Formula) -> Vec<(f32, f32, f32, f32)> {
        formula.items.iter().filter_map(|item| match item {
            Item::Rule { x, y, w, h } => Some((*x, *y, *w, *h)),
            _ => None,
        }).collect()
    }

    #[test]
    fn a_fractions_bar_lies_between_its_parts() {
        let formula = lay(r"\frac{a}{b}");
        let (_, top, _) = find(&formula, "a");
        let (_, bottom, _) = find(&formula, "b");
        let bar = bars(&formula);
        assert_eq!(bar.len(), 1);
        let (_, y, width, thick) = bar[0];
        assert!(top < y, "the numerator's baseline {top} is above the bar {y}");
        assert!(bottom > y + thick, "the denominator's baseline {bottom} is below the bar {y}");
        assert!(width >= measure("a", 20.0, Face::Italic));
        // It sits on the axis, a quarter of the size above the baseline.
        assert!((formula.baseline - (y + thick / 2.0) - 0.25 * 20.0).abs() < 0.01);
        assert!(formula.height > 20.0 * 1.4, "a fraction is taller than a line");
    }

    #[test]
    fn a_fraction_in_a_line_of_text_is_smaller() {
        let inline = layout(r"\frac{a}{b}", 20.0, false, &measure);
        let displayed = lay(r"\frac{a}{b}");
        assert!((find(&inline, "a").2 - 14.0).abs() < 0.001, "parts of an inline fraction are in script size");
        assert!((find(&displayed, "a").2 - 20.0).abs() < 0.001, "parts of a displayed fraction are in text size");
    }

    #[test]
    fn a_superscript_is_raised_and_smaller_and_a_subscript_lowered() {
        let formula = lay("x^2");
        let (x_at, x_base, x_size) = find(&formula, "x");
        let (two_at, two_base, two_size) = find(&formula, "2");
        assert!(two_base < x_base - 5.0, "raised: {two_base} against {x_base}");
        assert!(two_size < x_size);
        assert!(two_at > x_at + measure("x", 20.0, Face::Italic) - 0.01, "to the right of its base");
        let formula = lay("x_i");
        assert!(find(&formula, "i").1 > find(&formula, "x").1 + 2.0, "lowered");
        // Both: raised and lowered, and clear of each other.
        let formula = lay("x_i^2");
        let (up, down) = (find(&formula, "2").1, find(&formula, "i").1);
        assert!(up < down - 8.0, "{up} {down}");
    }

    #[test]
    fn a_sums_limits_are_above_and_below_in_display_and_beside_in_a_line() {
        let formula = lay(r"\sum_{i=1}^{n} i");
        let (sum_at, sum_base, _) = find(&formula, "∑");
        let (n_at, n_base, n_size) = find(&formula, "n");
        let (i_at, i_base, _) = find(&formula, "i");
        let _ = (sum_at, i_at);
        assert!(n_base < sum_base - 8.0, "the upper limit is above the sum: {n_base} {sum_base}");
        assert!(n_size < 20.0);
        let (_, one_base, _) = find(&formula, "1");
        assert!(one_base > sum_base + 4.0, "the lower limit is below it: {one_base} {sum_base}");
        // Centred over it.
        let sum_width = measure("∑", 20.0 * 1.45, Face::Upright);
        let centre = sum_at + sum_width / 2.0;
        assert!((n_at + measure("n", 14.0, Face::Italic) / 2.0 - centre).abs() < 1.0, "centred");
        assert!(i_base > 0.0);
        // In a line of text they go beside it.
        let inline = layout(r"\sum_{i=1}^{n} i", 20.0, false, &measure);
        let (sum_at, _, _) = find(&inline, "∑");
        let (n_at, _, _) = find(&inline, "n");
        assert!(n_at > sum_at + measure("∑", 22.0, Face::Upright) - 0.5, "beside it");
    }

    #[test]
    fn a_root_has_a_sign_and_a_bar_over_what_it_holds() {
        let formula = lay(r"\sqrt{x+1}");
        let bar: Vec<&Item> = formula.items.iter().filter(|item| matches!(item, Item::Line { .. })).collect();
        assert_eq!(bar.len(), 1);
        let Item::Line { points, .. } = bar[0] else { unreachable!() };
        let top = points.last().unwrap().1;
        let (_, base, _) = find(&formula, "x");
        assert!(top < base - 0.5 * 20.0, "the bar is above the text");
        assert!(points.last().unwrap().0 > find(&formula, "1").0, "and runs over all of it");
    }

    #[test]
    fn brackets_grow_with_what_they_hold() {
        let small = lay(r"\left( x \right)");
        assert!(texts(&small).iter().any(|t| t.0 == "("), "a short bracket is a letter");
        let tall = lay(r"\left( \frac{a}{b} \right)");
        assert!(!texts(&tall).iter().any(|t| t.0 == "("), "a tall one is drawn");
        let lines = tall.items.iter().filter(|item| matches!(item, Item::Line { .. })).count();
        assert_eq!(lines, 2);
        assert!(tall.width > lay(r"\frac{a}{b}").width);
    }

    #[test]
    fn a_matrix_is_rows_and_columns_in_brackets() {
        let formula = lay(r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}");
        let (a_at, a_base, _) = find(&formula, "a");
        let (b_at, b_base, _) = find(&formula, "b");
        let (_, c_base, _) = find(&formula, "c");
        let (d_at, _, _) = find(&formula, "d");
        assert!((a_base - b_base).abs() < 0.001, "a row shares a baseline");
        assert!(c_base > a_base + 10.0, "the next row is lower");
        assert!(b_at > a_at + 10.0 && (d_at - b_at).abs() < 0.5, "columns line up");
        assert!(!formula.has_unknown);
    }

    #[test]
    fn what_isnt_known_is_kept_as_red_source() {
        let formula = lay(r"x + \foo{y} = 2");
        assert!(formula.has_unknown);
        let red: Vec<&str> = formula.items.iter().filter_map(|item| match item {
            Item::Text { text, red: true, .. } => Some(text.as_str()),
            _ => None,
        }).collect();
        assert_eq!(red, vec![r"\foo"]);
        // The rest is still drawn: nothing is dropped.
        for part in ["x", "+", "y", "=", "2"] {
            find(&formula, part);
        }
        // An unknown environment is kept the same way.
        let formula = lay(r"\begin{tabular} a \end{tabular}");
        assert!(formula.has_unknown);
        // A formula that can't be read is its whole source, in red.
        let formula = lay(r"\frac{a}{b");
        assert!(formula.has_unknown);
        assert_eq!(texts(&formula).len(), 1);
        assert_eq!(texts(&formula)[0].0, r"\frac{a}{b");
        let formula = lay(r"\frac{a}");
        assert_eq!(texts(&formula)[0].0, r"\frac{a}");
    }

    #[test]
    fn letters_are_italic_digits_upright_and_signs_have_room() {
        let formula = lay("a+12");
        let faces: Vec<(String, Face)> = formula.items.iter().filter_map(|item| match item {
            Item::Text { text, face, .. } => Some((text.clone(), *face)),
            _ => None,
        }).collect();
        assert_eq!(faces[0], ("a".to_string(), Face::Italic));
        assert_eq!(faces[2], ("12".to_string(), Face::Upright));
        let (a_at, _, _) = find(&formula, "a");
        let (plus_at, _, _) = find(&formula, "+");
        assert!(plus_at - a_at > measure("a", 20.0, Face::Italic) + 3.0, "a medium space before a plus");
        // A minus at the start is a sign, with no space after it.
        let formula = lay("-x");
        let gap = find(&formula, "x").0 - find(&formula, "−").0;
        assert!((gap - measure("−", 20.0, Face::Upright)).abs() < 0.01);
    }

    #[test]
    fn greek_text_and_faces() {
        let formula = lay(r"\alpha + \mathbf{v} \text{ and } \Omega");
        find(&formula, "α");
        find(&formula, " and ");
        find(&formula, "Ω");
        let bold = formula.items.iter().any(|item| matches!(item, Item::Text { text, face: Face::Bold, .. } if text == "v"));
        assert!(bold);
        assert!(!formula.has_unknown);
    }

    #[test]
    fn every_command_the_notes_use_is_known() {
        for src in [r"\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}", r"\lim_{n\to\infty} \left(1+\frac1n\right)^n = e", r"\prod_{k=1}^{n} k = n!", r"\vec{v} \cdot \hat{n} \leq \|v\|", r"f'(x) \approx \frac{f(x+h)-f(x)}{h}", r"\mathbb{R}^n \subset \mathbb{C}", r"\begin{cases} 1 & x > 0 \\ 0 & \text{otherwise} \end{cases}", r"\overline{AB} \perp \underline{CD}", r"a_{n+1} = \sqrt[3]{a_n}", r"\begin{aligned} y &= mx + c \\ z &= 0 \end{aligned}", r"\binom{n}{k}", r"\sin\theta \cos\theta"] {
            let formula = lay(src);
            assert!(!formula.has_unknown, "{src} should be understood");
            assert!(formula.width > 0.0 && formula.height > 0.0);
        }
    }

    #[test]
    fn the_formula_is_measured_from_its_top_left() {
        let formula = lay(r"\frac{a}{b} + x^2");
        for item in &formula.items {
            match item {
                Item::Text { x, y, size, .. } => {
                    assert!(*x >= -0.001 && *x <= formula.width + 0.001);
                    assert!(*y - 0.5 * size >= -0.5, "text stays inside the top: {y}");
                    assert!(*y <= formula.height + 0.5);
                }
                Item::Rule { y, h, .. } => assert!(*y >= -0.001 && y + h <= formula.height + 0.001),
                Item::Line { .. } => {}
            }
        }
    }
}
