//! What the compiled files hold: a small book made here, put through each writer, and the files read back.

use super::*;
use crate::zip_pack::read_all;

fn options(format: Format, output: Output) -> Options {
    let mut o = Options::new("The Lighthouse Keeper");
    o.format = format;
    o.output = output;
    o.author = "Jane Q. Smith".into();
    o.contact = "Jane Q. Smith\n1 High Street\nTownsville".into();
    o
}

fn compiled(o: &Options) -> Compiled {
    Compiled::build(o, &sample_sources())
}

fn file(files: &[(String, Vec<u8>)], name: &str) -> String {
    let (_, bytes) = files.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {name} in {:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>()));
    String::from_utf8(bytes.clone()).unwrap()
}

/// The text of every element called `name` in some XML, one string each.
fn texts(xml: &str, tag: &str) -> Vec<String> {
    let doc = roxmltree::Document::parse(xml).unwrap_or_else(|e| panic!("not well formed: {e}\n{xml}"));
    doc.descendants().filter(|n| n.has_tag_name(tag)).map(|n| n.descendants().filter(|d| d.is_text()).map(|d| d.text().unwrap_or("")).collect::<String>()).collect()
}

// ---------- DOCX ----------

#[test]
fn docx_has_the_parts_and_every_one_is_well_formed() {
    let bytes = compiled(&options(Format::Standard, Output::Docx)).write().unwrap();
    let files = read_all(&bytes).unwrap();
    let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
    for part in ["[Content_Types].xml", "_rels/.rels", "word/document.xml", "word/styles.xml", "word/settings.xml", "word/header1.xml", "word/footer1.xml", "word/_rels/document.xml.rels", "docProps/core.xml"] {
        assert!(names.contains(&part), "{part} missing");
        roxmltree::Document::parse(&file(&files, part)).unwrap_or_else(|e| panic!("{part}: {e}"));
    }
}

#[test]
fn docx_document_has_the_chapters_the_text_and_the_markup() {
    let files = read_all(&compiled(&options(Format::Standard, Output::Docx)).write().unwrap()).unwrap();
    let xml = file(&files, "word/document.xml");
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let styled = |style: &str| doc.descendants().filter(|n| n.has_tag_name((w, "pStyle")) && n.attribute((w, "val")) == Some(style)).count();
    assert_eq!(styled("Heading1"), 3, "a heading for each chapter");
    assert_eq!(styled("SceneBreak"), 2);
    assert_eq!(styled("Quote"), 1);
    assert_eq!(styled("ListParagraph"), 2);
    assert_eq!(styled("TheEnd"), 1);
    let text: String = doc.descendants().filter(|n| n.has_tag_name((w, "t"))).map(|n| n.text().unwrap_or("")).collect::<Vec<_>>().join("|");
    assert!(text.contains("The Lighthouse|") && text.contains("Tide <Table>"), "{text}");
    assert!(text.contains("& rain"), "the ampersand survives escaping");
    assert!(text.contains("THE END"));
    // *boat* is italic, **answered** bold.
    let run_of = |word: &str| doc.descendants().find(|n| n.has_tag_name((w, "r")) && n.descendants().any(|t| t.has_tag_name((w, "t")) && t.text() == Some(word))).unwrap();
    assert!(run_of("boat").descendants().any(|n| n.has_tag_name((w, "i"))));
    assert!(run_of("answered").descendants().any(|n| n.has_tag_name((w, "b"))));
    // The scene break is a hash in a standard manuscript.
    assert!(text.contains("|#|"));
    // Curly quotes from the straight ones.
    assert!(text.contains('\u{201C}'));
    // Notes (comments) don't print.
    assert!(!text.contains("arrival"));
}

