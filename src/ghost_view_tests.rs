use super::*;
use crate::ghost::tests_support::{serve, serve_with};
use crate::ghost::{Config, LocalKind, Source};
use crate::text_buffer::TextBuffer;
use crate::views::{ClipState, Pane, ViewOptions, ViewState, text_pane};
use eframe::egui::{Modifiers, Pos2, RawInput};

/// The text view with no window, as the real one is drawn, with AI completion pointed at a fake server.
struct Bench {
    ctx: egui::Context,
    time: f64,
    buffer: TextBuffer,
    state: ViewState,
    clip: ClipState,
    options: ViewOptions,
    /// Lines to show alone, as a filtered view does.
    filter: Option<Vec<usize>>,
    drawn: Vec<String>,
    /// The same texts with where each was drawn down the screen.
    placed: Vec<(String, f32)>,
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

fn texts(shape: &egui::epaint::Shape, into: &mut Vec<String>) {
    match shape {
        egui::epaint::Shape::Text(t) => into.push(t.galley.text().to_string()),
        egui::epaint::Shape::Vec(list) => list.iter().for_each(|s| texts(s, into)),
        _ => {}
    }
}

fn placed(shape: &egui::epaint::Shape, into: &mut Vec<(String, f32)>) {
    match shape {
        egui::epaint::Shape::Text(t) => into.push((t.galley.text().to_string(), t.pos.y)),
        egui::epaint::Shape::Vec(list) => list.iter().for_each(|s| placed(s, into)),
        _ => {}
    }
}

impl Bench {
    /// How far down the screen a text was drawn, if it was (the first with exactly these words).
    fn y_of(&self, words: &str) -> Option<f32> {
        self.placed.iter().find(|(text, _)| text == words).map(|(_, y)| *y)
    }

    /// The caret on the end of a line, with no selection.
    fn put_caret(&mut self, line: usize) {
        let end = self.buffer.line(line).chars().count();
        self.buffer.move_caret(line, end, false);
    }

    /// With the next edit off, so the only questions the fake server hears are the completion's own.
    fn new(source: &str, server: &str) -> Bench {
        Bench::build(source, server, false)
    }

    fn new_next(source: &str, server: &str) -> Bench {
        Bench::build(source, server, true)
    }

