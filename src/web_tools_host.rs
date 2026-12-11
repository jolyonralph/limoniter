//! The window's side of Tools, Web: the shadow builder, the easing curve builder, CSS units and palette from a colour.
//! Each is a window kept open beside the text, putting what it writes at the cursor, in a file or on the clipboard.
//! What each holds is in `web_tools_ui` and the modules it draws from.

use super::*;
use crate::web_tools_ui::{Asked, EasingTool, PaletteTool, ShadowTool, UnitsTool};

/// Something Tools, Web opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebTool {
    Shadow,
    Easing,
    Units,
    Palette,
}

/// The windows, while they're open.
#[derive(Default)]
pub(super) struct WebTools {
    pub shadow: Option<Box<ShadowTool>>,
    pub easing: Option<Box<EasingTool>>,
    pub units: Option<Box<UnitsTool>>,
    pub palette: Option<Box<PaletteTool>>,
    /// What the windows remember, read from `web-tools.txt` when first needed.
    pub memory: Option<crate::web_memory::Memory>,
}

/// One window: draws the tool in a box that scrolls if the screen is short, and says if it's still open.
fn show<T>(ctx: &Context, mut tool: Box<T>, title: &str, pos: [f32; 2], draw: impl FnOnce(&mut T, &mut egui::Ui) -> Option<Asked>) -> (Box<T>, bool, Option<Asked>) {
    let mut open = true;
    let mut asked = None;
    crate::fit::Dialog::new(crate::i18n::tr(title)).open(&mut open).resizable(false).default_pos(pos).show(ctx, |ui| {
        egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 110.0).max(240.0)).auto_shrink([true, true]).show(ui, |ui| {
            asked = draw(&mut tool, ui);
        });
    });
    (tool, open, asked)
}

/// How a table of these values is best held: the smallest size they fit, signed if any are below zero.
fn table_shape(values: &[i64]) -> (crate::table_gen::Size, bool) {
    use crate::table_gen::Size;
    let (low, high) = (values.iter().copied().min().unwrap_or(0), values.iter().copied().max().unwrap_or(0));
    let signed = low < 0;
    for size in [Size::Byte, Size::Word, Size::Long] {
        let (a, b) = size.range(signed);
        if low >= a && high <= b {
            return (size, signed);
        }
    }
    (Size::Long, signed)
}

impl Limoniter {
    pub(super) fn open_web_tool(&mut self, tool: WebTool) {
        match tool {
            WebTool::Shadow => {
                let memory = self.web_memory();
                let tool = Box::new(ShadowTool::recalled(memory));
                self.demo_tools.web.shadow.get_or_insert(tool);
            }
            WebTool::Easing => {
                let memory = self.web_memory();
                let tool = Box::new(EasingTool::recalled(memory));
                self.demo_tools.web.easing.get_or_insert(tool);
            }
            WebTool::Units => {
                let memory = self.web_memory();
                let tool = Box::new(UnitsTool::recalled(memory));
                self.demo_tools.web.units.get_or_insert(tool);
            }
            WebTool::Palette => self.open_palette_tool(None),
        }
    }

    /// The palette window, for a colour when given (the colour picker's button).
    pub(super) fn open_palette_tool(&mut self, base: Option<crate::colour_picker::Rgb>) {
        let memory = self.web_memory();
        let remembered = Box::new(PaletteTool::recalled(memory));
        let tool = self.demo_tools.web.palette.get_or_insert(remembered);
        if let Some(rgb) = base {
            tool.set_base(rgb);
        }
    }

    /// What the web tools remember between runs, read from its file the first time.
    pub(super) fn web_memory(&mut self) -> &mut crate::web_memory::Memory {
        self.demo_tools.web.memory.get_or_insert_with(crate::web_memory::Memory::load)
    }

    /// Notes what the open windows hold and writes it down if it changed. Not while a mouse button is down (a drag
    /// changes things every frame), and not in a screenshot run, which mustn't touch the person's notes.
    fn remember_web_tools(&mut self, ctx: &Context, closing: bool) {
        if self.screenshot.is_some() {
            return;
        }
        let web = &mut self.demo_tools.web;
        let Some(memory) = web.memory.as_mut() else { return };
        if let Some(t) = &web.shadow {
            t.remember(memory);
        }
        if let Some(t) = &web.easing {
            t.remember(memory);
        }
        if let Some(t) = &web.units {
            t.remember(memory);
        }
        if let Some(t) = &web.palette {
            t.remember(memory);
        }
        if let Some(t) = &self.regex_tester {
            t.remember(memory);
        }
        if closing || !ctx.input(|i| i.pointer.any_down()) {
            memory.save_if_changed();
        }
    }