#[test]
fn docx_title_page_is_a_section_of_its_own_with_the_rounded_words_and_pages_count_from_one_after_it() {
    let mut sources = sample_sources();
    // About 12,340 words in the last chapter.
    sources[2].lines = vec!["word ".repeat(12_340)];
    let o = options(Format::Standard, Output::Docx);
    let files = read_all(&Compiled::build(&o, &sources).write().unwrap()).unwrap();
    let xml = file(&files, "word/document.xml");
    assert_eq!(xml.matches("<w:sectPr>").count(), 2);
    assert_eq!(xml.matches("<w:pgNumType w:start=\"1\"/>").count(), 1);
    let first_section = &xml[..xml.find("</w:sectPr>").unwrap()];
    assert!(!first_section.contains("headerReference"), "no header on the title page");
    let text = texts(&xml, "body").concat();
    assert!(text.contains("about 12,000 words"), "{}", &text[..200.min(text.len())]);
    assert!(text.contains("Jane Q. Smithabout 12,000 words1 High StreetTownsville"), "the contact block with the count at the right of its first line");
    assert!(text.contains("by Jane Q. Smith"));
    // Without a title page there's one section.
    let mut o = o;
    o.title_page = false;
    let files = read_all(&compiled(&o).write().unwrap()).unwrap();
    assert_eq!(file(&files, "word/document.xml").matches("<w:sectPr>").count(), 1);
}

#[test]
fn docx_styles_are_double_spaced_twelve_point_courier_with_half_inch_indents() {
    let files = read_all(&compiled(&options(Format::Standard, Output::Docx)).write().unwrap()).unwrap();
    let styles = file(&files, "word/styles.xml");
    let doc = roxmltree::Document::parse(&styles).unwrap();
    let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let attr = |tag: &str, name: &str| doc.descendants().find(|n| n.has_tag_name((w, tag))).and_then(|n| n.attribute((w, name)).map(str::to_string));
    assert_eq!(attr("rFonts", "ascii").as_deref(), Some("Courier New"));
    assert_eq!(attr("sz", "val").as_deref(), Some("24"));
    // Double: exactly 24 points a line.
    assert_eq!(attr("spacing", "line").as_deref(), Some("480"));
    assert_eq!(attr("spacing", "lineRule").as_deref(), Some("exact"));
    let style = |id: &str| doc.descendants().find(|n| n.has_tag_name((w, "style")) && n.attribute((w, "styleId")) == Some(id)).unwrap();
    let ind = style("BodyText").descendants().find(|n| n.has_tag_name((w, "ind"))).unwrap().attribute((w, "firstLine")).map(str::to_string);
    assert_eq!(ind.as_deref(), Some("720"));
    let heading = style("Heading1");
    assert!(heading.descendants().any(|n| n.has_tag_name((w, "pageBreakBefore"))), "chapters start a page");
    // A third of A4 down, less the inch of margin.
    let before = heading.descendants().find(|n| n.has_tag_name((w, "spacing"))).unwrap().attribute((w, "before")).unwrap().parse::<u32>().unwrap();
    assert_eq!(before, 16838 / 3 - 1440);
}

#[test]
fn docx_header_has_surname_short_title_and_a_page_field_and_a_book_has_a_footer_number() {
    let files = read_all(&compiled(&options(Format::Standard, Output::Docx)).write().unwrap()).unwrap();
    let header = file(&files, "word/header1.xml");
    assert_eq!(texts(&header, "p")[0], "Smith / THE LIGHTHOUSE KEEPER / 1");
    assert!(header.contains("<w:fldSimple w:instr=\" PAGE \">"));
    assert!(!file(&files, "word/footer1.xml").contains("PAGE"));
    let files = read_all(&compiled(&options(Format::Book, Output::Docx)).write().unwrap()).unwrap();
    assert!(!file(&files, "word/header1.xml").contains("PAGE"));
    assert!(file(&files, "word/footer1.xml").contains("PAGE"));
    let styles = file(&files, "word/styles.xml");
    assert!(styles.contains("Times New Roman") && styles.contains("w:val=\"22\"") && !styles.contains("exact"), "single-spaced 11 point serif");
    // A book's first paragraph isn't indented.
    let document = file(&files, "word/document.xml");
    assert!(document.contains("w:val=\"FirstParagraph\""));
    assert!(document.contains("* * *"));
}

// ---------- EPUB ----------

