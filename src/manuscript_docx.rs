//! A compiled manuscript as a Word document (DOCX): Office Open XML in a zip, with named styles for the body, the
//! first paragraph, chapter headings, scene breaks, quotes and lists, a title page of its own section, and a header (or
//! footer) with the page number as a field Word keeps up to date.

use crate::manuscript_blocks::{Block, Run};
use crate::manuscript_compile::{Compiled, Format, Options, Style, xml_escape};
use crate::zip_pack::Zip;

const NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
/// One inch, in twips.
const INCH: u32 = 1440;

fn twips(inches: f32) -> i32 {
    (inches * 1440.0).round() as i32
}

fn runs_xml(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        if run.is_break() {
            out.push_str("<w:r><w:br/></w:r>");
            continue;
        }
        let mut props = String::new();
        if run.bold {
            props.push_str("<w:b/><w:bCs/>");
        }
        if run.italic {
            props.push_str("<w:i/><w:iCs/>");
        }
        let props = if props.is_empty() { String::new() } else { format!("<w:rPr>{props}</w:rPr>") };
        out.push_str(&format!("<w:r>{props}<w:t xml:space=\"preserve\">{}</w:t></w:r>", xml_escape(&run.text)));
    }
    out
}

fn para(style: &str, ppr: &str, content: &str) -> String {
    format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>{ppr}</w:pPr>{content}</w:p>")
}

fn text_run(text: &str) -> String {
    format!("<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>", xml_escape(text))
}

fn section(paper: crate::manuscript_compile::Paper, header: bool, restart: bool, next_page: bool) -> String {
    let (w, h) = paper.twips();
    let refs = if header { "<w:headerReference w:type=\"default\" r:id=\"rId3\"/><w:footerReference w:type=\"default\" r:id=\"rId4\"/>" } else { "" };
    let numbering = if restart { "<w:pgNumType w:start=\"1\"/>" } else { "" };
    let kind = if next_page { "<w:type w:val=\"nextPage\"/>" } else { "" };
    format!("<w:sectPr>{refs}{kind}<w:pgSz w:w=\"{w}\" w:h=\"{h}\"/><w:pgMar w:top=\"{INCH}\" w:right=\"{INCH}\" w:bottom=\"{INCH}\" w:left=\"{INCH}\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/>{numbering}</w:sectPr>")
}

/// The title page: in a standard manuscript the contact block and the rounded word count at the top and the title and
/// name halfway down; in a book the title a third of the way down. It's a section of its own, with no header and
/// no page number, so the first page of the story is page 1.
fn title_page(c: &Compiled) -> String {
    let o = &c.options;
    let (_, height) = o.paper.twips();
    let width = o.paper.twips().0 - 2 * INCH;
    let mut out = String::new();
    let by = c.by_line();
    match o.format {
        Format::Standard => {
            let contact = o.contact_lines();
            let single = "<w:spacing w:line=\"240\" w:lineRule=\"auto\"/>";
            let tabs = format!("<w:tabs><w:tab w:val=\"right\" w:pos=\"{width}\"/></w:tabs>");
            let count = c.words_text();
            for (n, line) in contact.iter().enumerate() {
                let tail = if n == 0 { format!("<w:r><w:tab/></w:r>{}", text_run(&count)) } else { String::new() };
                out.push_str(&para("Normal", &format!("{tabs}{single}"), &format!("{}{tail}", text_run(line))));
            }
            if contact.is_empty() {
                out.push_str(&para("Normal", &format!("{tabs}{single}"), &format!("<w:r><w:tab/></w:r>{}", text_run(&count))));
            }
            let before = (height / 2).saturating_sub(INCH + 1500 + 240 * contact.len().saturating_sub(1) as u32);
            out.push_str(&para("Title", &format!("<w:spacing w:before=\"{before}\" {}/>", o.style().word_line()), &text_run(&o.title)));
        }
        Format::Book => {
            let before = height / 3 - INCH;
            out.push_str(&para("Title", &format!("<w:spacing w:before=\"{before}\"/>"), &text_run(&o.title)));
        }
    }
    // The by-line's paragraph ends the section (an empty one if there's no name).
    let content = if by.is_empty() { String::new() } else { text_run(&by) };
    out.push_str(&para("Author", &section(o.paper, false, false, true), &content));
    out
}

fn body(c: &Compiled, style: &Style) -> String {
    let mut out = String::new();
    for (n, chapter) in c.chapters.iter().enumerate() {
        out.push_str(&para("Heading1", "", &text_run(&chapter.title)));
        // The paragraph straight after a heading or a scene break.
        let mut fresh = true;
        for block in &chapter.blocks {
            match block {
                Block::Para(runs) => {
                    let name = if fresh && style.first_unindented { "FirstParagraph" } else { "BodyText" };
                    out.push_str(&para(name, "", &runs_xml(runs)));
                    fresh = false;
                }
                Block::Quote(runs) => {
                    out.push_str(&para("Quote", "", &runs_xml(runs)));
                    fresh = false;
                }
                Block::Item { marker, runs, .. } => {
                    out.push_str(&para("ListParagraph", "", &format!("{}<w:r><w:tab/></w:r>{}", text_run(marker), runs_xml(runs))));
                    fresh = false;
                }
                Block::Break => {
                    out.push_str(&para("SceneBreak", "", &text_run(style.break_mark)));
                    fresh = true;
                }
            }
        }
        if c.options.the_end && n + 1 == c.chapters.len() {
            out.push_str(&para("TheEnd", "", &text_run(&c.the_end())));
        }
    }
    out
}