    /// The length at the cursor, read into the units window.
    fn take_length(&mut self, tool: &mut UnitsTool) {
        tool.taken = None;
        tool.message.clear();
        if self.no_file() || self.docs[self.active].hex_mode {
            tool.message = crate::i18n::tr("Open the source with the length in it, with the cursor on it.").to_string();
            return;
        }
        let (line, caret) = self.docs[self.active].text.caret_char_position();
        let text = self.docs[self.active].text.line(line).to_string();
        match crate::css_units::value_at(&text, caret) {
            Some((from, to, value, unit)) => {
                tool.input = crate::css_units::write(value, unit);
                tool.unit = unit;
                tool.taken = Some((line, from, to));
            }
            None => tool.message = crate::i18n::tr("No length with a unit, such as 12px, is under the cursor.").to_string(),
        }
    }

    /// Text where a length was taken from, or at the cursor.
    fn put_length(&mut self, tool: &mut UnitsTool, text: &str) {
        match tool.taken {
            Some((line, from, _)) if !self.no_file() && !self.docs[self.active].hex_mode && !self.docs[self.active].text.read_only && line < self.docs[self.active].text.line_count() && self.docs[self.active].text.line(line).chars().count() >= from => {
                let doc = &mut self.docs[self.active];
                let to = tool.taken.map_or(from, |t| t.2).min(doc.text.line(line).chars().count());
                doc.text.begin_undo_group(false);
                doc.text.set_selection((line, from), (line, to), false);
                doc.text.type_text(text);
                doc.text.end_undo_group();
                tool.taken = Some((line, from, from + text.chars().count()));
            }
            _ => self.insert_from_tool("Code, Developer tools, Web", text),
        }
    }

    /// The numbers of an easing curve, in the language of the file in front.
    fn put_table(&mut self, values: &[i64]) {
        let form = if self.no_file() { None } else { crate::table_gen::Form::for_language(&self.docs[self.active].language_name()) }.unwrap_or_default();
        let (size, signed) = table_shape(values);
        let base = if signed { crate::table_gen::Base::Decimal } else { crate::table_gen::Base::Hex };
        let text = crate::table_gen::write(values, size, signed, base, 8, "ease", form);
        self.insert_from_tool("Easing curve builder", &format!("{text}\n"));
    }

    pub(super) fn web_tools_windows(&mut self, ctx: &Context) {
        let mut closing = false;
        if let Some(tool) = self.demo_tools.web.shadow.take() {
            let (tool, open, asked) = show(ctx, tool, "Shadow builder", [100.0, 50.0], ShadowTool::draw);
            self.web_asked(ctx, asked, "Shadow builder");
            if open {
                self.demo_tools.web.shadow = Some(tool);
            } else {
                // A window being closed is noted one last time.
                if let Some(memory) = self.demo_tools.web.memory.as_mut() {
                    tool.remember(memory);
                }
                closing = true;
            }
        }
        if let Some(tool) = self.demo_tools.web.easing.take() {
            let (tool, open, asked) = show(ctx, tool, "Easing curve builder", [120.0, 60.0], EasingTool::draw);
            if let Some(Asked::Table(values)) = &asked {
                self.put_table(values);
            } else {
                self.web_asked(ctx, asked, "Easing curve builder");
            }
            if open {
                self.demo_tools.web.easing = Some(tool);
            } else {
                if let Some(memory) = self.demo_tools.web.memory.as_mut() {
                    tool.remember(memory);
                }
                closing = true;
            }
        }
        if let Some(tool) = self.demo_tools.web.units.take() {
            let (mut tool, open, asked) = show(ctx, tool, "CSS units", [140.0, 70.0], UnitsTool::draw);
            match asked {
                Some(Asked::TakeValue) => self.take_length(&mut tool),
                Some(Asked::PutIn(text)) => self.put_length(&mut tool, &text),
                other => self.web_asked(ctx, other, "CSS units"),
            }
            if open {
                self.demo_tools.web.units = Some(tool);
            } else {
                if let Some(memory) = self.demo_tools.web.memory.as_mut() {
                    tool.remember(memory);
                }
                closing = true;
            }
        }
        if let Some(tool) = self.demo_tools.web.palette.take() {
            let (tool, open, asked) = show(ctx, tool, "Palette from a colour", [160.0, 80.0], PaletteTool::draw);
            self.web_asked(ctx, asked, "Palette from a colour");
            if open {
                self.demo_tools.web.palette = Some(tool);
            } else {
                if let Some(memory) = self.demo_tools.web.memory.as_mut() {
                    tool.remember(memory);
                }
                closing = true;
            }
        }
        self.remember_web_tools(ctx, closing);
    }

