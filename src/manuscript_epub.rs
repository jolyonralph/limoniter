//! A compiled manuscript as an EPUB 3: a zip whose first file is the stored `mimetype`, with the container file, the
//! package (OPF) with its manifest and spine, a navigation document, one XHTML file for each chapter, a title page
//! and a stylesheet, and the cover picture if the book's folder has one.

use crate::manuscript_blocks::{Block, Run};
use crate::manuscript_compile::{Compiled, Format, xml_escape};
use crate::zip_pack::Zip;

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";

fn runs_html(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        if run.is_break() {
            out.push_str("<br/>");
            continue;
        }
        let mut text = xml_escape(&run.text);
        if run.italic {
            text = format!("<em>{text}</em>");
        }
        if run.bold {
            text = format!("<strong>{text}</strong>");
        }
        out.push_str(&text);
    }
    out
}

fn page(title: &str, language: &str, body_attributes: &str, body: &str) -> String {
    let language = xml_escape(language);
    format!(
        "{XML}<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"{language}\" xml:lang=\"{language}\">\n<head>\n<meta charset=\"utf-8\"/>\n<title>{}</title>\n<link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n</head>\n<body{body_attributes}>\n{body}</body>\n</html>\n",
        xml_escape(title)
    )
}

/// A chapter's blocks as XHTML: runs of quote paragraphs share a `blockquote` and runs of items a list.
fn blocks_html(blocks: &[Block], mark: &str) -> String {
    let mut out = String::new();
    let mut index = 0;
    while index < blocks.len() {
        match &blocks[index] {
            Block::Para(runs) => out.push_str(&format!("<p>{}</p>\n", runs_html(runs))),
            Block::Break => out.push_str(&format!("<p class=\"scene\">{}</p>\n", xml_escape(mark))),
            Block::Quote(_) => {
                out.push_str("<blockquote>\n");
                while let Some(Block::Quote(runs)) = blocks.get(index) {
                    out.push_str(&format!("<p>{}</p>\n", runs_html(runs)));
                    index += 1;
                }
                out.push_str("</blockquote>\n");
                continue;
            }
            Block::Item { ordered, marker, .. } => {
                let ordered = *ordered;
                let start = marker.trim_end_matches('.').parse::<u32>().ok().filter(|n| ordered && *n != 1);
                let tag = if ordered { "ol" } else { "ul" };
                match start {
                    Some(n) => out.push_str(&format!("<{tag} start=\"{n}\">\n")),
                    None => out.push_str(&format!("<{tag}>\n")),
                }
                while let Some(Block::Item { ordered: same, runs, .. }) = blocks.get(index) {
                    if *same != ordered {
                        break;
                    }
                    out.push_str(&format!("<li>{}</li>\n", runs_html(runs)));
                    index += 1;
                }
                out.push_str(&format!("</{tag}>\n"));
                continue;
            }
        }
        index += 1;
    }
    out
}

fn stylesheet(c: &Compiled) -> String {
    let s = c.options.style();
    let family = s.css_family;
    let (line, align) = if s.justify { ("1.4", "justify") } else { ("2", "left") };
    let indent = if s.first_unindented { "1.5em" } else { "2em" };
    let head = if c.options.format == Format::Book { "font-weight: bold; font-size: 1.6em;" } else { "font-weight: normal; font-size: 1em;" };
    format!(
        "body {{ font-family: {family}; line-height: {line}; margin: 0 5%; }}\n\
p {{ margin: 0; text-align: {align}; text-indent: {indent}; orphans: 2; widows: 2; }}\n\
h1 {{ {head} text-align: center; margin: 30% 0 2em 0; page-break-before: always; line-height: 1.3; }}\n\
h1 + p, p.scene + p, blockquote p, li p {{ text-indent: {first}; }}\n\
p.scene {{ text-align: center; text-indent: 0; margin: 1em 0; }}\n\
p.byline, p.words, p.end, p.title-page {{ text-align: center; text-indent: 0; }}\n\
p.end {{ margin-top: 2em; }}\n\
blockquote {{ margin: 1em 2em; }}\n\
ul, ol {{ margin: 1em 0 1em 2em; padding: 0; }}\n\
.title-block {{ margin-top: 30%; }}\n\
.title-block h1 {{ margin-top: 0; page-break-before: avoid; }}\n\
.cover {{ text-align: center; margin: 0; }}\n\
.cover img {{ max-width: 100%; max-height: 100%; }}\n\
nav ol {{ list-style: none; margin-left: 0; }}\n",
        first = if s.first_unindented { "0" } else { indent },
    )
}

fn media_type(extension: &str) -> &'static str {
    if extension == "png" { "image/png" } else { "image/jpeg" }
}

