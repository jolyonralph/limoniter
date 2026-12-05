//! The Spectrum Next Layer 2 painter's ways in Paint's window: every way into the old painter (Tools, ZX Spectrum and
//! Next, Next Layer 2 painter; a Next screen in front; the picture converter) opening Paint, and the Next's files and
//! palette in Paint's File, Palette and Picture menus. `paint::next_files` turns a picture into the Next's screen and
//! back; `next_screen` writes its files, as the painter did.

use super::*;
use crate::next_screen::{NextMode, NextScreen};
use crate::paint::next_files;

/// What the Next's menu items ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NextAct {
    /// File, Open a Next screen: an `.nxi`, `.sl2`, `.slr` or a BMP of one of its sizes.
    Open,
    SaveNxi,
    /// The pixels (`.sl2` or `.slr`) with the palette (`.nxp`) beside them.
    SavePixels,
    SaveBmp,
    SavePng,
    SaveNex,
    /// Everything, with the sjasmplus source, into a folder.
    SaveAll,
    OpenPalette,
    SavePalette,
    /// The Next's palette at reset put back.
    ResetPalette,
    /// The picture made into another of the Next's modes, keeping what fits, as a new picture.
    Mode(NextMode),
    /// The selection's (or the picture's) left colour made the right one.
    Recolour,
}

const TITLE: &str = "Spectrum Next";

impl Limoniter {
    /// Tools, ZX Spectrum and Next, Next Layer 2 painter: the Next screen in front opened in Paint, or with none a
    /// new Layer 2 picture.
    pub(super) fn open_next_in_paint(&mut self) {
        if !self.no_file() && self.docs[self.active].paint.is_none() {
            let name = self.docs[self.active].path_or_name().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if next_files::is_next_name(&name)
                && let Ok(screen) = NextScreen::read(&name, &self.document_bytes())
            {
                self.open_next_screen_in_paint(&screen);
                return;
            }
        }
        if let Some(format) = crate::paint::format::preset(next_files::id_of(NextMode::Layer2)) {
            self.open_paint_new(format);
        }
    }

    /// A Next screen opened as a new picture in Paint.
    pub(super) fn open_next_screen_in_paint(&mut self, screen: &NextScreen) {
        if let Some(page) = next_files::page_of(screen) {
            self.open_paint_page(page, None);
        }
    }

    /// The Next screen of the picture in front, and what its files are called.
    fn front_next(&self) -> Option<(NextScreen, String)> {
        let doc = &self.docs[self.active];
        let screen = next_files::screen_of(&doc.paint.as_ref()?.editor.page)?;
        let stem = doc.path.as_deref().and_then(|p| p.file_stem()).map_or_else(|| "picture".to_string(), |s| s.to_string_lossy().into_owned());
        Some((screen, crate::quantise::identifier(&stem.to_lowercase())))
    }

    pub(super) fn paint_next_can(&self, act: NextAct) -> bool {
        match act {
            NextAct::Open => true,
            NextAct::Recolour => self.paint_tab_ref().is_some_and(|t| t.editor.page.is_indexed()),
            NextAct::Mode(mode) => self.front_mode().is_some_and(|m| m != mode),
            _ => self.front_mode().is_some(),
        }
    }

    fn front_mode(&self) -> Option<NextMode> {
        next_files::mode_of(self.paint_tab_ref()?.editor.page.format.id)
    }

    pub(super) fn paint_next_act(&mut self, act: NextAct) {
        if let Err(problem) = self.paint_next_do(act) {
            self.message(TITLE, problem);
        }
    }

