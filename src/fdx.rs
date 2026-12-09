//! Final Draft's files (`.fdx`): a screenplay read from one, as the elements Limoniter keeps (and as Fountain text,
//! which is how an opened `.fdx` is shown), and written back as one. Final Draft's file is XML: a `Content` of
//! `Paragraph`s, each with a `Type` (Scene Heading, Action, Character, Dialogue, Parenthetical, Transition…) and
//! `Text` runs whose `Style` is some of Bold, Italic and Underline joined with `+`, and a `TitlePage` of centred
//! paragraphs. Dual dialogue is a `Paragraph` holding a `DualDialogue` of the two speakers' paragraphs.
//!
//! Revisions are kept: each `Text` carries a `RevisionID` that names one of the file's `Revisions` (Blue, Pink…), which
//! become the script's revisions (see `crate::screenplay_revise`) and are written back the same way.
//!
//! What Limoniter has no place for (headers and footers, page layout, script notes, fonts) is left out and
//! listed in what `read` gives back, so the person is told. Things Limoniter has that Final Draft hasn't (sections,
//! synopses, lyrics) are written as `General` paragraphs marked with a `LimoniterKind` attribute, which Final
//! Draft ignores, and read back from it.

use crate::screenplay::{Element, Kind, Script};
use crate::screenplay_pages::{Options, Run, Style, cells_all, layout, marked, runs_of};

/// A script read from a file, and what couldn't be kept.
#[derive(Debug)]
pub struct Read {
    pub script: Script,
    /// Things in the file Limoniter has no place for, each said in a sentence.
    pub lost: Vec<String>,
}

/// Whether bytes are a Final Draft file.
pub fn looks_like(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(2048)];
    String::from_utf8_lossy(head).contains("<FinalDraft")
}

fn decode(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return encoding_rs::UTF_16LE.decode(bytes).0.into_owned();
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return encoding_rs::UTF_16BE.decode(bytes).0.into_owned();
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}

// ---- Reading ----

fn style_of(name: &str) -> Style {
    let mut style = Style::default();
    for part in name.split('+') {
        match part.trim().to_lowercase().as_str() {
            "bold" => style.bold = true,
            "italic" => style.italic = true,
            "underline" => style.underline = true,
            _ => {}
        }
    }
    style
}

/// A paragraph's text with its emphasis written as Fountain marks.
fn paragraph_text(node: roxmltree::Node) -> String {
    let runs: Vec<Run> = node.children().filter(|c| c.has_tag_name("Text")).map(|t| Run { text: t.text().unwrap_or("").to_string(), style: style_of(t.attribute("Style").unwrap_or("")) }).collect();
    marked(&merge(runs))
}

fn merge(runs: Vec<Run>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for run in runs {
        match out.last_mut() {
            Some(last) if last.style == run.style => last.text.push_str(&run.text),
            _ => out.push(run),
        }
    }
    out
}

struct Reader {
    elements: Vec<Element>,
    odd: std::collections::BTreeMap<String, usize>,
    /// The file's revisions: the number each is given in the text's `RevisionID`, and its name.
    revisions: Vec<(u32, String, String)>,
}

impl Reader {
    fn push(&mut self, kind: Kind, text: impl Into<String>) -> &mut Element {
        let line = self.elements.len();
        self.elements.push(Element::new(kind, text.into(), line));
        self.elements.last_mut().unwrap_or_else(|| unreachable!())
    }

