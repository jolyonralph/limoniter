//! A chapter's Markdown turned into the few kinds of block a manuscript has: paragraphs, quotes, list items and scene
//! breaks, with emphasis and strong as runs. Each writer (DOCX, EPUB, PDF) turns these into its own markup. Nothing
//! here draws anything.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// A stretch of text in one style. A run that is just `"\n"` is a line break inside a paragraph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
}

impl Run {
    pub fn is_break(&self) -> bool {
        self.text == "\n"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Para(Vec<Run>),
    /// One paragraph of a block quote.
    Quote(Vec<Run>),
    /// One item of a list; `marker` is its bullet or its number with a full stop.
    Item { ordered: bool, marker: String, runs: Vec<Run> },
    /// A scene break.
    Break,
}

/// The plain words of some runs, line breaks as spaces.
#[cfg(test)]
pub fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| if r.is_break() { " " } else { r.text.as_str() }).collect()
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    runs: Vec<Run>,
    bold: u32,
    italic: u32,
    quote: u32,
    lists: Vec<Option<u64>>,
    /// The marker of the item being read, if it's in one.
    item: Option<(bool, String)>,
    /// Inside a picture, whose description isn't printed.
    picture: u32,
}

impl Builder {
    fn push(&mut self, text: &str) {
        if text.is_empty() || self.picture > 0 {
            return;
        }
        let (bold, italic) = (self.bold > 0, self.italic > 0);
        // Two spaces together (a picture or a tag taken out between them) print as one.
        let text = if self.runs.last().is_some_and(|r| r.text.ends_with(' ')) { text.trim_start_matches(' ') } else { text };
        if text.is_empty() {
            return;
        }
        match self.runs.last_mut() {
            Some(last) if last.bold == bold && last.italic == italic && !last.is_break() && text != "\n" => last.text.push_str(text),
            _ => self.runs.push(Run { text: text.to_string(), bold, italic }),
        }
    }

    fn flush(&mut self) {
        let mut runs = std::mem::take(&mut self.runs);
        // Spaces at the ends of a paragraph, or beside a line break, aren't printed.
        if let Some(first) = runs.first_mut() {
            first.text = first.text.trim_start().to_string();
        }
        if let Some(last) = runs.last_mut() {
            last.text = last.text.trim_end().to_string();
        }
        runs.retain(|r| !r.text.is_empty());
        if runs.is_empty() {
            self.item = None;
            return;
        }
        if let Some((ordered, marker)) = self.item.take() {
            self.blocks.push(Block::Item { ordered, marker, runs });
        } else if self.quote > 0 {
            self.blocks.push(Block::Quote(runs));
        } else {
            self.blocks.push(Block::Para(runs));
        }
    }
}

/// The blocks of some Markdown. Smart punctuation is on, so straight quotes become curly ones and `--` a dash, as a
/// typesetter would have them.
pub fn parse_markdown(text: &str) -> Vec<Block> {
    let mut b = Builder::default();
    let mut options = Options::empty();
    options.insert(Options::ENABLE_SMART_PUNCTUATION);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    for event in Parser::new_ext(text, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Strong => b.bold += 1,
                Tag::Emphasis => b.italic += 1,
                Tag::Heading { .. } => {
                    b.flush();
                    b.bold += 1;
                }
                Tag::BlockQuote(_) => {
                    b.flush();
                    b.quote += 1;
                }
                Tag::List(first) => {
                    b.flush();
                    b.lists.push(first);
                }
                Tag::Item => {
                    b.flush();
                    let marker = match b.lists.last_mut() {
                        Some(Some(n)) => {
                            let marker = format!("{n}.");
                            *n += 1;
                            (true, marker)
                        }
                        _ => (false, "\u{2022}".to_string()),
                    };
                    b.item = Some(marker);
                }
                Tag::Image { .. } => b.picture += 1,
                Tag::Paragraph | Tag::CodeBlock(_) | Tag::HtmlBlock => b.flush(),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Strong => b.bold = b.bold.saturating_sub(1),
                TagEnd::Emphasis => b.italic = b.italic.saturating_sub(1),
                TagEnd::Heading(_) => {
                    b.flush();
                    b.bold = b.bold.saturating_sub(1);
                }
                TagEnd::BlockQuote(_) => {
                    b.flush();
                    b.quote = b.quote.saturating_sub(1);
                }
                TagEnd::List(_) => {
                    b.flush();
                    b.lists.pop();
                }
                TagEnd::Image => b.picture = b.picture.saturating_sub(1),
                TagEnd::Paragraph | TagEnd::Item | TagEnd::CodeBlock | TagEnd::HtmlBlock => b.flush(),
                _ => {}
            },
            Event::Text(t) | Event::Code(t) => b.push(&t),
            Event::SoftBreak => b.push(" "),
            Event::HardBreak => b.push("\n"),
            Event::Rule => {
                b.flush();
                b.blocks.push(Block::Break);
            }
            // Raw HTML (and anything else Markdown has that a novel doesn't) isn't printed.
            _ => {}
        }
    }
    b.flush();
    b.blocks
}