#[test]
fn epub_package_manifest_spine_and_nav_agree() {
    let mut o = options(Format::Book, Output::Epub);
    o.title_page = true;
    let mut c = compiled(&o);
    c.cover = Some(Cover { extension: "png", bytes: vec![0x89, b'P', b'N', b'G'] });
    let bytes = c.write().unwrap();
    // `mimetype` first, stored and exactly this.
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[8..10], &[0, 0], "stored, not deflated");
    assert_eq!(&bytes[38..58], b"application/epub+zip");
    assert_eq!(&bytes[28..30], &[0, 0], "no extra field");
    let files = read_all(&bytes).unwrap();
    assert_eq!(files[0].0, "mimetype");
    let container = file(&files, "META-INF/container.xml");
    assert!(container.contains("full-path=\"OEBPS/content.opf\""));
    let opf = file(&files, "OEBPS/content.opf");
    let doc = roxmltree::Document::parse(&opf).unwrap();
    let find = |tag: &str| doc.descendants().filter(|n| n.tag_name().name() == tag).collect::<Vec<_>>();
    assert_eq!(doc.root_element().attribute("version"), Some("3.0"));
    let manifest = find("item");
    let ids: Vec<&str> = manifest.iter().map(|i| i.attribute("id").unwrap()).collect();
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "manifest ids are unique");
    for item in &manifest {
        let href = item.attribute("href").unwrap();
        assert!(files.iter().any(|f| f.0 == format!("OEBPS/{href}")), "{href} is in the zip");
    }
    // Everything in the zip but the container and the mimetype is in the manifest.
    for (name, _) in &files {
        if let Some(rest) = name.strip_prefix("OEBPS/")
            && rest != "content.opf"
        {
            assert!(manifest.iter().any(|i| i.attribute("href") == Some(rest)), "{rest} isn't in the manifest");
        }
    }
    let spine = find("itemref");
    assert_eq!(spine.len(), 1 + 1 + 3, "cover, title page and the chapters");
    for r in &spine {
        assert!(ids.contains(&r.attribute("idref").unwrap()));
    }
    assert_eq!(manifest.iter().filter(|i| i.attribute("properties") == Some("nav")).count(), 1);
    assert_eq!(manifest.iter().filter(|i| i.attribute("properties") == Some("cover-image")).count(), 1);
    // The required metadata.
    let meta = |name: &str| find(name).first().and_then(|n| n.text()).map(str::to_string);
    assert_eq!(meta("title").as_deref(), Some("The Lighthouse Keeper"));
    assert_eq!(meta("language").as_deref(), Some("en-GB"));
    assert_eq!(meta("creator").as_deref(), Some("Jane Q. Smith"));
    assert!(meta("identifier").unwrap().starts_with("urn:uuid:"));
    assert!(opf.contains("property=\"dcterms:modified\">20") && opf.contains("Z</meta>"));
    // The identifier is the same for the same book.
    let again = read_all(&compiled(&o).write().unwrap()).unwrap();
    let id = |files: &[(String, Vec<u8>)]| file(files, "OEBPS/content.opf").split("urn:uuid:").nth(1).unwrap()[..36].to_string();
    assert_eq!(id(&again), id(&files));
}

#[test]
fn epub_nav_lists_the_chapters_and_every_xhtml_is_well_formed() {
    let files = read_all(&compiled(&options(Format::Standard, Output::Epub)).write().unwrap()).unwrap();
    let nav = file(&files, "OEBPS/nav.xhtml");
    // `<!DOCTYPE html>` is what EPUB 3's XHTML starts with; it's the only DTD allowed.
    assert!(nav.contains("<!DOCTYPE html>\n<html"));
    let doc = roxmltree::Document::parse_with_options(&nav, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).unwrap();
    let epub = "http://www.idpf.org/2007/ops";
    let toc = doc.descendants().find(|n| n.has_tag_name("nav") && n.attribute((epub, "type")) == Some("toc")).expect("a toc nav");
    let links: Vec<(String, String)> = toc.descendants().filter(|n| n.has_tag_name("a")).map(|a| (a.attribute("href").unwrap().to_string(), a.text().unwrap_or("").to_string())).collect();
    assert_eq!(links.len(), 3);
    assert_eq!(links[0], ("chapter-001.xhtml".to_string(), "The Lighthouse".to_string()));
    assert_eq!(links[1].1, "Tide <Table>");
    for (name, bytes) in &files {
        if name.ends_with(".xhtml") {
            let xml = String::from_utf8(bytes.clone()).unwrap();
            let doc = roxmltree::Document::parse_with_options(&xml, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).unwrap_or_else(|e| panic!("{name}: {e}"));
            let root = doc.root_element();
            assert_eq!(root.tag_name().namespace(), Some("http://www.w3.org/1999/xhtml"));
            assert_eq!(root.attribute("lang"), Some("en-GB"));
            assert!(doc.descendants().any(|n| n.has_tag_name("title") && n.text().is_some_and(|t| !t.trim().is_empty())), "{name} needs a title");
            // Ids are unique within a file.
            let mut seen = std::collections::HashSet::new();
            for n in doc.descendants().filter(|n| n.is_element()) {
                if let Some(id) = n.attribute("id") {
                    assert!(seen.insert(id.to_string()), "{name}: id {id} twice");
                }
            }
        }
    }
    let chapter = file(&files, "OEBPS/chapter-001.xhtml");
    assert!(chapter.contains("<h1>The Lighthouse</h1>") && chapter.contains("<em>boat</em>") && chapter.contains("<strong>answered</strong>"));
    assert!(chapter.contains("<blockquote>") && chapter.contains("<ul>") && chapter.contains("<p class=\"scene\">#</p>"));
    assert!(chapter.contains("&amp; rain"));
    assert!(file(&files, "OEBPS/chapter-003.xhtml").contains("THE END"));
    assert!(!chapter.contains("arrival"), "notes don't print");
    assert!(file(&files, "OEBPS/chapter-002.xhtml").contains("Tide &lt;Table&gt;"));
    // The stylesheet is double-spaced for a standard manuscript.
    assert!(file(&files, "OEBPS/style.css").contains("line-height: 2"));
}