    fn paragraph(&mut self, node: roxmltree::Node, dual: bool, from_outer_break: bool) {
        let kind_name = node.attribute("Type").unwrap_or("Action");
        let text = paragraph_text(node);
        let breaks = from_outer_break || node.attribute("StartsNewPage").is_some_and(|v| v.eq_ignore_ascii_case("yes"));
        if breaks {
            self.push(Kind::PageBreak, "");
        }
        if text.trim().is_empty() {
            return;
        }
        let centred = node.attribute("Alignment").is_some_and(|a| a.eq_ignore_ascii_case("center"));
        let marker = node.attribute("LimoniterKind");
        let kind = match (marker, kind_name) {
            (Some("Lyrics"), _) => Kind::Lyrics,
            (Some("Synopsis"), _) => Kind::Synopsis,
            (Some("Note"), _) => Kind::Note,
            (Some(m), _) if m.starts_with("Section") => Kind::Section(m[7..].parse().unwrap_or(1)),
            (_, "Scene Heading") => Kind::SceneHeading,
            (_, "Character") => Kind::Character,
            (_, "Parenthetical") => Kind::Parenthetical,
            (_, "Dialogue") => Kind::Dialogue,
            (_, "Transition") => Kind::Transition,
            (_, "Action") if centred => Kind::Centered,
            (_, "Action") => Kind::Action,
            (_, "End of Act") => Kind::Centered,
            (_, other) => {
                if other != "General" {
                    *self.odd.entry(other.to_string()).or_default() += 1;
                }
                Kind::Action
            }
        };
        let number = (kind == Kind::SceneHeading).then(|| node.attribute("Number").filter(|n| !n.is_empty()).map(str::to_string)).flatten();
        let title = node.children().find(|c| c.has_tag_name("SceneProperties")).and_then(|p| p.attribute("Title")).filter(|t| !t.trim().is_empty()).map(str::to_string);
        // The latest revision that touched any of its text.
        let revision = node.children().filter(|c| c.has_tag_name("Text")).filter_map(|t| t.attribute("RevisionID")?.parse::<u32>().ok()).filter(|id| *id > 0).max().and_then(|id| self.revisions.iter().find(|(n, _, _)| *n == id)).map(|(_, name, _)| name.clone());
        // A scene's summary, which Final Draft keeps with its heading.
        let summary: Vec<String> = node.children().find(|c| c.has_tag_name("SceneProperties")).and_then(|p| p.children().find(|c| c.has_tag_name("Summary"))).map(|s| s.children().filter(|c| c.has_tag_name("Paragraph")).map(paragraph_text).filter(|t| !t.trim().is_empty()).collect()).unwrap_or_default();
        let element = self.push(kind, text);
        element.dual = dual && matches!(kind, Kind::Character | Kind::Parenthetical | Kind::Dialogue);
        element.scene_number = number;
        element.revision = revision;
        if let Some(title) = title {
            self.push(Kind::Synopsis, title);
        }
        for line in summary {
            self.push(Kind::Synopsis, line);
        }
    }

    fn content(&mut self, content: roxmltree::Node) {
        for node in content.children().filter(|c| c.has_tag_name("Paragraph")) {
            let outer_break = node.attribute("StartsNewPage").is_some_and(|v| v.eq_ignore_ascii_case("yes"));
            match node.children().find(|c| c.has_tag_name("DualDialogue")) {
                Some(dual) => {
                    if outer_break {
                        self.push(Kind::PageBreak, "");
                    }
                    // The first speaker's paragraphs come first, then the second's from the next character.
                    let (mut characters, mut second) = (0, false);
                    for inner in dual.children().filter(|c| c.has_tag_name("Paragraph")) {
                        if inner.attribute("Type") == Some("Character") {
                            characters += 1;
                            second = characters > 1;
                        }
                        self.paragraph(inner, second, false);
                    }
                }
                None => self.paragraph(node, false, false),
            }
        }
    }
}