    fn paint_next_do(&mut self, act: NextAct) -> Result<(), String> {
        use crate::i18n::{tf, tr};
        let write = |path: &Path, bytes: &[u8]| codec::write_file(path, bytes).map_err(|e| tf!("Couldn't save {}.\n\n{e}", path.display()));
        let read = |path: &Path| std::fs::read(path).map_err(|e| tf!("Couldn't read {}.\n\n{e}", path.display()));
        let save = |title: &str, file: String, filter: (&str, &[&str])| crate::sys_dialogs::file_dialog().set_title(tr(title)).set_file_name(file).add_filter(tr(filter.0), filter.1).save_file();
        match act {
            NextAct::Open => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Open a Next screen")).add_filter(tr("Next screens"), &["nxi", "sl2", "slr", "bmp"]).add_filter(tr("Any file"), &["*"]).pick_file() {
                    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let screen = NextScreen::read(&file, &read(&path)?).map_err(|e| tf!("Couldn't open {}.\n\n{e}", path.display()))?;
                    self.open_next_screen_in_paint(&screen);
                }
                return Ok(());
            }
            NextAct::Recolour => {
                if let Some(tab) = self.paint_tab() {
                    tab.editor.recolour_selection();
                }
                return Ok(());
            }
            NextAct::ResetPalette | NextAct::OpenPalette => {
                let Some(mode) = self.front_mode() else { return Ok(()) };
                let colours = if act == NextAct::ResetPalette {
                    next_files::reset_palette(mode)
                } else {
                    let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Open a palette")).add_filter(tr("Next palettes"), &["nxp", "pal"]).add_filter(tr("Any file"), &["*"]).pick_file() else { return Ok(()) };
                    let bytes = read(&path)?;
                    next_files::palette_file(&bytes).ok_or_else(|| tf!("{} is {} bytes: a Next palette is 512 (or 256, without the ninth bits).", path.display(), bytes.len()))?
                };
                if let Some(tab) = self.paint_tab() {
                    let mut palette = tab.editor.page.palette.clone();
                    for (i, &c) in colours.iter().take(palette.len()).enumerate() {
                        palette.set(i as u8, c);
                    }
                    tab.editor.set_palette_step("Next palette", palette);
                }
                return Ok(());
            }
            NextAct::Mode(mode) => {
                let Some((mut screen, _)) = self.front_next() else { return Ok(()) };
                screen.change_mode(mode);
                if mode == NextMode::Layer2Hi {
                    screen.palette.iter_mut().skip(16).for_each(|v| *v = 0);
                }
                self.open_next_screen_in_paint(&screen);
                return Ok(());
            }
            _ => {}
        }
        let Some((screen, name)) = self.front_next() else { return Ok(()) };
        let ending = screen.mode.ending();
        match act {
            NextAct::SaveNxi => {
                if let Some(path) = save("Save the screen", format!("{name}.nxi"), ("Next picture", &["nxi"])) {
                    write(&path, &screen.nxi())?;
                }
            }
            NextAct::SavePixels => {
                if let Some(path) = save("Save the pixels (the palette beside them)", format!("{name}.{ending}"), ("Next screen", &[ending])) {
                    write(&path, &screen.memory())?;
                    write(&path.with_extension("nxp"), &screen.palette_bytes())?;
                }
            }
            NextAct::SavePalette => {
                if let Some(path) = save("Save the palette", format!("{name}.nxp"), ("Next palette", &["nxp"])) {
                    write(&path, &screen.palette_bytes())?;
                }
            }
            NextAct::SaveBmp => {
                if let Some(path) = save("Save as BMP", format!("{name}.bmp"), ("BMP picture", &["bmp"])) {
                    write(&path, &screen.bmp())?;
                }
            }
            NextAct::SavePng => {
                if let Some((_, png)) = screen.everything(&name).into_iter().find(|(n, _)| n.ends_with(".png"))
                    && let Some(path) = save("Save as PNG", format!("{name}.png"), ("PNG picture", &["png"]))
                {
                    write(&path, &png)?;
                }
            }
            NextAct::SaveNex => {
                if let Some(path) = save("Save a Next program that shows it", format!("{name}.nex"), ("Next program", &["nex"])) {
                    let stem = path.file_stem().map_or_else(|| name.clone(), |s| crate::quantise::identifier(&s.to_string_lossy().to_lowercase()));
                    write(&path, &screen.nex(&stem)?)?;
                }
            }
            NextAct::SaveAll => {
                if let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(tr("Save everything into a folder")).pick_folder() {
                    for (file, bytes) in screen.everything(&name) {
                        write(&folder.join(file), &bytes)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}