#[test]
fn a_left_out_chapter_is_not_in_the_epub_and_the_cover_is_found_in_the_folder() {
    let mut o = options(Format::Book, Output::Epub);
    o.left_out.push("Chapters/02.md".into());
    let files = read_all(&compiled(&o).write().unwrap()).unwrap();
    assert!(files.iter().any(|f| f.0 == "OEBPS/chapter-002.xhtml"));
    assert!(!files.iter().any(|f| f.0 == "OEBPS/chapter-003.xhtml"));
    assert!(!file(&files, "OEBPS/nav.xhtml").contains("Tide"));
    let dir = std::env::temp_dir().join(format!("limoniter-cover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert!(find_cover(&dir).is_none());
    std::fs::write(dir.join("Cover.JPG"), [1, 2, 3]).unwrap();
    let cover = find_cover(&dir).unwrap();
    assert_eq!((cover.extension, cover.bytes.len()), ("jpg", 3));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------- PDF ----------

/// The content of each page of a PDF made here: its text pieces with their positions (from the page's top left).
fn pdf_pages(bytes: &[u8]) -> (Vec<Vec<(f32, f32, String)>>, String) {
    let text = String::from_utf8_lossy(bytes).into_owned();
    let mut pages = Vec::new();
    let mut at = 0;
    let re = regex::Regex::new(r"BT /F\d+ \S+ Tf \S+ \S+ \S+ rg (\S+) (\S+) Td \((.*)\) Tj ET").unwrap();
    let height: f32 = text.split("/MediaBox [0 0 ").nth(1).unwrap().split(' ').nth(1).unwrap().trim_end_matches(']').parse().unwrap();
    while let Some(start) = bytes[at..].windows(7).position(|w| w == b"stream\n") {
        let from = at + start + 7;
        let end = from + bytes[from..].windows(10).position(|w| w == b"\nendstream").unwrap();
        let ops = miniz_oxide::inflate::decompress_to_vec_zlib(&bytes[from..end]).unwrap();
        let ops = String::from_utf8_lossy(&ops).into_owned();
        let mut page = Vec::new();
        for caps in re.captures_iter(&ops) {
            page.push((caps[1].parse::<f32>().unwrap(), height - caps[2].parse::<f32>().unwrap(), caps[3].replace("\\(", "(").replace("\\)", ")")));
        }
        pages.push(page);
        at = end + 10;
    }
    (pages, text)
}

fn long_chapter(paragraphs: usize) -> Vec<String> {
    let mut lines = vec!["# Long".to_string(), String::new()];
    for n in 0..paragraphs {
        lines.push(format!("Paragraph {n}. {}", "The tide came in and went out again, over and over, while she watched from the window. ".repeat(6)));
        lines.push(String::new());
    }
    lines
}

#[test]
fn pdf_chapters_start_on_new_pages_a_third_of_the_way_down_with_the_header_on_each() {
    let o = options(Format::Standard, Output::Pdf);
    let (pages, text) = pdf_pages(&compiled(&o).write().unwrap());
    assert!(text.starts_with("%PDF-1.4"));
    assert_eq!(pages.len(), 4, "a title page and a page for each short chapter");
    // The title page: contact block, the rounded words, the title halfway down, and no header.
    let title: Vec<&str> = pages[0].iter().map(|t| t.2.as_str()).collect();
    assert!(title.contains(&"The Lighthouse Keeper") && title.contains(&"by Jane Q. Smith") && title.iter().any(|t| t.starts_with("about ")), "{title:?}");
    assert!(!title.iter().any(|t| t.contains(" / ")));
    // Every other page has the header with its own number, the last text on the first row.
    for (n, page) in pages.iter().enumerate().skip(1) {
        let header = page.iter().find(|t| t.2.contains(" / ")).unwrap_or_else(|| panic!("page {n} has no header"));
        assert_eq!(header.2, format!("Smith / THE LIGHTHOUSE KEEPER / {n}"));
        assert!(header.1 < 54.0, "half an inch down or so");
        // Right-aligned to the margin: Courier is 7.2 points a character at 12.
        assert!((header.0 + header.2.chars().count() as f32 * 7.2 - (595.28 - 72.0)).abs() < 0.1);
    }
    // Each chapter's title is the first body text of its page, a third of the way down A4.
    for (n, name) in [(1, "The Lighthouse"), (2, "Tide <Table>"), (3, "03")].iter() {
        let first = pages[*n].iter().find(|t| !t.2.contains(" / ")).unwrap();
        assert_eq!(first.2, *name);
        assert!((first.1 - (841.89 / 3.0 + 15.6)).abs() < 0.5, "{}", first.1);
        // Centred.
        let width = first.2.chars().count() as f32 * 7.2;
        assert!((first.0 + width / 2.0 - 595.28 / 2.0).abs() < 0.2);
    }
    assert!(pages[3].iter().any(|t| t.2 == "THE END"));
    assert!(text.contains("/Title"), "bookmarks are there for the chapters");
}

#[test]
fn pdf_body_is_double_spaced_with_a_half_inch_indent_and_one_inch_margins() {
    let mut sources = sample_sources();
    sources[0].lines = long_chapter(3);
    let o = options(Format::Standard, Output::Pdf);
    let (pages, _) = pdf_pages(&Compiled::build(&o, &sources).write().unwrap());
    let body: Vec<&(f32, f32, String)> = pages[1].iter().filter(|t| !t.2.contains(" / ")).collect();
    // Two consecutive lines of the paragraph are 24 points apart.
    let lines: Vec<&&(f32, f32, String)> = body.iter().filter(|t| t.2.len() > 20).collect();
    assert!(lines.len() > 5);
    for pair in lines.windows(2) {
        let gap = pair[1].1 - pair[0].1;
        assert!((gap - 24.0).abs() < 0.01 || gap > 24.0, "gap {gap}");
    }
    assert!((lines[1].1 - lines[0].1 - 24.0).abs() < 0.01);
    // The first line is indented half an inch and the second isn't.
    assert!((lines[0].0 - 108.0).abs() < 0.01 && (lines[1].0 - 72.0).abs() < 0.01, "{} {}", lines[0].0, lines[1].0);
    // Nothing is set past the right margin or below the bottom one, on any page.
    for page in &pages {
        for (x, y, text) in page {
            if !text.contains(" / ") {
                assert!(*x >= 71.9 && x + text.chars().count() as f32 * 7.2 <= 595.28 - 72.0 + 0.1, "{text:?} at {x}");
                assert!(*y <= 841.89 - 72.0, "{text:?} at {y}");
            }
        }
    }
    // A long chapter runs over to a second page, and the next chapter still starts a page of its own.
    let o = options(Format::Standard, Output::Pdf);
    sources[0].lines = long_chapter(12);
    let (pages, _) = pdf_pages(&Compiled::build(&o, &sources).write().unwrap());
    assert!(pages.len() > 5, "{}", pages.len());
    let starts: Vec<usize> = pages.iter().enumerate().filter(|(_, p)| p.iter().any(|t| t.2 == "Tide <Table>")).map(|(n, _)| n).collect();
    assert_eq!(starts.len(), 1);
    assert!(pages[starts[0]].iter().filter(|t| !t.2.contains(" / ")).count() > 1);
    assert!(!pages[starts[0] - 1].iter().any(|t| t.2 == "Tide <Table>"));
}

#[test]
fn pdf_book_is_serif_single_spaced_with_the_number_at_the_foot_and_letter_paper_is_letter() {
    let mut sources = sample_sources();
    sources[0].lines = long_chapter(2);
    let mut o = options(Format::Book, Output::Pdf);
    let bytes = Compiled::build(&o, &sources).write().unwrap();
    let (pages, text) = pdf_pages(&bytes);
    assert!(text.contains("Times-Roman") && text.contains("/MediaBox [0 0 595.28 841.89]"));
    // Justified lines are placed a word at a time: the rows are the distinct heights.
    let mut rows: Vec<f32> = pages[1].iter().map(|t| t.1).filter(|y| *y > 300.0 && *y < 780.0).collect();
    rows.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    assert!(rows.len() > 8, "{rows:?}");
    let gap = rows[3] - rows[2];
    assert!(gap > 12.0 && gap < 16.0, "single-spaced, not double: {gap}");
    let foot = pages[1].iter().find(|t| t.2 == "1").expect("a page number");
    assert!(foot.1 > 780.0, "at the foot");
    assert!(!pages[1].iter().any(|t| t.2.contains(" / ")));
    // Justified lines reach the right margin: most rows end there, the last line of a paragraph being the others.
    let reaching = rows
        .iter()
        .filter(|y| {
            let end = pages[1].iter().filter(|t| (t.1 - **y).abs() < 0.01).map(|t| t.0 + crate::pdf::text_width(&t.2, crate::pdf::Font::Serif, 11.0)).fold(0.0, f32::max);
            (end - (595.28 - 72.0)).abs() < 0.6
        })
        .count();
    assert!(reaching * 2 > rows.len(), "{reaching} of {} rows reach the margin", rows.len());
    o.paper = Paper::Letter;
    let (_, text) = pdf_pages(&Compiled::build(&o, &sources).write().unwrap());
    assert!(text.contains("/MediaBox [0 0 612 792]"));
}

#[test]
fn the_number_after_the_title_page_is_1() {
    let (pages, _) = pdf_pages(&compiled(&options(Format::Standard, Output::Pdf)).write().unwrap());
    assert!(pages[1].iter().any(|t| t.2.ends_with("KEEPER / 1")));
    let mut o = options(Format::Standard, Output::Pdf);
    o.title_page = false;
    let (pages, _) = pdf_pages(&compiled(&o).write().unwrap());
    assert_eq!(pages.len(), 3);
    assert!(pages[0].iter().any(|t| t.2.ends_with("KEEPER / 1")));
}

#[test]
fn nothing_to_compile_is_said() {
    let mut o = options(Format::Standard, Output::Pdf);
    o.left_out = sample_sources().iter().map(|s| s.rel.clone()).collect();
    assert!(compiled(&o).write().is_err());
}

#[test]
fn the_order_file_remembers_the_choices_beside_the_books_other_settings() {
    let dir = std::env::temp_dir().join(format!("limoniter-compile-keep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut ms = manuscript::Manuscript::create(&dir, "Kept").unwrap();
    assert!(ms.compile_settings().is_none());
    let mut o = options(Format::Book, Output::Epub);
    o.left_out.push("Chapters/01-chapter-one.md".into());
    ms.goals.draft = Some(5000);
    ms.set_compile_settings(o.to_json());
    ms.save().unwrap();
    let back = manuscript::Manuscript::load(&dir).unwrap();
    assert_eq!(back.goals.draft, Some(5000));
    assert_eq!(Options::from_json(back.compile_settings(), "Kept"), o);
    let _ = std::fs::remove_dir_all(&dir);
}

/// For looking at the files by eye: with `LIMONITER_COMPILE_SAMPLES` set to a folder, writes a longer book in every
/// format and file type there. Without it, does nothing.
#[test]
fn samples_for_looking_at() {
    let Some(folder) = std::env::var_os("LIMONITER_COMPILE_SAMPLES") else { return };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut sources = sample_sources();
    sources[1].lines = long_chapter(9);
    sources[2].lines = long_chapter(2);
    for format in [Format::Standard, Format::Book] {
        for output in Output::ALL {
            let mut o = options(format, output);
            if format == Format::Standard && output == Output::Pdf {
                o.face = Face::Times;
            }
            let bytes = Compiled::build(&o, &sources).write().unwrap();
            let name = format!("{}-{}.{}", if format == Format::Book { "book" } else { "standard" }, if o.face == Face::Times { "times" } else { "courier" }, output.extension());
            std::fs::write(folder.join(name), bytes).unwrap();
        }
    }
}