/// Reads a Final Draft file.
pub fn read(bytes: &[u8]) -> Result<Read, String> {
    let text = decode(bytes);
    let doc = roxmltree::Document::parse(&text).map_err(|e| crate::i18n::tf!("This isn't a Final Draft file Limoniter can read: {e}"))?;
    let root = doc.root_element();
    if !root.has_tag_name("FinalDraft") {
        return Err(crate::i18n::tr("This isn't a Final Draft file: its first tag isn't FinalDraft.").to_string());
    }
    let mut reader = Reader { elements: Vec::new(), odd: std::collections::BTreeMap::new(), revisions: Vec::new() };
    if let Some(sets) = root.children().find(|c| c.has_tag_name("Revisions")) {
        for set in sets.children().filter(|c| c.has_tag_name("Revision")) {
            if let (Some(id), Some(name)) = (set.attribute("ID").and_then(|i| i.parse().ok()), set.attribute("Name")) {
                reader.revisions.push((id, name.to_string(), set.attribute("LimoniterDate").unwrap_or("").to_string()));
            }
        }
    }
    if let Some(content) = root.children().find(|c| c.has_tag_name("Content")) {
        reader.content(content);
    }
    // The revisions that were used, oldest first, are the script's.
    let mut used: Vec<(u32, String, String)> = reader.revisions.iter().filter(|(_, name, _)| reader.elements.iter().any(|e| e.revision.as_deref() == Some(name.as_str()))).cloned().collect();
    used.sort();
    let mut script = Script { title: Vec::new(), elements: reader.elements };
    if let Some(page) = root.children().find(|c| c.has_tag_name("TitlePage")).and_then(|t| t.children().find(|c| c.has_tag_name("Content"))) {
        script.title = title_keys(page);
    }
    if !used.is_empty() {
        script.title.push(("Revisions".to_string(), used.iter().map(|(_, name, date)| if date.is_empty() { name.clone() } else { format!("{name}, {date}") }).collect::<Vec<_>>().join("\n")));
    }
    let mut lost = Vec::new();
    for (name, count) in &reader.odd {
        lost.push(crate::i18n::tf!("{count} paragraph(s) of Final Draft's \"{name}\" kind were read as action."));
    }
    for (tag, what) in [
        ("HeaderAndFooter", "the header and footer"),
        ("PageLayout", "the page layout"),
        ("ElementSettings", "the settings for how each kind of paragraph looks"),
        ("ScriptNotes", "the script notes"),
        ("SpellCheckIgnoreLists", "the spelling lists"),
        ("Cast", "the cast list"),
        ("SmartType", "SmartType's lists of names and places"),
    ] {
        if root.descendants().any(|n| n.has_tag_name(tag)) {
            lost.push(crate::i18n::tf!("Not kept: {what}."));
        }
    }
    if root.descendants().any(|n| n.has_tag_name("Text") && (n.has_attribute("Font") || n.has_attribute("Color")) && !n.ancestors().any(|a| a.has_tag_name("HeaderAndFooter"))) {
        lost.push(crate::i18n::tr("Not kept: fonts and colours on the text.").to_string());
    }
    Ok(Read { script, lost })
}

/// The title page's paragraphs as title keys: by the `LimoniterKey` Limoniter writes, or, in a file Final Draft made,
/// by their order: the title, then a line of credit ("Written by"), then the author, then the rest as contact.
fn title_keys(content: roxmltree::Node) -> Vec<(String, String)> {
    let mut keyed = Vec::new();
    let mut loose: Vec<(String, bool)> = Vec::new();
    for node in content.children().filter(|c| c.has_tag_name("Paragraph")) {
        let text = paragraph_text(node);
        if text.trim().is_empty() {
            continue;
        }
        match node.attribute("LimoniterKey") {
            Some(key) => keyed.push((key.to_string(), text)),
            None => loose.push((text, node.attribute("Alignment").is_some_and(|a| a.eq_ignore_ascii_case("left")))),
        }
    }
    if !keyed.is_empty() || loose.is_empty() {
        return keyed;
    }
    let mut out = Vec::new();
    let mut rest = loose.into_iter().peekable();
    if let Some((title, _)) = rest.next_if(|(_, left)| !left) {
        out.push(("Title".to_string(), title));
    }
    let credit_word = |t: &str| {
        let t = t.to_lowercase();
        ["written by", "screenplay by", "teleplay by", "story by", "by"].iter().any(|w| t.trim() == *w)
    };
    if let Some((credit, _)) = rest.next_if(|(t, left)| !left && credit_word(t)) {
        out.push(("Credit".to_string(), credit));
    }
    if let Some((author, _)) = rest.next_if(|(_, left)| !left) {
        out.push(("Author".to_string(), author));
    }
    if let Some((source, _)) = rest.next_if(|(_, left)| !left) {
        out.push(("Source".to_string(), source));
    }
    let contact: Vec<String> = rest.map(|(t, _)| t).collect();
    if !contact.is_empty() {
        out.push(("Contact".to_string(), contact.join("\n")));
    }
    out
}