    fn build(source: &str, server: &str, next_edit: bool) -> Bench {
        let mut buffer = TextBuffer::default();
        buffer.set_content(source.lines().map(str::to_string).collect());
        let mut state = ViewState::default();
        state.ghost.scope = Some(Scope { name: "main.rs".into(), language: "Rust".into(), path: None, tabs: Vec::new() });
        state.ghost.config = Some(Config { enabled: true, source: Source::Local, local_kind: LocalKind::Ollama, local_url: server.to_string(), delay_ms: 50, next_edit, ..Config::default() });
        let last = buffer.line_count() - 1;
        let end = buffer.line(last).chars().count();
        buffer.move_caret(last, end, false);
        let mut bench = Bench { ctx: egui::Context::default(), time: 0.0, buffer, state, clip: ClipState::default(), options: ViewOptions::default(), filter: None, drawn: Vec::new(), placed: Vec::new() };
        bench.frame(Vec::new());
        bench
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 600.0))), time: Some(self.time), predicted_dt: 1.0 / 60.0, events, ..Default::default() };
        let (buffer, state, clip, options) = (&mut self.buffer, &mut self.state, &mut self.clip, self.options);
        let pane = Pane { filter: self.filter.as_deref().map(crate::views::Shown::Lines), ..Pane::default() };
        let mut output = self.ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                text_pane(ui, buffer, state, clip, options, true, pane);
            });
        });
        self.drawn.clear();
        self.placed.clear();
        for clipped in &output.shapes {
            texts(&clipped.shape, &mut self.drawn);
            placed(&clipped.shape, &mut self.placed);
        }
        // There's no screen here, so the drawing that would go to it is discarded.
        output.textures_delta.clear();
    }

    /// Shows `text` as the suggestion at the caret, as if the server had said it.
    fn show(&mut self, text: &str) {
        let tail = tail_at(&self.buffer);
        self.state.ghost.shown = Some(Shown { line: self.buffer.caret_line, col: self.buffer.caret_col, version: self.buffer.version(), text: text.to_string(), tail });
        self.state.ghost.asked = Some(self.buffer.version());
        self.frame(Vec::new());
    }

    fn type_text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.to_string())]);
    }

    /// Frames until the pause is over and an answer has come back, or the time is up.
    fn wait_for_ghost(&mut self) -> Option<String> {
        for _ in 0..600 {
            self.frame(Vec::new());
            if let Some(text) = self.state.ghost.offered() {
                return Some(text.to_string());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }

    fn line(&self, n: usize) -> String {
        self.buffer.line(n).to_string()
    }
}

use std::time::Duration;

fn reply(text: &str) -> (u16, String) {
    (200, serde_json::json!({"response": text}).to_string())
}

#[test]
fn after_a_pause_the_answer_shows_in_grey_after_the_cursor_and_tab_takes_it_all_as_one_undo() {
    let (url, asked, server) = serve(vec![reply("1 + 2;")]);
    let mut bench = Bench::new("fn main() {\n    let x =", &url);
    bench.frame(Vec::new());
    assert!(asked.lock().unwrap().is_empty(), "nothing is asked until something is typed");
    bench.type_text(" ");
    assert_eq!(bench.wait_for_ghost().as_deref(), Some("1 + 2;"));
    server.join().unwrap();
    let body: serde_json::Value = serde_json::from_str(&asked.lock().unwrap()[0].body).unwrap();
    assert_eq!(body["prompt"], "fn main() {\n    let x = ");
    assert!(bench.drawn.iter().any(|t| t == "1 + 2;"), "drawn in the editor: {:?}", bench.drawn);
    assert_eq!(bench.line(1), "    let x = ", "the grey text isn't in the file");
    bench.frame(vec![key(Key::Tab, Modifiers::NONE)]);
    assert_eq!(bench.line(1), "    let x = 1 + 2;");
    assert!(bench.state.ghost.offered().is_none());
    bench.buffer.undo();
    assert_eq!(bench.line(1), "    let x = ", "taking it is one Undo, back to what was typed");
}

#[test]
fn ctrl_right_takes_a_word_and_the_rest_stays() {
    let (url, _, server) = serve(vec![reply("foo(bar, baz);")]);
    let mut bench = Bench::new("let y =", &url);
    bench.type_text(" ");
    assert!(bench.wait_for_ghost().is_some());
    server.join().unwrap();
    bench.frame(vec![key(Key::ArrowRight, Modifiers::CTRL)]);
    assert_eq!(bench.line(0), "let y = foo");
    assert_eq!(bench.state.ghost.offered(), Some("(bar, baz);"));
    bench.frame(vec![key(Key::ArrowRight, Modifiers::CTRL)]);
    assert_eq!(bench.line(0), "let y = foo(");
    assert_eq!(bench.state.ghost.offered(), Some("bar, baz);"));
}

#[test]
fn escape_drops_it_and_it_isnt_asked_for_again_until_something_is_typed() {
    let (url, asked, server) = serve(vec![reply("abc"), reply("abcd")]);
    let mut bench = Bench::new("x", &url);
    bench.type_text(" ");
    assert_eq!(bench.wait_for_ghost().as_deref(), Some("abc"));
    bench.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(bench.state.ghost.offered().is_none());
    for _ in 0..40 {
        bench.frame(Vec::new());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(bench.state.ghost.offered().is_none());
    assert_eq!(asked.lock().unwrap().len(), 1);
    bench.type_text("y");
    assert_eq!(bench.wait_for_ghost().as_deref(), Some("abcd"));
    server.join().unwrap();
    assert_eq!(bench.line(0), "x y", "Escape took nothing");
}

#[test]
fn typing_what_it_says_keeps_the_rest_showing_and_anything_else_drops_it() {
    let (url, asked, server) = serve(vec![reply("hello world")]);
    let mut bench = Bench::new("say", &url);
    bench.type_text(" ");
    assert!(bench.wait_for_ghost().is_some());
    server.join().unwrap();
    bench.type_text("hel");
    assert_eq!(bench.state.ghost.offered(), Some("lo world"));
    bench.type_text("lo");
    assert_eq!(bench.state.ghost.offered(), Some(" world"));
    bench.type_text("!");
    assert!(bench.state.ghost.offered().is_none(), "typing something else drops it");
    assert_eq!(bench.line(0), "say hello!");
    assert_eq!(asked.lock().unwrap().len(), 1, "keeping on typing it asked nothing more");
}

#[test]
fn the_lists_of_words_take_tab_first_and_a_selection_hides_it() {
    let (url, _, server) = serve(vec![reply("tail")]);
    let mut bench = Bench::new("head", &url);
    bench.type_text(" ");
    assert!(bench.wait_for_ghost().is_some());
    server.join().unwrap();
    // With the list open the key isn't the ghost's.
    let mut ghost = std::mem::take(&mut bench.state.ghost);
    assert!(!key_used(&mut bench.buffer, &mut ghost, true), "the list of words has Tab");
    assert_eq!(bench.line(0), "head ");
    // A selection means the caret isn't simply at the end of what's written.
    bench.buffer.select_all();
    assert!(!key_used(&mut bench.buffer, &mut ghost, false));
    bench.state.ghost = ghost;
}

fn key_used(buffer: &mut TextBuffer, ghost: &mut Ghost, list_open: bool) -> bool {
    super::key(buffer, ghost, list_open, &key(Key::Tab, Modifiers::NONE))
}

#[test]
fn an_answer_for_where_the_cursor_was_is_not_shown_after_it_moved_on() {
    let (url, asked, server) = serve(vec![reply("OLD"), reply("NEW")]);
    let mut bench = Bench::new("a", &url);
    bench.type_text("b");
    // Run to the moment the first request goes out, then type again before its answer is read.
    let mut sent = false;
    for _ in 0..200 {
        bench.frame(Vec::new());
        if bench.state.ghost.waiting.is_some() {
            sent = true;
            break;
        }
    }
    assert!(sent);
    bench.type_text("c");
    assert_ne!(bench.state.ghost.offered(), Some("OLD"));
    let shown = bench.wait_for_ghost();
    server.join().unwrap();
    assert_eq!(shown.as_deref(), Some("NEW"));
    assert_eq!(asked.lock().unwrap().len(), 2);
}

#[test]
fn it_only_asks_at_the_end_of_a_line_and_never_where_it_isnt_allowed() {
    let (url, asked, _server) = serve(vec![reply("never")]);
    let mut bench = Bench::new("let a = (1);", &url);
    bench.buffer.move_caret(0, 9, false);
    bench.type_text("2");
    for _ in 0..60 {
        bench.frame(Vec::new());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(asked.lock().unwrap().is_empty(), "the cursor is in the middle of a line");
    // Not allowed here (read-only, a secrets file, Vim's normal mode...): the window gives the view no scope.
    bench.buffer.move_caret(0, 12, false);
    bench.state.ghost.scope = None;
    bench.type_text(" ");
    for _ in 0..60 {
        bench.frame(Vec::new());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(asked.lock().unwrap().is_empty());
    assert!(bench.state.ghost.offered().is_none());
}

#[test]
fn off_it_asks_nothing_and_draws_nothing() {
    let (url, asked, _server) = serve(vec![reply("never")]);
    let mut bench = Bench::new("x", &url);
    bench.state.ghost.config.as_mut().unwrap().enabled = false;
    bench.type_text(" ");
    for _ in 0..60 {
        bench.frame(Vec::new());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(asked.lock().unwrap().is_empty());
}

#[test]
fn a_server_that_isnt_there_is_said_in_the_mark_and_typing_goes_on() {
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", closed.local_addr().unwrap().port());
    drop(closed);
    let mut bench = Bench::new("x", &url);
    bench.type_text(" ");
    for _ in 0..600 {
        bench.frame(Vec::new());
        if matches!(bench.state.ghost.mark, Mark::Error(_)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let Mark::Error(why) = bench.state.ghost.mark.clone() else { panic!("{:?}", bench.state.ghost.mark) };
    assert!(why.contains("No server is answering"), "{why}");
    bench.type_text("y");
    assert_eq!(bench.line(0), "x y");
}

#[test]
fn an_answer_of_several_lines_is_taken_whole_and_drawn_over_the_rows_below() {
    let (url, _, server) = serve(vec![reply("{\n\tprintln!(\"hi\");\n}")]);
    let mut bench = Bench::new("fn main()", &url);
    bench.type_text(" ");
    assert!(bench.wait_for_ghost().is_some());
    server.join().unwrap();
    assert!(bench.drawn.iter().any(|t| t == "{") && bench.drawn.iter().any(|t| t.contains("println!") && !t.contains('\t')), "{:?}", bench.drawn);
    bench.frame(vec![key(Key::Tab, Modifiers::NONE)]);
    assert_eq!(bench.buffer.line_count(), 3);
    assert_eq!(bench.line(0), "fn main() {");
    assert_eq!(bench.line(2), "}");
}

#[test]
fn it_is_never_asked_for_a_secrets_file_by_the_window_rules() {
    // The rule the window applies: the names alone settle it, before anything is read or sent.
    assert!(crate::ghost::looks_secret(".env"));
}

#[test]
fn after_an_edit_the_same_change_elsewhere_is_marked_and_tab_goes_there_then_makes_it() {
    // The cursor is before a closing bracket, so a completion is asked for too (and given nothing); the question
    // about the next edit gets a line.
    let (url, asked, server) = serve_with(2, |asked| {
        if asked.line.contains("/api/chat") {
            (200, serde_json::json!({"message": {"content": "{\"line\": 3, \"new\": \"call(2, true)\"}"}}).to_string())
        } else {
            (200, serde_json::json!({"response": ""}).to_string())
        }
    });
    let mut bench = Bench::new_next("call(1)\nother\ncall(2)\nend", &url);
    bench.buffer.move_caret(0, 7, false);
    // The first call gets its new argument.
    bench.buffer.move_caret(0, 6, false);
    bench.type_text(", true");
    let mut marked = false;
    for _ in 0..600 {
        bench.frame(Vec::new());
        if bench.state.ghost.next_line() == Some(2) {
            marked = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(marked, "the next edit is suggested for the third line");
    // The completion may be asked for before or after; the server isn't waited for, as it may still be waiting for it.
    drop(server);
    let chat = asked.lock().unwrap().iter().find(|a| a.line.contains("/api/chat")).unwrap().body.clone();
    assert!(chat.contains("+ call(1, true)") && chat.contains("3: call(2)"), "the diff and the numbered file went: {chat}");
    assert!(bench.drawn.iter().any(|t| t.contains("call(2, true)") && t.contains("Tab")), "the change is shown as a hint: {:?}", bench.drawn);
    // The first Tab only goes there.
    bench.frame(vec![key(Key::Tab, Modifiers::NONE)]);
    assert_eq!((bench.buffer.caret_line, bench.line(2)), (2, "call(2)".to_string()));
    // The second makes the change, as one Undo.
    bench.frame(vec![key(Key::Tab, Modifiers::NONE)]);
    assert_eq!(bench.line(2), "call(2, true)");
    assert!(bench.state.ghost.next_line().is_none());
    bench.buffer.undo();
    assert_eq!(bench.line(2), "call(2)");
}

#[test]
fn a_next_edit_is_dropped_by_escape_or_by_more_typing_and_off_it_is_never_asked() {
    let (url, _, server) = serve_with(2, |asked| if asked.line.contains("/api/chat") { (200, serde_json::json!({"message": {"content": "{\"line\": 2, \"new\": \"b!\"}"}}).to_string()) } else { (200, serde_json::json!({"response": ""}).to_string()) });
    let mut bench = Bench::new_next("a\nb", &url);
    bench.buffer.move_caret(0, 1, false);
    bench.type_text("!");
    for _ in 0..600 {
        bench.frame(Vec::new());
        if bench.state.ghost.next_line().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    server.join().unwrap();
    assert_eq!(bench.state.ghost.next_line(), Some(1));
    bench.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(bench.state.ghost.next_line().is_none());
    assert_eq!(bench.line(0), "a!", "Escape changed nothing");

    let (url, asked, _server) = serve(vec![]);
    let mut off = Bench::new("a\nb", &url);
    off.buffer.move_caret(0, 1, false);
    off.type_text("!");
    for _ in 0..60 {
        off.frame(Vec::new());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(off.state.ghost.next_line().is_none());
    assert!(asked.lock().unwrap().iter().all(|a| !a.line.contains("/api/chat")));
}

#[test]
fn a_several_line_answer_pushes_the_lines_below_down_and_they_come_back() {
    let (url, _, server) = serve(vec![reply("{\n    one;\n    two;\n}")]);
    let mut bench = Bench::new("fn main()\nsecond\nthird", &url);
    bench.put_caret(0);
    bench.frame(Vec::new());
    let (second, third) = (bench.y_of("second").unwrap(), bench.y_of("third").unwrap());
    let step = third - second;
    bench.type_text(" ");
    assert!(bench.wait_for_ghost().is_some());
    server.join().unwrap();
    bench.frame(Vec::new());
    // The answer has three lines after the first, so the real lines are three rows lower.
    assert!((bench.y_of("second").unwrap() - second - 3.0 * step).abs() < 0.5, "{:?}", bench.placed);
    assert!((bench.y_of("third").unwrap() - third - 3.0 * step).abs() < 0.5);
    assert!(bench.drawn.iter().any(|t| t == "    one;"));
    // The line numbers skip the grey rows: 1, then 2 and 3 three rows further down.
    let (two, three) = (bench.y_of("2").unwrap(), bench.y_of("3").unwrap());
    assert!((three - two - step).abs() < 0.5 && two > bench.y_of("1").unwrap() + 3.5 * step, "{:?}", bench.placed);
    assert!(bench.y_of("4").is_none() && bench.y_of("5").is_none());
    // A click on the row of "second" lands on that line, and the grey text goes.
    let click = Pos2::new(120.0, bench.y_of("second").unwrap() + 4.0);
    bench.frame(vec![Event::PointerMoved(click), Event::PointerButton { pos: click, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    bench.frame(vec![Event::PointerButton { pos: click, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    assert_eq!(bench.buffer.caret_line, 1);
}

#[test]
fn tab_and_escape_close_the_gap_again() {
    for take in [true, false] {
        let (url, _, server) = serve(vec![reply("{\n    one;\n}")]);
        let mut bench = Bench::new("fn main()\nsecond", &url);
        bench.put_caret(0);
        bench.frame(Vec::new());
        let before = bench.y_of("second").unwrap();
        bench.type_text(" ");
        assert!(bench.wait_for_ghost().is_some());
        server.join().unwrap();
        bench.frame(Vec::new());
        assert!(bench.y_of("second").unwrap() > before + 1.0);
        bench.frame(vec![key(if take { Key::Tab } else { Key::Escape }, Modifiers::NONE)]);
        bench.frame(Vec::new());
        if take {
            // The lines are real now: "second" is the line after the answer's three.
            assert_eq!(bench.line(3), "second");
            assert!(bench.y_of("second").unwrap() > before + 1.0);
        } else {
            assert!((bench.y_of("second").unwrap() - before).abs() < 0.5, "{:?}", bench.placed);
            assert!(bench.state.ghost.offered().is_none());
        }
    }
}

// ---- Word wrap, filtered views and the middle of a line (wrapghost26) ----

fn rows_of(layout: &Layout) -> Vec<(String, usize)> {
    layout.rows.iter().map(|r| (r.text.clone(), r.grey)).collect()
}

#[test]
fn grey_text_breaks_into_rows_as_real_text_does() {
    // Three cells already used on a row of ten: "one " fits, and "two" would run past the end, so it goes below.
    let layout = layout_of("one two three four", "", 3, Some(10), 4);
    assert_eq!(rows_of(&layout), [("one ".to_string(), 4), ("two three ".to_string(), 10), ("four".to_string(), 4)]);
    assert_eq!(layout.extra_rows(), 2);
    // A word that is wider than the row is split.
    let layout = layout_of("abcdefghijklmnop", "", 0, Some(6), 4);
    assert_eq!(layout.rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["abcdef", "ghijkl", "mnop"]);
    // The cursor at the very end of a row: the first grey row is empty and the text starts the next row.
    let layout = layout_of("word", "", 6, Some(6), 4);
    assert_eq!(rows_of(&layout), [(String::new(), 0), ("word".to_string(), 4)]);
    // Without wrapping, each line of the answer is one row however long.
    assert_eq!(layout_of("a\n\tb", "", 99, None, 2).rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["a", "  b"]);
}

#[test]
fn the_rest_of_the_line_follows_the_last_grey_line() {
    let one = layout_of("arg", ")", 4, None, 4);
    assert_eq!(rows_of(&one), [("arg)".to_string(), 3)]);
    assert!(one.moves_rest);
    let several = layout_of("x,\n    y", ");", 4, None, 4);
    assert_eq!(rows_of(&several), [("x,".to_string(), 2), ("    y);".to_string(), 5)]);
    // The rest wraps with the grey text before it, and stays in its own colour.
    let wrapped = layout_of("abcd", "efgh", 0, Some(6), 4);
    assert_eq!(rows_of(&wrapped), [("abcdef".to_string(), 4), ("gh".to_string(), 0)]);
    assert!(!layout_of("arg", "", 4, None, 4).moves_rest);
}

#[test]
fn mid_line_text_is_wanted_before_closing_characters_unless_the_setting_says_always() {
    let mut buffer = TextBuffer::default();
    buffer.set_content(vec!["foo()".into(), "foo(bar)".into(), "foo(bar);  ".into(), "let x = y".into()]);
    let closing = Config::default();
    let always = Config { mid_line_always: true, ..Config::default() };
    let at = |buffer: &mut TextBuffer, line: usize, col: usize| buffer.move_caret(line, col, false);
    at(&mut buffer, 0, 4);
    assert!(wanted_here(&buffer, &closing), "between brackets");
    at(&mut buffer, 1, 4);
    assert!(!wanted_here(&buffer, &closing), "before a word");
    assert!(wanted_here(&buffer, &always));
    at(&mut buffer, 2, 7);
    assert!(wanted_here(&buffer, &closing), "before a bracket and a semicolon, spaces after");
    at(&mut buffer, 3, 8);
    assert!(!wanted_here(&buffer, &closing), "before a word");
    assert!(wanted_here(&buffer, &Config::from_text(&always.to_text())), "the setting is saved");
}

#[test]
fn with_word_wrap_the_grey_text_wraps_and_the_lines_below_move_down() {
    let mut bench = Bench::new("fn main()\nsecond", "http://127.0.0.1:1");
    bench.options.word_wrap = true;
    bench.put_caret(0);
    bench.frame(Vec::new());
    let second = bench.y_of("second").unwrap();
    let step = {
        let one = bench.y_of("1").unwrap();
        bench.y_of("2").unwrap() - one
    };
    let width = bench.state.wrap_width.expect("wrapped");
    let text = " word".repeat(width / 2);
    bench.show(&text);
    let layout = bench.state.ghost.layout(&bench.buffer, 9, Some(width), 4, true).unwrap();
    assert!(layout.extra_rows() >= 2, "{layout:?}");
    assert!(layout.rows.iter().all(|r| r.text.chars().count() <= width));
    bench.frame(Vec::new());
    let moved = bench.y_of("second").unwrap() - second;
    assert!((moved - layout.extra_rows() as f32 * step).abs() < 0.5, "moved {moved}, step {step}, rows {}", layout.extra_rows());
    assert!(bench.drawn.iter().any(|t| t.trim() == "word word" || t.starts_with(" word")), "{:?}", bench.drawn);
    // Escape closes the gap again.
    bench.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    bench.frame(Vec::new());
    assert!((bench.y_of("second").unwrap() - second).abs() < 0.5);
}

#[test]
fn in_a_filtered_view_the_rows_below_are_pushed_down_not_hidden() {
    let mut bench = Bench::new("one\nhidden\ntwo\nthree", "http://127.0.0.1:1");
    bench.filter = Some(vec![0, 2, 3]);
    bench.put_caret(0);
    bench.frame(Vec::new());
    let (two, three) = (bench.y_of("two").unwrap(), bench.y_of("three").unwrap());
    bench.show("{\n    inner;\n}");
    assert!(bench.drawn.iter().any(|t| t == "    inner;"), "{:?}", bench.drawn);
    let step = three - two;
    assert!((bench.y_of("two").unwrap() - two - 2.0 * step).abs() < 0.5, "two rows of grey text push it down");
    assert!((bench.y_of("three").unwrap() - three - 2.0 * step).abs() < 0.5);
    assert!(bench.drawn.iter().all(|t| t != "hidden"));
}

#[test]
fn a_suggestion_in_the_middle_of_a_line_goes_before_the_rest_and_tab_takes_it() {
    let mut bench = Bench::new("foo()\nnext", "http://127.0.0.1:1");
    bench.buffer.move_caret(0, 4, false);
    bench.frame(Vec::new());
    bench.show("arg");
    // The grey words and the line's own rest are drawn after them, each in its own colour.
    assert!(bench.drawn.iter().any(|t| t == "arg") && bench.drawn.iter().any(|t| t == ")"), "{:?}", bench.drawn);
    // Typing what it says keeps the rest showing, with the same tail.
    bench.type_text("a");
    assert_eq!(bench.state.ghost.offered(), Some("rg"));
    // Typing something else, or changing what follows, drops it.
    bench.frame(vec![key(Key::Tab, Modifiers::NONE)]);
    assert_eq!(bench.line(0), "foo(arg)");
    assert_eq!(bench.buffer.caret_col, 7);
    assert!(bench.state.ghost.offered().is_none());
    bench.buffer.move_caret(0, 4, false);
    bench.frame(Vec::new());
    bench.show("zz");
    bench.type_text("q");
    assert!(bench.state.ghost.offered().is_none(), "what was typed isn't what it said");
}

#[test]
fn several_lines_in_the_middle_of_a_line_put_the_rest_after_the_last_grey_line() {
    let mut bench = Bench::new("call()\nnext", "http://127.0.0.1:1");
    bench.buffer.move_caret(0, 5, false);
    bench.frame(Vec::new());
    let next = bench.y_of("next").unwrap();
    bench.show("\n    a,\n    b\n");
    let step = bench.y_of("    b").unwrap() - bench.y_of("    a,").unwrap();
    assert!((bench.y_of("next").unwrap() - next - 3.0 * step).abs() < 0.5, "{:?}", bench.placed);
    // The line's own ")" is drawn on the last grey row, level with the grey words before it.
    let last = bench.state.ghost.layout(&bench.buffer, 5, None, 4, true).unwrap();
    assert_eq!(last.rows.last().unwrap().text, ")");
    assert_eq!(last.rows.last().unwrap().grey, 0);
    assert!(bench.drawn.iter().any(|t| t == ")"));
    bench.frame(vec![key(Key::Tab, Modifiers::NONE)]);
    assert_eq!(bench.line(0), "call(");
    assert_eq!(bench.line(2), "    b");
    assert_eq!(bench.line(3), ")");
}
