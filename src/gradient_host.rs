//! The Gradient maker's window (Tools, General): kept open beside the text, putting what it writes at the cursor, in a
//! new file, in Paint's palette or in a saved file. What it holds and writes is `gradient_maker`.

use super::*;
use crate::gradient_maker::{Asked, Maker, Tab, Target};

/// What the window is opened for.
pub(super) enum Seed {
    /// The colour picker's Gradient button: this colour as a stop.
    Colour(crate::colour_picker::Rgb),
    /// The Amiga hardware window's Gradient tab: a copper gradient, a colour a line.
    AmigaLines,
}

impl Limoniter {
    /// Opens the Gradient maker with the last gradient made (or the start one), for a colour or a copper gradient when
    /// asked.
    pub(super) fn open_gradient_maker(&mut self, seed: Option<Seed>) {
        if self.demo_tools.gradient.is_none() {
            let mut maker = Box::new(Maker::load());
            // Tables go in the way the file in front's language reads them, as the table generator does.
            if !self.no_file()
                && let Some(form) = crate::table_gen::Form::for_language(&self.docs[self.active].language_name())
            {
                maker.range.form = form;
            }
            self.demo_tools.gradient = Some(maker);
        }
        let Some(maker) = self.demo_tools.gradient.as_mut() else { return };
        match seed {
            Some(Seed::Colour(rgb)) => maker.add_colour(rgb),
            Some(Seed::AmigaLines) => {
                if !matches!(maker.target, Target::Machine(crate::colour_picker::Machine::Amiga | crate::colour_picker::Machine::AmigaAga)) {
                    maker.set_target(Target::Machine(crate::colour_picker::Machine::Amiga));
                }
                maker.tab = Tab::Lines;
            }
            None => {}
        }
    }

    /// Colours into Paint's palette from register `first` on, as one step to undo. Gives how many it set.
    fn gradient_into_paint(&mut self, first: u8, colours: &[crate::colour_picker::Rgb]) -> usize {
        let Some(tab) = self.paint_tab() else { return 0 };
        let mut palette = tab.editor.page.palette.clone();
        let mut set = 0;
        for (i, rgb) in colours.iter().enumerate() {
            if let Ok(index) = u8::try_from(usize::from(first) + i)
                && palette.set(index, *rgb)
            {
                set += 1;
            }
        }
        tab.editor.set_palette_step(crate::i18n::tr("Gradient"), palette);
        set
    }

    pub(super) fn gradient_window(&mut self, ctx: &Context) {
        let Some(mut maker) = self.demo_tools.gradient.take() else { return };
        let env = crate::gradient_ui::Env { paint: self.paint_front() };
        let mut open = true;
        let mut asked = None;
        crate::fit::Dialog::new(crate::i18n::tr("Gradient maker")).open(&mut open).resizable(false).default_pos([100.0, 50.0]).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 110.0).max(240.0)).auto_shrink([true, true]).show(ui, |ui| {
                asked = maker.draw(ui, env);
            });
        });
        match asked {
            Some(Asked::Insert(text)) => self.insert_from_tool("Gradient maker", &text),
            Some(Asked::Program(text)) => {
                self.new_document();
                self.docs[self.active].text.set_content(crate::i18n::comments(&text).lines().map(str::to_string).collect());
            }
            Some(Asked::Save(text, name, extension)) => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the gradient")).set_file_name(name).add_filter(extension, &[extension]).add_filter(crate::i18n::tr("Any file"), &["*"]).save_file()
                    && let Err(e) = codec::write_file(&path, text.as_bytes())
                {
                    self.message("Gradient maker", crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()));
                }
            }
            Some(Asked::Paint(first, colours)) => {
                let set = self.gradient_into_paint(first, &colours);
                if set == 0 {
                    self.message("Gradient maker", crate::i18n::tr("The picture's palette took none of them: those colours are fixed by the machine or past its end.").into());
                }
            }
            None => {}
        }
        if open {
            self.demo_tools.gradient = Some(maker);
        } else {
            maker.save_if_changed();
        }
    }

    /// The Gradient maker at a tab, for a picture of it.
    pub(super) fn gradient_screenshot_step(&mut self, value: &str) {
        self.open_gradient_maker(None);
        let (tab, target) = value.split_once('/').unwrap_or((value, "web"));
        if let Some(maker) = self.demo_tools.gradient.as_mut() {
            maker.tab = Tab::from_key(tab).unwrap_or_default();
            if let Some(target) = Target::from_key(target) {
                maker.set_target(target);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app_with;
    use super::*;
    use crate::colour_picker::Machine;

    fn run(app: &mut Limoniter, ctx: &Context) {
        for _ in 0..3 {
            ctx.run_ui(Default::default(), |ui| app.gradient_window(ui.ctx())).textures_delta.clear();
        }
    }

    #[test]
    fn the_window_draws_every_tab_for_the_web_and_for_each_machine() {
        let (mut app, ctx) = app_with("");
        app.open_gradient_maker(None);
        for target in std::iter::once(Target::Web).chain(Machine::ALL.map(Target::Machine)) {
            for tab in [Tab::Web, Tab::Range, Tab::Lines] {
                let maker = app.demo_tools.gradient.as_mut().unwrap();
                maker.set_target(target);
                maker.tab = tab;
                run(&mut app, &ctx);
                assert!(app.demo_tools.gradient.is_some());
            }
        }
        for format in crate::gradient_maker::Format::ALL {
            app.demo_tools.gradient.as_mut().unwrap().format = format;
            run(&mut app, &ctx);
        }
    }

    #[test]
    fn a_colour_from_the_picker_becomes_a_stop_and_the_amiga_tab_opens_the_maker_per_line() {
        let (mut app, ctx) = app_with("");
        app.open_gradient_maker(Some(Seed::Colour([1, 2, 3])));
        let stops = &app.demo_tools.gradient.as_ref().unwrap().gradient.stops;
        assert_eq!((stops.len(), stops.iter().any(|s| s.rgb == [1, 2, 3])), (3, true));
        app.open_gradient_maker(Some(Seed::AmigaLines));
        let maker = app.demo_tools.gradient.as_ref().unwrap();
        assert_eq!((maker.tab, maker.target), (Tab::Lines, Target::Machine(Machine::Amiga)));
        run(&mut app, &ctx);
    }

    #[test]
    fn what_it_writes_goes_in_at_the_cursor() {
        let (mut app, _ctx) = app_with("");
        app.open_gradient_maker(None);
        let text = app.demo_tools.gradient.as_ref().unwrap().web_text();
        app.insert_from_tool("Gradient maker", &format!("{text}\n"));
        assert!(app.doc().text.line(0).starts_with("background: linear-gradient(90deg, #1e3a8a"), "{}", app.doc().text.line(0));
    }
}