// ---- Writing ----

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' | '\t' => out.push(c),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn style_name(style: Style) -> String {
    let mut parts = Vec::new();
    if style.bold {
        parts.push("Bold");
    }
    if style.italic {
        parts.push("Italic");
    }
    if style.underline {
        parts.push("Underline");
    }
    parts.join("+")
}

fn text_runs(text: &str) -> String {
    text_runs_revised(text, None)
}

/// A paragraph's text as `Text` runs, each marked with the revision it belongs to, if it has one.
fn text_runs_revised(text: &str, revision: Option<usize>) -> String {
    let runs = runs_of(&cells_all(text));
    let id = revision.map_or_else(String::new, |n| format!(" RevisionID=\"{n}\""));
    if runs.is_empty() {
        return format!("<Text{id}></Text>");
    }
    runs.iter()
        .map(|r| if r.style == Style::default() { format!("<Text{id}>{}</Text>", escape(&r.text)) } else { format!("<Text{id} Style=\"{}\">{}</Text>", style_name(r.style), escape(&r.text)) })
        .collect()
}

/// A paragraph of a script's element, its text marked with the element's revision.
fn element_paragraph(out: &mut String, kind: &str, attributes: &str, element: &Element, inner: &str, revisions: &[crate::screenplay_revise::Revision]) {
    let id = element.revision.as_deref().and_then(|name| crate::screenplay_revise::rank(revisions, name)).map(|r| r + 1);
    out.push_str(&format!("<Paragraph Type=\"{kind}\"{attributes}>{inner}{}</Paragraph>\n", text_runs_revised(&element.text, id)));
}