fn styles(o: &Options, style: &Style) -> String {
    let (_, height) = o.paper.twips();
    let line = style.word_line();
    let size = (style.size * 2.0).round() as i32;
    let font = style.font_name;
    let indent = twips(style.indent);
    let jc = if style.justify { "<w:jc w:val=\"both\"/>" } else { "" };
    let drop = height / 3 - INCH;
    let blank = (style.line_points() * 20.0).round() as i32;
    let (head_size, head_bold) = if o.format == Format::Book { (36, "<w:b/><w:bCs/>") } else { (size, "") };
    let (title_size, title_bold) = if o.format == Format::Book { (56, "<w:b/><w:bCs/>") } else { (size, "") };
    let lang = xml_escape(&o.language);
    let break_space = if o.format == Format::Book { "<w:spacing w:before=\"240\" w:after=\"240\"/>" } else { "" };
    format!(
        "{XML}<w:styles {NS}>\
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"{font}\" w:hAnsi=\"{font}\" w:eastAsia=\"{font}\" w:cs=\"{font}\"/><w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/><w:lang w:val=\"{lang}\"/></w:rPr></w:rPrDefault>\
<w:pPrDefault><w:pPr><w:spacing w:after=\"0\" {line}/></w:pPr></w:pPrDefault></w:docDefaults>\
<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"BodyText\"><w:name w:val=\"Body Text\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr><w:ind w:firstLine=\"{indent}\"/>{jc}</w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"FirstParagraph\"><w:name w:val=\"First Paragraph\"/><w:basedOn w:val=\"BodyText\"/><w:next w:val=\"BodyText\"/><w:qFormat/><w:pPr><w:ind w:firstLine=\"0\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:rPr>{title_bold}<w:sz w:val=\"{title_size}\"/><w:szCs w:val=\"{title_size}\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Author\"><w:name w:val=\"Author\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr><w:jc w:val=\"center\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"BodyText\"/><w:qFormat/><w:pPr><w:keepNext/><w:pageBreakBefore/><w:spacing w:before=\"{drop}\" w:after=\"{blank}\" {line}/><w:jc w:val=\"center\"/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr>{head_bold}<w:sz w:val=\"{head_size}\"/><w:szCs w:val=\"{head_size}\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"SceneBreak\"><w:name w:val=\"Scene Break\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"BodyText\"/><w:qFormat/><w:pPr><w:keepNext/>{break_space}<w:jc w:val=\"center\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr><w:ind w:left=\"720\" w:right=\"720\"/>{jc}</w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr><w:ind w:left=\"720\" w:hanging=\"360\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"TheEnd\"><w:name w:val=\"The End\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepLines/><w:spacing w:before=\"{blank}\"/><w:jc w:val=\"center\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Header\"><w:name w:val=\"header\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:spacing w:line=\"240\" w:lineRule=\"auto\"/><w:jc w:val=\"right\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Footer\"><w:name w:val=\"footer\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:spacing w:line=\"240\" w:lineRule=\"auto\"/><w:jc w:val=\"center\"/></w:pPr></w:style>\
</w:styles>"
    )
}

/// A header or a footer part holding one paragraph: some words and, if asked, the page number.
fn page_part(root: &str, style: &str, words: &str, number: bool) -> String {
    let text = if words.is_empty() { String::new() } else { text_run(words) };
    let field = if number { "<w:fldSimple w:instr=\" PAGE \"><w:r><w:t>1</w:t></w:r></w:fldSimple>" } else { "" };
    format!("{XML}<w:{root} {NS}><w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{text}{field}</w:p></w:{root}>")
}

pub fn write(c: &Compiled) -> Vec<u8> {
    let o = &c.options;
    let style = o.style();
    let mut content = String::new();
    if o.title_page {
        content.push_str(&title_page(c));
    }
    content.push_str(&body(c, &style));
    let document = format!("{XML}<w:document {NS}><w:body>{content}{}</w:body></w:document>", section(o.paper, true, true, false));
    let (header, footer) = match o.format {
        Format::Standard => (page_part("hdr", "Header", &o.header_text(), true), page_part("ftr", "Footer", "", false)),
        Format::Book => (page_part("hdr", "Header", "", false), page_part("ftr", "Footer", "", true)),
    };
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    let core = format!(
        "{XML}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title><dc:creator>{}</dc:creator><dc:language>{}</dc:language><dcterms:created xsi:type=\"dcterms:W3CDTF\">{now}</dcterms:created></cp:coreProperties>",
        xml_escape(&o.title),
        xml_escape(&o.author),
        xml_escape(&o.language)
    );
    let types = format!(
        "{XML}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
<Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\
<Override PartName=\"/word/settings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml\"/>\
<Override PartName=\"/word/header1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\"/>\
<Override PartName=\"/word/footer1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml\"/>\
<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>"
    );
    let rels = format!(
        "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>"
    );
    let document_rels = format!(
        "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings\" Target=\"settings.xml\"/>\
<Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header1.xml\"/>\
<Relationship Id=\"rId4\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer\" Target=\"footer1.xml\"/></Relationships>"
    );
    let settings = format!("{XML}<w:settings {NS}><w:defaultTabStop w:val=\"720\"/><w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>");
    let mut zip = Zip::new();
    zip.add("[Content_Types].xml", types.as_bytes(), true);
    zip.add("_rels/.rels", rels.as_bytes(), true);
    zip.add("word/document.xml", document.as_bytes(), true);
    zip.add("word/styles.xml", styles(o, &style).as_bytes(), true);
    zip.add("word/settings.xml", settings.as_bytes(), true);
    zip.add("word/header1.xml", header.as_bytes(), true);
    zip.add("word/footer1.xml", footer.as_bytes(), true);
    zip.add("word/_rels/document.xml.rels", document_rels.as_bytes(), true);
    zip.add("docProps/core.xml", core.as_bytes(), true);
    zip.finish()
}
