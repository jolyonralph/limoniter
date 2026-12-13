//! The game kit as a tab: making and opening games, its keys (F5 plays, Ctrl+Z undoes), saving the game and its
//! recordings, and the release tile maps opened in Paint. What it looks like is `gamekit::ui`; what editing does is
//! `gamekit::tab`; the rules are `gamekit::sim`.

use super::*;
use crate::gamekit::game::Game;
use crate::gamekit::play::Recording;
use crate::gamekit::tab::{GameAct, GameTab};
use crate::i18n::{tf, tr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamekitCmd {
    New,
    /// The example game, written into a new folder with its Spectrum and Next pictures, saved and opened, ready to
    /// play and build.
    Example,
}

impl Limoniter {
    pub(super) fn gamekit_front(&self) -> bool {
        self.docs.get(self.active).is_some_and(|d| d.gamekit.is_some())
    }

    pub(super) fn gamekit_command(&mut self, cmd: GamekitCmd) {
        match cmd {
            GamekitCmd::New => {
                let n = self.docs.iter().filter(|d| d.gamekit.is_some() && d.path.is_none()).count() + 1;
                let name = tf!("Platform game {n}");
                self.open_gamekit(Game::new_platformer(&name), None);
            }
            GamekitCmd::Example => {
                if let Some(dir) = crate::sys_dialogs::folder_dialog().set_title(tr("Where to put the example game (a folder of its own is made in it)")).pick_folder() {
                    self.open_gamekit_example(&dir);
                }
            }
        }
    }

    /// The example game in a new folder inside `parent` (numbered if the name is taken, so nothing is written over): the
    /// game, its Spectrum and Next pictures and tile maps, saved and opened, so F5 plays it and F9 builds a release.
    pub(super) fn open_gamekit_example(&mut self, parent: &Path) -> bool {
        let base = tr("Example platform game").to_string();
        let mut dir = parent.join(&base);
        let mut n = 2;
        while dir.exists() {
            dir = parent.join(format!("{base} {n}"));
            n += 1;
        }
        self.open_gamekit(crate::gamekit::sample::sample(), None);
        let index = self.active;
        let Some(tab) = self.docs[index].gamekit.as_mut() else { return false };
        let written = crate::gamekit::sample::write_sample_look(&mut tab.game, &dir).and_then(|()| crate::gamekit::sample::write_sample_next_look(&mut tab.game, &dir));
        if let Err(e) = written {
            tab.said = tf!("Couldn't write the example game into {}: {e}", dir.display());
            return false;
        }
        let path = dir.join("example.lgame");
        self.gamekit_write(index, &path)
    }

    /// Opens a game in a tab of its own.
    pub(super) fn open_gamekit(&mut self, game: Game, path: Option<PathBuf>) {
        if self.no_file() {
            self.docs.clear();
        }
        let title = match &path {
            Some(p) => p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            None => format!("{}.lgame", game.name),
        };
        let mut tab = GameTab::new(game);
        tab.folder = path.as_deref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let mut doc = Document::new(title);
        doc.text.read_only = true;
        doc.disk_stamp = path.as_deref().and_then(super::file_stamp);
        doc.path = path;
        doc.gamekit = Some(Box::new(tab));
        if self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
    }

    pub(super) fn open_gamekit_bytes(&mut self, bytes: &[u8], path: PathBuf) -> Result<(), String> {
        let game = Game::from_text(&String::from_utf8_lossy(bytes))?;
        self.open_gamekit(game, Some(path));
        Ok(())
    }

    pub(super) fn gamekit_tab(&mut self) -> Option<&mut GameTab> {
        self.docs.get_mut(self.active).and_then(|d| d.gamekit.as_deref_mut())
    }

    pub(super) fn gamekit_view(&mut self, ui: &mut Ui, input_on: bool) {
        let index = self.active;
        let Some(mut tab) = self.docs[index].gamekit.take() else { return };
        let blocked = !matches!(self.dialog, Dialog::None);
        // Whether the game's name is a title a software catalogue already has: a quiet note, never in the way.
        tab.title_note = self.catalogue_title_note(ui.ctx(), &tab.game.name);
        crate::gamekit::ui::draw(&mut tab, ui, input_on && !blocked);
        let acts = std::mem::take(&mut tab.acts);
        self.docs[index].gamekit = Some(tab);
        for act in acts {
            self.gamekit_act(index, act);
        }
    }

    fn gamekit_act(&mut self, index: usize, act: GameAct) {
        match act {
            GameAct::Save => {
                self.gamekit_save(index);
            }
            GameAct::EditInPaint(path) => {
                self.open_path(&path);
            }
            GameAct::MakeTileMap(release) => self.gamekit_make_tile_map(index, release),
            GameAct::SaveRecording => self.gamekit_save_recording(index),
            GameAct::OpenRecording => self.gamekit_open_recording(index),
            GameAct::BuildRelease(release) => self.gamekit_build_release(index, release),
            GameAct::RunRelease { machine, remember } => {
                if let Some(tab) = self.docs[index].gamekit.as_mut() {
                    tab.run_now = Some(machine.clone());
                    if remember {
                        tab.run_release = Some(machine);
                    }
                }
                self.run_on_machine();
            }
            GameAct::OpenRulesText(text) => {
                let name = self.docs[index].gamekit.as_ref().map_or_else(String::new, |t| t.game.name.clone());
                let mut doc = Document::untitled(format!("{name} rules.txt"), &PRESETS[0]);
                doc.text.set_content(text.lines().map(str::to_string).collect());
                self.docs.push(doc);
                self.active = self.docs.len() - 1;
                self.pending_focus = true;
            }
        }
    }

    fn gamekit_make_tile_map(&mut self, index: usize, release: usize) {
        let Some(path) = self.docs[index].path.clone() else {
            if let Some(tab) = self.docs[index].gamekit.as_mut() {
                tab.said = tr("Save the game first: the tile map goes beside it.").to_string();
            }
            return;
        };
        let Some(tab) = self.docs[index].gamekit.as_mut() else { return };
        let Some(machine) = tab.game.releases.get(release).map(|r| r.machine.clone()) else { return };
        let stem = path.file_stem().map_or_else(|| "game".to_string(), |s| s.to_string_lossy().into_owned());
        let slug: String = machine.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let file = format!("{stem}-{slug}.ltm");
        let target = path.with_file_name(&file);
        let text = if machine == "ZX Spectrum Next" { crate::gamekit::sample::starter_next_tile_map(&tab.game) } else { crate::gamekit::sample::starter_tile_map(&tab.game) }.to_text();
        match std::fs::write(&target, text) {
            Ok(()) => {
                tab.snapshot();
                tab.game.releases[release].tiles = Some(file);
                tab.look = Some(release);
                tab.said = tf!("Made {}. Save the game to keep where it is.", target.display());
                self.open_path(&target);
            }
            Err(e) => tab.said = tf!("Couldn't save {}: {e}", target.display()),
        }
    }

    // ---------- Saving ----------

    pub(super) fn gamekit_save(&mut self, index: usize) -> bool {
        match self.docs[index].path.clone() {
            Some(path) => self.gamekit_write(index, &path),
            None => self.gamekit_save_as(index),
        }
    }

    pub(super) fn gamekit_save_as(&mut self, index: usize) -> bool {
        let Some(tab) = self.docs[index].gamekit.as_ref() else { return false };
        let name = crate::quantise::identifier(&tab.game.name.to_lowercase());
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Save the game")).set_file_name(format!("{name}.lgame")).add_filter(tr("Limoniter game"), &["lgame"]).save_file() else { return false };
        let path = if path.extension().is_none() { path.with_extension("lgame") } else { path };
        self.gamekit_write(index, &path)
    }

    pub(super) fn gamekit_write(&mut self, index: usize, path: &Path) -> bool {
        let Some(tab) = self.docs[index].gamekit.as_mut() else { return false };
        match std::fs::write(path, tab.game.to_text()) {
            Ok(()) => {
                tab.mark_saved();
                tab.folder = path.parent().map(Path::to_path_buf);
                tab.said = tf!("Saved {}.", path.display());
                self.docs[index].path = Some(path.to_path_buf());
                self.docs[index].disk_stamp = super::file_stamp(path);
                true
            }
            Err(e) => {
                tab.said = tf!("Couldn't save {}: {e}", path.display());
                false
            }
        }
    }

    /// F9 on a game: which release runs. A game with a release for more than one machine asks the first time (and
    /// keeps the answer if told to, until the Releases panel says otherwise). Returns true when F9 has been dealt
    /// with here: it asked, or ran the Next's release; false to go on with the 48K Spectrum's.
    pub(super) fn gamekit_before_run(&mut self) -> bool {
        let Some(tab) = self.docs.get_mut(self.active).and_then(|d| d.gamekit.as_deref_mut()) else { return false };
        if tab.play.is_some() {
            return false;
        }
        let machine = tab.run_release.clone().or_else(|| tab.run_now.take());
        let machine = match machine {
            Some(m) => m,
            None if tab.game.releases.len() > 1 => {
                tab.asking_release = true;
                return true;
            }
            None => tab.game.releases.first().map_or_else(|| "ZX Spectrum 48K".to_string(), |r| r.machine.clone()),
        };
        tab.run_now = Some(machine.clone());
        if machine == "ZX Spectrum Next" {
            self.gamekit_run_next();
            return true;
        }
        false
    }

    /// What F9 runs for a game in front: the 48K Spectrum release, built now (for a menu asking only which machine,
    /// without the work); the Next's is built and sent by `gamekit_run_next`.
    pub(super) fn gamekit_runnable(&mut self, report: bool) -> Option<Result<crate::running::Runnable, String>> {
        let doc = self.docs.get_mut(self.active)?;
        let path = doc.path.clone();
        let tab = doc.gamekit.as_mut()?;
        let stem = path.as_deref().and_then(Path::file_stem).map_or_else(|| crate::quantise::identifier(&tab.game.name.to_lowercase()), |s| s.to_string_lossy().into_owned());
        let next = tab.run_now.as_deref() == Some("ZX Spectrum Next");
        let tape = |bytes: Vec<u8>| crate::running::Runnable { machine: crate::running::Machine::Spectrum48, format: crate::running::Format::Tap, name: format!("{stem}.tap"), bytes: std::sync::Arc::new(bytes) };
        let nex = |bytes: Vec<u8>| crate::running::Runnable { machine: crate::running::Machine::Next, format: crate::running::Format::Nex, name: format!("{stem}-next.nex"), bytes: std::sync::Arc::new(bytes) };
        if !report {
            return Some(Ok(if next { nex(Vec::new()) } else { tape(Vec::new()) }));
        }
        if next {
            return Some(match crate::gamekit_next::export::build_nex(&tab.game, tab.folder.as_deref(), &format!("{stem}-next")) {
                Ok((bytes, export)) => {
                    tab.said = export.warnings.first().cloned().unwrap_or_default();
                    Ok(nex(bytes))
                }
                Err(e) => Err(e),
            });
        }
        Some(match crate::gamekit_zx::export::build_tap(&tab.game, tab.folder.as_deref()) {
            Ok((bytes, export)) => {
                tab.said = export.warnings.first().cloned().unwrap_or_default();
                Ok(tape(bytes))
            }
            Err(e) => Err(e),
        })
    }

    /// F9 for the Next's release: the `.nex` is built and kept beside the game (with the source it is made from). A
    /// Next that is set up to be sent to (NextSync) is sent it, with the launcher that starts it; else a Next emulator
    /// that is set up runs it; else it says where the `.nex` is and what runs it.
    fn gamekit_run_next(&mut self) {
        let index = self.active;
        let path = self.docs[index].path.clone();
        let Some(tab) = self.docs[index].gamekit.as_mut() else { return };
        let stem = path.as_deref().and_then(Path::file_stem).map_or_else(|| crate::quantise::identifier(&tab.game.name.to_lowercase()), |s| s.to_string_lossy().into_owned());
        let name = format!("{stem}-next");
        let (nex, export) = match crate::gamekit_next::export::build_nex(&tab.game, tab.folder.as_deref(), &name) {
            Ok(made) => made,
            Err(e) => return self.message("Run on machine", e),
        };
        let warning = export.warnings.first().cloned().unwrap_or_default();
        tab.said = warning.clone();
        // Kept beside the game, when it has a place.
        let saved = path.as_ref().map(|p| (p.with_file_name(format!("{name}.nex")), p.with_file_name(format!("{name}.asm"))));
        let written = saved.as_ref().map(|(nex_path, source_path)| std::fs::write(nex_path, &nex).and_then(|()| std::fs::write(source_path, export.source.as_bytes())));
        let file = format!("{name}.nex");
        let run = crate::running::Runnable { machine: crate::running::Machine::Next, format: crate::running::Format::Nex, name: file.clone(), bytes: std::sync::Arc::new(nex.clone()) };
        let next_sync = self.sends.devices.iter().find_map(|d| match &d.place {
            crate::deploy::Place::NextSync { folder, .. } => Some(folder.clone()),
            _ => None,
        });
        if let Some(folder) = next_sync {
            self.send_and_run(index, &folder, &file, crate::deploy::Payload::Bytes(std::sync::Arc::new(nex)));
            return;
        }
        if self.targets_for(&run).iter().any(|(target, _, suits)| matches!(target, super::run_host::Target::Device(_)) && suits.is_ok()) {
            return self.run_made(run);
        }
        let said = match (&saved, written) {
            (Some((nex_path, _)), Some(Ok(()))) => tf!("Built {}. A Next emulator such as CSpect or a real Next runs it: set one up under Retro, Send to device, or copy the .nex to the Next's card.", nex_path.display()),
            (Some(_), Some(Err(e))) => tf!("Couldn't save the Next release: {e}"),
            _ => tr("The Next release is built, but the game isn't saved yet: save the game and press F9 again, and the .nex goes beside it. CSpect or a real Next runs it.").to_string(),
        };
        self.message("Run on machine", said);
    }

    /// Build release: the tape (or the Next's `.nex`) and the generated source, beside the game's file.
    fn gamekit_build_release(&mut self, index: usize, release: usize) {
        let path = self.docs[index].path.clone();
        let Some(tab) = self.docs[index].gamekit.as_mut() else { return };
        let Some(path) = path else {
            tab.said = tr("Save the game first: the release goes beside it.").to_string();
            return;
        };
        let machine = tab.game.releases.get(release).map_or_else(String::new, |r| r.machine.clone());
        let stem = path.file_stem().map_or_else(|| "game".to_string(), |s| s.to_string_lossy().into_owned());
        let built = match machine.as_str() {
            "ZX Spectrum 48K" => crate::gamekit_zx::export::build_tap(&tab.game, path.parent()).map(|(tap, export)| (path.with_file_name(format!("{stem}-zx48.tap")), tap, path.with_file_name(format!("{stem}-zx48.asm")), export)),
            "ZX Spectrum Next" => crate::gamekit_next::export::build_nex(&tab.game, path.parent(), &format!("{stem}-next")).map(|(nex, export)| (path.with_file_name(format!("{stem}-next.nex")), nex, path.with_file_name(format!("{stem}-next.asm")), export)),
            _ => {
                tab.said = tr("This machine's release isn't built yet.").to_string();
                return;
            }
        };
        tab.said = match built {
            Ok((file_path, bytes, source_path, export)) => match std::fs::write(&file_path, &bytes).and_then(|()| std::fs::write(&source_path, export.source.as_bytes())) {
                Ok(()) => {
                    let done = tf!("Built {} and its source {}.", file_path.display(), source_path.display());
                    match export.warnings.first() {
                        Some(w) => format!("{done} {w}"),
                        None => done,
                    }
                }
                Err(e) => tf!("Couldn't save the release: {e}"),
            },
            Err(e) => e,
        };
    }

    fn gamekit_save_recording(&mut self, index: usize) {
        let Some(tab) = self.docs[index].gamekit.as_mut() else { return };
        let Some(play) = tab.play.as_ref() else { return };
        let text = play.recording_file(&tab.game).to_text();
        let name = crate::quantise::identifier(&tab.game.name.to_lowercase());
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Save the recording")).set_file_name(format!("{name}.lrec")).add_filter(tr("Game recording"), &["lrec"]).save_file() else { return };
        tab.said = match std::fs::write(&path, text) {
            Ok(()) => tf!("Saved {}.", path.display()),
            Err(e) => tf!("Couldn't save {}: {e}", path.display()),
        };
    }

    fn gamekit_open_recording(&mut self, index: usize) {
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Replay a recording")).add_filter(tr("Game recording"), &["lrec"]).pick_file() else { return };
        let Some(tab) = self.docs[index].gamekit.as_mut() else { return };
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Recording::from_text(&t)) {
            Ok(r) => {
                let inputs = r.inputs();
                let game = tab.game.clone();
                if let Some(play) = tab.play.as_mut() {
                    play.start_replay(&game, inputs);
                }
                tab.said = tf!("Replaying {}.", path.display());
            }
            Err(e) => tab.said = e,
        }
    }

    // ---------- Keys ----------

    pub(super) fn gamekit_keys(&mut self, ui: &Ui) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let ctx = ui.ctx().clone();
        if !self.gamekit_front() || !matches!(self.dialog, Dialog::None) || self.pending.is_some() || ctx.text_edit_focused() {
            return;
        }
        let Some(tab) = self.docs[self.active].gamekit.as_deref_mut() else { return };
        // The keys follow VS Code's debugger: F5 starts, and carries on after a pause; F10 steps; Shift+F5 stops.
        if tab.play.is_some() && ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::SHIFT, Key::F5))) {
            tab.stop_play();
            return;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::NONE, Key::F5))) {
            match &mut tab.play {
                Some(p) => p.carry_on(),
                None => tab.start_play(),
            }
        }
        if tab.play.is_some() && ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::NONE, Key::F10))) {
            let keys = ctx.input(crate::gamekit::play::keys_of);
            if let Some(p) = &mut tab.play {
                p.step_once(&tab.game, keys);
            }
        }
        if tab.play.is_none() {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)) || i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Y))) {
                tab.redo();
            } else if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Z))) {
                tab.undo();
            }
            if tab.actor.is_some() && ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::NONE, Key::Delete))) {
                tab.delete_actor();
            }
        } else if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::NONE, Key::Escape))) {
            tab.stop_play();
        }
    }

    /// What a picture of the game kit can be told: "sample", optionally followed by `;play`, `;rules`, `;tiles`,
    /// `;actors`, `;releases` or `;moves`.
    pub(super) fn gamekit_screenshot_step(&mut self, value: &str) {
        let mut parts = value.split(';');
        let game = match parts.next().unwrap_or("") {
            "new" => Game::new_platformer("Platform game 1"),
            _ => crate::gamekit::sample::sample(),
        };
        self.open_gamekit(game, None);
        let Some(tab) = self.gamekit_tab() else { return };
        for p in parts {
            match p {
                "play" => {
                    tab.start_play();
                    if let Some(play) = tab.play.as_mut() {
                        let g = tab.game.clone();
                        for _ in 0..30 {
                            play.tick(&g, 0);
                        }
                        for _ in 0..40 {
                            play.tick(&g, crate::gamekit::sim::RIGHT);
                        }
                    }
                }
                // The Next release's look: a 4-bit tile map and coloured sprite pictures, in a temporary folder.
                "next-look" => {
                    let dir = std::env::temp_dir().join("limoniter-gamekit-next-look");
                    if crate::gamekit::sample::write_sample_next_look(&mut tab.game, &dir).is_ok() {
                        tab.folder = Some(dir);
                        tab.look = tab.game.releases.iter().position(|r| r.machine == "ZX Spectrum Next");
                    }
                }
                // The Spectrum release's look: a starting tile map written to a temporary folder.
                "look" => {
                    let dir = std::env::temp_dir().join("limoniter-gamekit-look");
                    if crate::gamekit::sample::write_sample_look(&mut tab.game, &dir).is_ok() {
                        tab.folder = Some(dir);
                        tab.look = Some(0);
                    }
                }
                "rules" => tab.panel = crate::gamekit::tab::Panel::Rules,
                "tiles" => tab.panel = crate::gamekit::tab::Panel::Kinds,
                "actors" => tab.panel = crate::gamekit::tab::Panel::Actors,
                "releases" => tab.panel = crate::gamekit::tab::Panel::Releases,
                "moves" => tab.panel = crate::gamekit::tab::Panel::Moves,
                // The Rules text with a slip in it, to show the checker's message.
                "rules-error" => {
                    tab.panel = crate::gamekit::tab::Panel::Rules;
                    let text = format!("game\n  when a room is entered if in room \"The Atic\": show \"Hello\"\n  when coins reaches 3: lose a life\n\n{}", tab.game.rules_source());
                    let diags = tab.game.clone().set_rules_text(&text);
                    tab.rules_edit = Some(crate::gamekit::tab::RulesEdit { text, diags, seen: tab.revision, ..Default::default() });
                }
                "room2" => tab.room = 1,
                "room3" => tab.room = 2,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamekit::tab::{Panel, Tool};
    use egui::{Event, Modifiers, Pos2};

    fn frame(app: &mut Limoniter, ctx: &Context, events: Vec<Event>) {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 900.0))), events, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
        output.textures_delta.clear();
    }

    fn key(app: &mut Limoniter, ctx: &Context, key: egui::Key, modifiers: Modifiers) {
        frame(app, ctx, vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
    }

    fn app_with_game() -> (Limoniter, Context) {
        let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
        app.new_document();
        let ctx = Context::default();
        app.gamekit_command(GamekitCmd::New);
        for _ in 0..3 {
            frame(&mut app, &ctx, Vec::new());
        }
        (app, ctx)
    }

    #[test]
    fn new_as_makes_a_game_that_draws_in_every_panel_and_is_saved_and_read_back() {
        let (mut app, ctx) = app_with_game();
        assert!(app.gamekit_front());
        assert!(!app.docs[app.active].is_modified());
        let folder = std::env::temp_dir().join(format!("limoniter-gamekit-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for panel in Panel::ALL {
            for tool in Tool::ALL {
                let tab = app.gamekit_tab().unwrap();
                tab.panel = panel;
                tab.tool = tool;
                frame(&mut app, &ctx, Vec::new());
            }
        }
        // A look from a release's tile map, made beside the game.
        app.gamekit_tab().unwrap().snapshot();
        app.gamekit_tab().unwrap().paint_cell(4, 10, 1);
        assert!(app.docs[app.active].is_modified());
        let path = folder.join("test.lgame");
        assert!(app.gamekit_write(app.active, &path));
        assert!(!app.docs[app.active].is_modified());
        let game_tab = app.active;
        app.gamekit_make_tile_map(game_tab, 0);
        let tiles = folder.join("test-zx-spectrum-48k.ltm");
        assert!(tiles.is_file(), "{}", app.docs[game_tab].gamekit.as_ref().map_or(String::new(), |t| t.said.clone()));
        assert_eq!(app.docs[game_tab].gamekit.as_ref().unwrap().game.releases[0].tiles.as_deref(), Some("test-zx-spectrum-48k.ltm"));
        // The tile map is opened in Paint's tile map mode (as Edit in Paint does).
        assert!(app.docs.iter().any(|d| d.paint.is_some()));
        app.active = game_tab;
        for _ in 0..3 {
            frame(&mut app, &ctx, Vec::new());
        }
        assert!(app.gamekit_tab().unwrap().look_cache.as_ref().is_some_and(|c| c.tiles.iter().flatten().count() >= 8), "the release's pictures are loaded");
        assert!(app.gamekit_write(app.active, &path));
        let bytes = std::fs::read(&path).unwrap();
        let mut other = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
        other.new_document();
        other.open_gamekit_bytes(&bytes, path.clone()).unwrap();
        assert_eq!(other.gamekit_tab().unwrap().game.rooms[0].get(4, 10), 1);
        assert!(app.open_path(&path), "opening the .lgame by its ending");
        assert!(Game::from_text("nonsense").is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_example_game_is_written_into_a_folder_of_its_own_ready_to_build() {
        let parent = std::env::temp_dir().join(format!("limoniter-example-game-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        std::fs::create_dir_all(&parent).unwrap();
        let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
        app.new_document();
        assert!(app.open_gamekit_example(&parent));
        let dir = parent.join(tr("Example platform game"));
        let path = dir.join("example.lgame");
        assert!(path.is_file(), "the game is saved");
        assert_eq!(app.docs[app.active].path.as_deref(), Some(path.as_path()));
        assert!(!app.docs[app.active].is_modified(), "saved, so a release can be built at once");
        let game = Game::from_text(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for machine in ["ZX Spectrum 48K", "ZX Spectrum Next"] {
            let release = game.releases.iter().find(|r| r.machine == machine).expect("a release for each machine");
            let tiles = release.tiles.as_deref().expect("its tile map");
            assert!(dir.join(tiles).is_file(), "{machine}'s tile map is beside the game");
            assert!(release.sprites.iter().all(|s| dir.join(s).is_file()), "{machine}'s sprite pictures are beside the game");
        }
        // A second example goes in a folder of its own, leaving the first as it is.
        assert!(app.open_gamekit_example(&parent));
        assert!(parent.join(format!("{} 2", tr("Example platform game"))).join("example.lgame").is_file());
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn f5_plays_the_reference_in_the_tab_with_keys_pause_restart_and_a_recording() {
        let (mut app, ctx) = app_with_game();
        key(&mut app, &ctx, egui::Key::F5, Modifiers::NONE);
        assert!(app.gamekit_tab().unwrap().play.is_some());
        for _ in 0..4 {
            frame(&mut app, &ctx, Vec::new());
        }
        // Played by hand, as the ticks the window runs.
        let tab = app.gamekit_tab().unwrap();
        let g = tab.game.clone();
        let play = tab.play.as_mut().unwrap();
        for _ in 0..25 {
            play.tick(&g, crate::gamekit::sim::RIGHT);
        }
        assert_eq!(play.state.x, 16 + 50);
        play.restart_room(&g);
        assert_eq!(play.state.x, 16);
        assert!(play.recording.len() >= 26);
        let rec = play.recording_file(&g);
        let mut again = crate::gamekit::play::Play::new(&g);
        again.start_replay(&g, rec.inputs());
        for _ in 0..rec.inputs().len() {
            again.tick(&g, 0);
        }
        assert_eq!(again.state.digest(), play.state.digest());
        // Pause holds time; Escape goes back to the designer.
        play.paused = true;
        assert_eq!(play.advance(&g, 10.0, 0), 0);
        frame(&mut app, &ctx, Vec::new());
        key(&mut app, &ctx, egui::Key::Escape, Modifiers::NONE);
        assert!(app.gamekit_tab().unwrap().play.is_none());
        // Ctrl+Z undoes in the designer.
        app.gamekit_tab().unwrap().snapshot();
        app.gamekit_tab().unwrap().paint_cell(1, 1, 1);
        key(&mut app, &ctx, egui::Key::Z, Modifiers::COMMAND);
        assert_eq!(app.gamekit_tab().unwrap().game.rooms[0].get(1, 1), 0);
    }

    #[test]
    fn the_sample_game_draws_in_play_and_in_the_status_bar() {
        let (mut app, ctx) = app_with_game();
        app.gamekit_screenshot_step("sample;play;rules");
        for _ in 0..3 {
            frame(&mut app, &ctx, Vec::new());
        }
        let tab = app.gamekit_tab().unwrap();
        assert_eq!(tab.game.name, "Tinker's Loft");
        assert!(tab.play.is_some());
        assert!(crate::gamekit::ui::status_words(tab).contains("playing"));
    }
}