/// A chapter's printable lines as blocks: Markdown between scene breaks, a break where the chapter has one (a line
/// of asterisks, a lone `#`, a `## ` scene heading or a rule). A break at the very start or end, or twice running, is
/// dropped.
pub fn chapter_blocks(lines: &[String]) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut scene: Vec<&str> = Vec::new();
    let mut fenced = false;
    let end_scene = |scene: &mut Vec<&str>, blocks: &mut Vec<Block>, then_break: bool| {
        let text = scene.join("\n");
        scene.clear();
        blocks.extend(parse_markdown(&text));
        if then_break {
            blocks.push(Block::Break);
        }
    };
    for line in lines {
        if crate::manuscript::fence_line(line) {
            fenced = !fenced;
        } else if !fenced && (crate::manuscript::is_break(line) || crate::manuscript::scene_heading(line).is_some()) {
            end_scene(&mut scene, &mut blocks, true);
            continue;
        }
        scene.push(line);
    }
    end_scene(&mut scene, &mut blocks, false);
    // Tidy the breaks: none first, none last, never two together.
    let mut out: Vec<Block> = Vec::with_capacity(blocks.len());
    for block in blocks {
        if block == Block::Break && matches!(out.last(), None | Some(Block::Break)) {
            continue;
        }
        out.push(block);
    }
    while out.last() == Some(&Block::Break) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    #[test]
    fn emphasis_and_strong_are_runs() {
        let blocks = parse_markdown("She said *no*, then **loudly** no.");
        let Block::Para(runs) = &blocks[0] else { panic!("{blocks:?}") };
        assert_eq!(runs.len(), 5);
        assert!(runs[1].italic && !runs[1].bold && runs[1].text == "no");
        assert!(runs[3].bold && !runs[3].italic && runs[3].text == "loudly");
    }

    #[test]
    fn quotes_lists_and_hard_breaks() {
        let blocks = parse_markdown("> To be,\n> or not.\n\n1. one\n2. two\n\n- dot\n\nroses  \nviolets");
        assert_eq!(blocks.len(), 5);
        assert!(matches!(&blocks[0], Block::Quote(r) if plain(r) == "To be, or not."));
        assert!(matches!(&blocks[1], Block::Item { ordered: true, marker, .. } if marker == "1."));
        assert!(matches!(&blocks[2], Block::Item { ordered: true, marker, .. } if marker == "2."));
        assert!(matches!(&blocks[3], Block::Item { ordered: false, .. }));
        let Block::Para(runs) = &blocks[4] else { panic!() };
        assert!(runs.iter().any(Run::is_break));
    }

    #[test]
    fn smart_punctuation_makes_curly_quotes() {
        let blocks = parse_markdown("\"Hello,\" he said -- and left...");
        let Block::Para(runs) = &blocks[0] else { panic!() };
        let text = plain(runs);
        assert!(text.starts_with('\u{201C}') && text.contains('\u{2013}') && text.ends_with('\u{2026}'), "{text}");
    }

    #[test]
    fn scene_breaks_come_from_asterisks_hashes_and_scene_headings() {
        let blocks = chapter_blocks(&lines("One.\n\n* * *\n\nTwo.\n\n#\n\nThree.\n\n## A place\n\nFour."));
        let kinds: Vec<bool> = blocks.iter().map(|b| *b == Block::Break).collect();
        assert_eq!(kinds, [false, true, false, true, false, true, false]);
    }

    #[test]
    fn breaks_at_the_ends_or_doubled_are_dropped_and_code_is_left_alone() {
        let blocks = chapter_blocks(&lines("## First scene\n\nOne.\n\n***\n\n***\n\nTwo.\n\n```\n***\n```\n\n#"));
        assert_eq!(blocks.iter().filter(|b| **b == Block::Break).count(), 1);
        assert_eq!(blocks.len(), 4, "{blocks:?}");
    }

    #[test]
    fn html_and_pictures_are_not_printed() {
        let blocks = parse_markdown("Look ![a cat](cat.png) <b>here</b>.");
        let Block::Para(runs) = &blocks[0] else { panic!() };
        assert_eq!(plain(runs), "Look here.");
    }
}