    /// What the windows ask for in common: text at the cursor, a copy, a saved file.
    fn web_asked(&mut self, ctx: &Context, asked: Option<Asked>, title: &str) {
        match asked {
            Some(Asked::Insert(text) | Asked::PutIn(text)) => self.insert_from_tool(title, &text),
            Some(Asked::Copy(text)) => ctx.copy_text(text),
            Some(Asked::Save(text, name, extension)) => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the palette")).set_file_name(name).add_filter(extension, &[extension]).add_filter(crate::i18n::tr("Any file"), &["*"]).save_file()
                    && let Err(e) = codec::write_file(&path, text.as_bytes())
                {
                    self.message(title, crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()));
                }
            }
            Some(Asked::Table(..) | Asked::TakeValue) | None => {}
        }
    }

    /// A window at a state, for a picture of it: "shadow", "shadow/text", "shadow/neumorphic", "easing",
    /// "easing/steps", "easing/linear", "easing/table", "units", "palette" or "palette/tailwind".
    pub(super) fn web_tool_screenshot_step(&mut self, value: &str) {
        let (name, how) = value.split_once('/').unwrap_or((value, ""));
        match name {
            "shadow" => {
                self.open_web_tool(WebTool::Shadow);
                if let Some(t) = self.demo_tools.web.shadow.as_mut() {
                    use crate::css_shadow::{Kind, Preset};
                    match how {
                        "text" => {
                            t.kind = Kind::Text;
                            t.layers = Preset::Glow.layers();
                            t.element = [255, 255, 255];
                            t.background = [30, 41, 59];
                        }
                        "neumorphic" => {
                            t.layers = Preset::Neumorphic.layers();
                            t.background = [224, 229, 236];
                            t.element = [224, 229, 236];
                        }
                        "svg" => t.out = crate::web_tools_ui::ShadowOut::Svg,
                        _ => {}
                    }
                }
            }
            "easing" => {
                self.open_web_tool(WebTool::Easing);
                if let Some(t) = self.demo_tools.web.easing.as_mut() {
                    use crate::web_tools_ui::{EasingOut, Mode};
                    match how {
                        "steps" => t.mode = Mode::Steps,
                        "linear" => t.mode = Mode::Linear,
                        "table" => t.out = EasingOut::Table,
                        "back" => t.bezier = crate::css_easing::NAMED[19].1,
                        _ => {}
                    }
                }
            }
            "units" => self.open_web_tool(WebTool::Units),
            "palette" => {
                self.open_web_tool(WebTool::Palette);
                if let Some(t) = self.demo_tools.web.palette.as_mut()
                    && how == "tailwind"
                {
                    t.form = crate::gradient_css::Scale::Tailwind;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app_with;
    use super::*;
    use crate::css_easing::Curve;

    fn run(app: &mut Limoniter, ctx: &Context) {
        for _ in 0..3 {
            ctx.run_ui(Default::default(), |ui| app.web_tools_windows(ui.ctx())).textures_delta.clear();
        }
    }

    #[test]
    fn every_window_opens_and_draws_in_each_of_its_states() {
        let (mut app, ctx) = app_with("");
        for value in ["shadow", "shadow/text", "shadow/neumorphic", "shadow/svg", "easing", "easing/steps", "easing/linear", "easing/table", "easing/back", "units", "palette", "palette/tailwind"] {
            app.web_tool_screenshot_step(value);
            run(&mut app, &ctx);
        }
        let web = &app.demo_tools.web;
        assert!(web.shadow.is_some() && web.easing.is_some() && web.units.is_some() && web.palette.is_some());
        for command in [WebTool::Shadow, WebTool::Easing, WebTool::Units, WebTool::Palette] {
            app.open_web_tool(command);
        }
    }

    #[test]
    fn what_a_window_writes_goes_in_at_the_cursor() {
        let (mut app, _ctx) = app_with("");
        app.open_web_tool(WebTool::Shadow);
        let text = app.demo_tools.web.shadow.as_ref().unwrap().text();
        app.insert_from_tool("Shadow builder", &format!("{text}\n"));
        assert!(app.doc().text.line(0).starts_with("box-shadow: 0 1px 2px"), "{}", app.doc().text.line(0));
    }

    #[test]
    fn a_length_is_taken_from_the_cursor_and_put_back_converted() {
        let (mut app, _ctx) = app_with("");
        app.docs[app.active].text.set_content(vec!["margin: 12px;".to_string()]);
        app.docs[app.active].text.set_selection((0, 10), (0, 10), false);
        let mut tool = UnitsTool::default();
        app.take_length(&mut tool);
        assert_eq!(tool.input, "12px");
        app.put_length(&mut tool, "0.75rem");
        assert_eq!(app.doc().text.line(0).as_ref(), "margin: 0.75rem;");
        // Again: it replaces what it put.
        app.put_length(&mut tool, "9pt");
        assert_eq!(app.doc().text.line(0).as_ref(), "margin: 9pt;");
        // Off any length, it says so.
        app.docs[app.active].text.set_selection((0, 2), (0, 2), false);
        app.take_length(&mut tool);
        assert!(tool.taken.is_none() && !tool.message.is_empty());
    }

    #[test]
    fn an_easing_table_goes_in_as_the_files_language_has_it() {
        let (mut app, _ctx) = app_with("");
        let (values, _) = crate::css_easing::table(&Curve::Bezier(crate::css_easing::NAMED[0].1), 4, 100);
        app.put_table(&values);
        assert!(!app.doc().text.line(0).is_empty());
        assert_eq!(table_shape(&[0, 100, 255]).0, crate::table_gen::Size::Byte);
        assert_eq!(table_shape(&[-3, 100]), (crate::table_gen::Size::Byte, true));
        assert_eq!(table_shape(&[0, 300]).0, crate::table_gen::Size::Word);
    }
}