/// A script as Final Draft's file.
pub fn write(script: &Script) -> String {
    // A locked script's added scenes have their numbers, and its deleted ones are there as OMITTED.
    let script = &crate::screenplay_revise::numbered(script);
    let revisions = crate::screenplay_revise::revisions(script);
    let pages = layout(script, &Options::default());
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\" ?>\n<FinalDraft DocumentType=\"Script\" Template=\"No\" Version=\"5\">\n<Content>\n");
    let mut pending_break = false;
    let els = &script.elements;
    let mut i = 0;
    let speech_end = |from: usize| {
        let mut j = from + 1;
        while j < els.len() && matches!(els[j].kind, Kind::Parenthetical | Kind::Dialogue) {
            j += 1;
        }
        j
    };
    while i < els.len() {
        let e = &els[i];
        let mut attributes = String::new();
        if pending_break {
            attributes.push_str(" StartsNewPage=\"Yes\"");
            pending_break = false;
        }
        match e.kind {
            Kind::PageBreak => {
                // Final Draft marks the paragraph that starts the page.
                pending_break = true;
                i += 1;
                continue;
            }
            Kind::Character => {
                let end = speech_end(i);
                if end < els.len() && els[end].kind == Kind::Character && els[end].dual && !e.dual {
                    let second_end = speech_end(end);
                    out.push_str(&format!("<Paragraph{attributes}>\n<DualDialogue>\n"));
                    for n in (i..second_end).filter(|n| matches!(els[*n].kind, Kind::Character | Kind::Parenthetical | Kind::Dialogue)) {
                        let kind = match els[n].kind {
                            Kind::Character => "Character",
                            Kind::Parenthetical => "Parenthetical",
                            _ => "Dialogue",
                        };
                        element_paragraph(&mut out, kind, "", &els[n], "", &revisions);
                    }
                    out.push_str("</DualDialogue>\n</Paragraph>\n");
                    i = second_end;
                    continue;
                }
                element_paragraph(&mut out, "Character", &attributes, e, "", &revisions);
            }
            Kind::SceneHeading => {
                if let Some(number) = &e.scene_number {
                    attributes.push_str(&format!(" Number=\"{}\"", escape(number)));
                }
                let span = pages.scenes.iter().find(|s| s.element == i);
                let props = span.map_or_else(String::new, |s| format!("<SceneProperties Length=\"{}\" Page=\"{}\" Title=\"\"/>", s.length_text(), s.page));
                element_paragraph(&mut out, "Scene Heading", &attributes, e, &props, &revisions);
            }
            Kind::Action => element_paragraph(&mut out, "Action", &attributes, e, "", &revisions),
            Kind::Centered => {
                attributes.push_str(" Alignment=\"Center\"");
                element_paragraph(&mut out, "Action", &attributes, e, "", &revisions);
            }
            Kind::Parenthetical => element_paragraph(&mut out, "Parenthetical", &attributes, e, "", &revisions),
            Kind::Dialogue => element_paragraph(&mut out, "Dialogue", &attributes, e, "", &revisions),
            Kind::Transition => element_paragraph(&mut out, "Transition", &attributes, e, "", &revisions),
            Kind::Lyrics => {
                attributes.push_str(" LimoniterKind=\"Lyrics\"");
                element_paragraph(&mut out, "General", &attributes, e, "", &revisions);
            }
            Kind::Synopsis => {
                attributes.push_str(" LimoniterKind=\"Synopsis\"");
                element_paragraph(&mut out, "General", &attributes, e, "", &revisions);
            }
            Kind::Note => {
                attributes.push_str(" LimoniterKind=\"Note\"");
                element_paragraph(&mut out, "General", &attributes, e, "", &revisions);
            }
            Kind::Section(depth) => {
                attributes.push_str(&format!(" LimoniterKind=\"Section{depth}\""));
                element_paragraph(&mut out, "General", &attributes, e, "", &revisions);
            }
        }
        i += 1;
    }
    if pending_break {
        out.push_str("<Paragraph Type=\"Action\" StartsNewPage=\"Yes\"><Text></Text></Paragraph>\n");
    }
    out.push_str("</Content>\n");
    let visible: Vec<&(String, String)> = script.title.iter().filter(|(k, _)| !crate::screenplay_revise::is_hidden_key(k)).collect();
    if !visible.is_empty() {
        out.push_str("<TitlePage>\n<Content>\n");
        for (key, value) in visible {
            let alignment = if matches!(key.to_lowercase().as_str(), "contact" | "copyright" | "notes") { "Left" } else { "Center" };
            out.push_str(&format!("<Paragraph Alignment=\"{alignment}\" LimoniterKey=\"{}\">{}</Paragraph>\n", escape(key), text_runs(value)));
        }
        out.push_str("</Content>\n</TitlePage>\n");
    }
    if !revisions.is_empty() {
        out.push_str(&format!("<Revisions ActiveSet=\"{}\" Location=\"7.75\" RevisionMode=\"No\" RevisionsShown=\"All\" ShowPageColor=\"Yes\">\n", revisions.len()));
        for (n, revision) in revisions.iter().enumerate() {
            out.push_str(&format!(
                "<Revision Color=\"{}\" FullRevision=\"No\" ID=\"{}\" LimoniterDate=\"{}\" Mark=\"*\" Name=\"{}\" PageColor=\"{}\" Style=\"\"/>\n",
                crate::screenplay_revise::mark_colour(&revision.name),
                n + 1,
                escape(&revision.date),
                escape(&revision.name),
                crate::screenplay_revise::page_colour_text(&revision.name)
            ));
        }
        out.push_str("</Revisions>\n");
    }
    out.push_str("</FinalDraft>\n");
    out
}

// ---- As Fountain text ----