pub fn write(c: &Compiled) -> Vec<u8> {
    let o = &c.options;
    let language = o.language.clone();
    let mark = o.style().break_mark;
    let id_source = format!("{}\n{}\n{}", o.title, o.author, c.chapters.iter().map(|c| c.title.as_str()).collect::<Vec<_>>().join("\n"));
    let hash = crate::dev_hash::md5(id_source.as_bytes());
    let hex = crate::dev_hash::hex(&hash);
    let uuid = format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32]);
    let modified = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");

    let mut manifest = String::from("<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n<item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n");
    let mut spine = String::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();

    if let Some(cover) = &c.cover {
        let image = format!("cover.{}", cover.extension);
        manifest.push_str(&format!("<item id=\"cover-image\" href=\"{image}\" media-type=\"{}\" properties=\"cover-image\"/>\n<item id=\"cover\" href=\"cover.xhtml\" media-type=\"application/xhtml+xml\"/>\n", media_type(cover.extension)));
        spine.push_str("<itemref idref=\"cover\"/>\n");
        let alt = xml_escape(&crate::i18n::tf!("Cover of {}", o.title));
        files.push(("cover.xhtml".into(), page(&o.title, &language, "", &format!("<div class=\"cover\"><img src=\"{image}\" alt=\"{alt}\"/></div>\n")).into_bytes()));
        files.push((image, cover.bytes.clone()));
    }
    if o.title_page {
        let mut body = format!("<div class=\"title-block\">\n<h1>{}</h1>\n", xml_escape(&o.title));
        if !c.by_line().is_empty() {
            body.push_str(&format!("<p class=\"byline\">{}</p>\n", xml_escape(&c.by_line())));
        }
        if o.format == Format::Standard {
            body.push_str(&format!("<p class=\"words\">{}</p>\n", xml_escape(&c.words_text())));
        }
        body.push_str("</div>\n");
        manifest.push_str("<item id=\"title\" href=\"title.xhtml\" media-type=\"application/xhtml+xml\"/>\n");
        spine.push_str("<itemref idref=\"title\"/>\n");
        files.push(("title.xhtml".into(), page(&o.title, &language, "", &body).into_bytes()));
    }
    let mut toc = String::new();
    for (n, chapter) in c.chapters.iter().enumerate() {
        let name = format!("chapter-{:03}.xhtml", n + 1);
        let mut body = format!("<section epub:type=\"chapter\" id=\"chapter-{}\">\n<h1>{}</h1>\n{}", n + 1, xml_escape(&chapter.title), blocks_html(&chapter.blocks, mark));
        if o.the_end && n + 1 == c.chapters.len() {
            body.push_str(&format!("<p class=\"end\">{}</p>\n", xml_escape(&c.the_end())));
        }
        body.push_str("</section>\n");
        manifest.push_str(&format!("<item id=\"chapter-{0}\" href=\"{name}\" media-type=\"application/xhtml+xml\"/>\n", n + 1));
        spine.push_str(&format!("<itemref idref=\"chapter-{}\"/>\n", n + 1));
        toc.push_str(&format!("<li><a href=\"{name}\">{}</a></li>\n", xml_escape(&chapter.title)));
        files.push((name, page(&chapter.title, &language, "", &body).into_bytes()));
    }
    let contents = crate::i18n::tr("Contents");
    let nav = page(contents, &language, "", &format!("<nav epub:type=\"toc\" id=\"toc\">\n<h1>{}</h1>\n<ol>\n{toc}</ol>\n</nav>\n", xml_escape(contents)));

    let creator = if o.author.trim().is_empty() { String::new() } else { format!("<dc:creator>{}</dc:creator>\n", xml_escape(o.author.trim())) };
    let opf = format!(
        "{XML}<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"book-id\" xml:lang=\"{lang}\">\n<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<dc:identifier id=\"book-id\">urn:uuid:{uuid}</dc:identifier>\n<dc:title>{title}</dc:title>\n{creator}<dc:language>{lang}</dc:language>\n<meta property=\"dcterms:modified\">{modified}</meta>\n</metadata>\n<manifest>\n{manifest}</manifest>\n<spine>\n{spine}</spine>\n</package>\n",
        lang = xml_escape(&language),
        title = xml_escape(&o.title)
    );
    let container = format!("{XML}<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n<rootfiles>\n<rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\n</rootfiles>\n</container>\n");

    let mut zip = Zip::new();
    zip.add("mimetype", b"application/epub+zip", false);
    zip.add("META-INF/container.xml", container.as_bytes(), true);
    zip.add("OEBPS/content.opf", opf.as_bytes(), true);
    zip.add("OEBPS/nav.xhtml", nav.as_bytes(), true);
    zip.add("OEBPS/style.css", stylesheet(c).as_bytes(), true);
    for (name, bytes) in files {
        let packed = !name.ends_with(".png") && !name.ends_with(".jpg");
        zip.add(&format!("OEBPS/{name}"), &bytes, packed);
    }
    zip.finish()
}