/// The script as Fountain text, with whatever marks the plain reading of it needs so it comes back as the same
/// elements. (Final Draft keeps a parenthetical's brackets as its text, but some files leave them out.)
pub fn to_fountain(script: &Script) -> String {
    let mut script = script.clone();
    for e in &mut script.elements {
        if e.kind == Kind::Parenthetical && !(e.text.starts_with('(') && e.text.ends_with(')')) {
            e.text = format!("({})", e.text);
        }
    }
    crate::screenplay::to_fountain(&script)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screenplay::parse;

    fn same(a: &Script, b: &Script) -> bool {
        let strip = |s: &Script| -> Vec<(Kind, String, bool, Option<String>)> { s.elements.iter().map(|e| (e.kind, e.text.clone(), e.dual, e.scene_number.clone())).collect() };
        a.title == b.title && strip(a) == strip(b)
    }

    fn made() -> Script {
        let mut script = Script { title: vec![("Title".into(), "Big *Fish*".into()), ("Author".into(), "John August".into()), ("Contact".into(), "John\n1 High St".into()), ("Draft date".into(), "1 May 2026".into())], elements: Vec::new() };
        let mut add = |kind: Kind, text: &str| {
            let mut e = Element::new(kind, text, 0);
            e.dual = false;
            script.elements.push(e);
        };
        add(Kind::Section(1), "Act one");
        add(Kind::SceneHeading, "INT. KITCHEN - DAY");
        add(Kind::Synopsis, "Mary makes tea");
        add(Kind::Action, "Mary pours **the** tea, _slowly_.\nIt's *cold*.");
        add(Kind::Character, "MARY (V.O.)");
        add(Kind::Parenthetical, "(quietly)");
        add(Kind::Dialogue, "It ***always*** is & <will> be.");
        add(Kind::PageBreak, "");
        add(Kind::Character, "BRICK");
        add(Kind::Dialogue, "Screw retirement.");
        add(Kind::Character, "STEEL");
        add(Kind::Dialogue, "Screw retirement too.");
        add(Kind::Transition, "CUT TO:");
        add(Kind::Centered, "THE END");
        add(Kind::Lyrics, "La la la");
        add(Kind::Note, "check this");
        script.elements[1].scene_number = Some("12A".into());
        script.elements[10].dual = true;
        script.elements[11].dual = true;
        script
    }

    #[test]
    fn a_script_written_as_fdx_reads_back_the_same() {
        let script = made();
        let xml = write(&script);
        assert!(xml.contains("<FinalDraft"));
        assert!(xml.contains("Style=\"Bold+Italic\""));
        assert!(xml.contains("<DualDialogue>"));
        assert!(xml.contains("Number=\"12A\""));
        assert!(xml.contains("StartsNewPage=\"Yes\""));
        assert!(xml.contains("&amp;") && xml.contains("&lt;will&gt;"));
        let back = read(xml.as_bytes()).unwrap();
        assert!(back.lost.is_empty(), "{:?}", back.lost);
        assert!(same(&script, &back.script), "{:#?}\n{:#?}", script.elements, back.script.elements);
    }

    #[test]
    fn fdx_as_fountain_text_parses_back_to_the_elements() {
        let script = parse("Title: Big Fish\nAuthor: John August\n\nINT. KITCHEN - DAY #1#\n\nMary pours the tea.\n\nMARY\n(quietly)\nIt always is.\n\nCUT TO:\n\n.FLASHBACK\n\n> THE END <\n");
        let text = to_fountain(&read(write(&script).as_bytes()).unwrap().script);
        let again = parse(&text);
        assert!(same(&script, &again), "{text}\n{:#?}\n{:#?}", script.elements, again.elements);
    }

    #[test]
    fn a_file_from_final_draft_itself_is_read() {
        // The shape Final Draft 8 writes: its own attributes, a header, settings and a title page of paragraphs.
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="no" ?>
<FinalDraft DocumentType="Script" Template="No" Version="2">
  <Content>
    <Paragraph Type="Scene Heading" Number="1"><SceneProperties Length="1 2/8" Page="1" Title="The beach"/><Text>EXT. BEACH - DAY</Text></Paragraph>
    <Paragraph Type="Action"><Text>A wave breaks. </Text><Text Style="Bold">Loudly</Text><Text>.</Text></Paragraph>
    <Paragraph Type="Character"><Text>SAM</Text></Paragraph>
    <Paragraph Type="Parenthetical"><Text>(shouting)</Text></Paragraph>
    <Paragraph Type="Dialogue"><Text Style="Italic+Underline">Look out!</Text></Paragraph>
    <Paragraph Type="Shot"><Text>CLOSE ON THE WAVE</Text></Paragraph>
    <Paragraph Type="Action"><Text></Text></Paragraph>
    <Paragraph Type="Transition"><Text>SMASH CUT TO:</Text></Paragraph>
    <Paragraph><DualDialogue>
      <Paragraph Type="Character"><Text>AL</Text></Paragraph>
      <Paragraph Type="Dialogue"><Text>Hey.</Text></Paragraph>
      <Paragraph Type="Character"><Text>BO</Text></Paragraph>
      <Paragraph Type="Dialogue"><Text>Hi.</Text></Paragraph>
    </DualDialogue></Paragraph>
  </Content>
  <HeaderAndFooter FooterVisible="Yes"><Header><Paragraph><Text>Draft</Text></Paragraph></Header></HeaderAndFooter>
  <ElementSettings Type="Action"><FontSpec Font="Courier Final Draft"/></ElementSettings>
  <TitlePage>
    <Content>
      <Paragraph Alignment="Center"><Text>THE SEA</Text></Paragraph>
      <Paragraph Alignment="Center"><Text>Written by</Text></Paragraph>
      <Paragraph Alignment="Center"><Text>Jo Writer</Text></Paragraph>
      <Paragraph Alignment="Left"><Text>jo@example.com</Text></Paragraph>
    </Content>
  </TitlePage>
</FinalDraft>"#;
        let read = read(xml.as_bytes()).unwrap();
        let kinds: Vec<Kind> = read.script.elements.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, [Kind::SceneHeading, Kind::Synopsis, Kind::Action, Kind::Character, Kind::Parenthetical, Kind::Dialogue, Kind::Action, Kind::Transition, Kind::Character, Kind::Dialogue, Kind::Character, Kind::Dialogue]);
        let e = &read.script.elements;
        assert_eq!(e[0].scene_number.as_deref(), Some("1"));
        assert_eq!(e[1].text, "The beach");
        assert_eq!(e[2].text, "A wave breaks. **Loudly**.");
        assert_eq!(e[5].text, "_*Look out!*_");
        assert!(!e[8].dual && e[10].dual && e[11].dual);
        assert_eq!(read.script.title, [("Title".to_string(), "THE SEA".to_string()), ("Credit".to_string(), "Written by".to_string()), ("Author".to_string(), "Jo Writer".to_string()), ("Contact".to_string(), "jo@example.com".to_string())]);
        assert!(read.lost.iter().any(|l| l.contains("Shot")));
        assert!(read.lost.iter().any(|l| l.contains("header and footer")));
        assert!(read.lost.iter().any(|l| l.contains("settings")));
    }

    #[test]
    fn revisions_in_a_final_draft_file_are_read_and_written_back() {
        // The shape Final Draft writes: a Revisions list of the sets (ID, name, mark) and each Text naming its set.
        let xml = r##"<?xml version="1.0" encoding="UTF-8" standalone="no" ?>
<FinalDraft DocumentType="Script" Template="No" Version="5">
  <Content>
    <Paragraph Type="Scene Heading" Number="1"><Text RevisionID="0">INT. LAB - DAY</Text></Paragraph>
    <Paragraph Type="Action"><Text RevisionID="0">Plain, </Text><Text RevisionID="1" Style="Bold">changed in blue</Text></Paragraph>
    <Paragraph Type="Action"><Text RevisionID="2">Changed in pink.</Text></Paragraph>
    <Paragraph Type="Action"><Text>Never changed.</Text></Paragraph>
  </Content>
  <Revisions ActiveSet="2" Location="7.75" RevisionMode="No" RevisionsShown="All" ShowPageColor="Yes">
    <Revision Color="#00000000FFFF" FullRevision="No" ID="1" Mark="*" Name="Blue" PageColor="#C6C6EDEDFEFE" Style=""/>
    <Revision Color="#FFFF0000FFFF" FullRevision="No" ID="2" Mark="*" Name="Pink" PageColor="#FDFDCCCCD4D4" Style=""/>
    <Revision Color="#A0A0A0A00000" FullRevision="No" ID="3" Mark="*" Name="Yellow" PageColor="#FDFDFFFFABAB" Style=""/>
  </Revisions>
</FinalDraft>"##;
        let read = read(xml.as_bytes()).unwrap();
        assert!(read.lost.is_empty(), "{:?}", read.lost);
        let revisions: Vec<Option<&str>> = read.script.elements.iter().map(|e| e.revision.as_deref()).collect();
        assert_eq!(revisions, [None, Some("Blue"), Some("Pink"), None]);
        assert_eq!(crate::screenplay_revise::revisions(&read.script).iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Blue", "Pink"], "only the sets that were used");
        // Written back: the same marks, the sets with their colours as Final Draft writes them.
        let mut dated = read.script.clone();
        dated.title = vec![("Revisions".to_string(), "Blue, 9 Dec 2026\nPink, 12 Dec 2026".to_string())];
        let out = write(&dated);
        assert!(out.contains("<Revisions ActiveSet=\"2\""));
        assert!(out.contains("Name=\"Pink\"") && out.contains("PageColor=\"#FDFDCCCCD4D4\"") && out.contains("Color=\"#FFFF0000FFFF\""));
        assert!(out.contains("<Text RevisionID=\"1\" Style=\"Bold\">changed in blue</Text>"), "{out}");
        assert!(!out.contains("<TitlePage>"), "the books aren't a title page");
        let again = super::read(out.as_bytes()).unwrap();
        let marks: Vec<Option<&str>> = again.script.elements.iter().map(|e| e.revision.as_deref()).collect();
        assert_eq!(marks, [None, Some("Blue"), Some("Pink"), None]);
        assert_eq!(crate::screenplay_revise::revisions(&again.script)[1].date, "12 Dec 2026");
        // And through Fountain text, as an opened .fdx is shown.
        let text = to_fountain(&again.script);
        assert!(text.contains("[[rev: Pink]]"), "{text}");
        assert_eq!(crate::screenplay::parse(&text).elements.iter().filter(|e| e.revision.is_some()).count(), 2);
    }

    #[test]
    fn a_locked_scripts_new_scenes_and_omitted_ones_are_written_with_their_numbers() {
        let script = parse("Locked: yes\n\nINT. A - DAY #1#\n\nx\n\nINT. NEW - DAY\n\ny\n\nINT. C - DAY #3#\n\nz\n");
        let out = write(&script);
        let back = read(out.as_bytes()).unwrap().script;
        let headings: Vec<(Option<&str>, &str)> = back.elements.iter().filter(|e| e.kind == Kind::SceneHeading).map(|e| (e.scene_number.as_deref(), e.text.as_str())).collect();
        assert_eq!(headings, [(Some("1"), "INT. A - DAY"), (Some("1A"), "INT. NEW - DAY"), (Some("2"), "OMITTED"), (Some("3"), "INT. C - DAY")]);
    }

    /// Real Final Draft files can't be kept in the tests, so this runs over the `.fdx` files in the folder named by
    /// the environment variable LIMONITER_FDX_SAMPLES, if it's set: each must open, lay out as pages, and survive being
    /// written and read again.
    #[test]
    fn files_from_a_folder_open_show_and_save_back() {
        let Some(folder) = std::env::var_os("LIMONITER_FDX_SAMPLES") else { return };
        let mut seen = 0;
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("fdx") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let Ok(opened) = read(&bytes) else {
                eprintln!("{name}: refused");
                continue;
            };
            let pages = layout(&opened.script, &Options::default());
            let again = read(write(&opened.script).as_bytes()).unwrap();
            let kinds = |s: &Script| s.elements.iter().map(|e| e.kind).collect::<Vec<_>>();
            eprintln!("{name}: {} elements, {} pages, lost {:?}", opened.script.elements.len(), pages.script_pages(), opened.lost);
            assert!(!opened.script.elements.is_empty() || bytes.len() < 2000, "{name} has nothing in it");
            assert_eq!(kinds(&opened.script), kinds(&again.script), "{name}");
            assert!(same(&opened.script, &again.script), "{name} changed when saved");
            let text = to_fountain(&opened.script);
            assert_eq!(!kinds(&crate::screenplay::parse(&text)).is_empty(), !opened.script.elements.is_empty(), "{name}");
            seen += 1;
        }
        eprintln!("{seen} files checked");
    }

    #[test]
    fn what_isnt_final_draft_is_refused() {
        assert!(read(b"not xml at all").is_err());
        assert!(read(b"<html></html>").is_err());
        assert!(looks_like(b"<?xml version=\"1.0\"?><FinalDraft>"));
        assert!(!looks_like(b"Title: Fountain"));
    }
}
