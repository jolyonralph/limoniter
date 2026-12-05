//! File, Export, Icon set: the box that makes the favicon files, a Windows icon and a macOS icon from the picture
//! (`paint::iconset`), writes them into a folder and then shows the HTML lines to paste into a page.

use super::*;
use crate::i18n::{tf, tr};
use crate::paint::iconset::{self, Choice, Source};
use crate::paint::page::Page;

/// What an export made.
pub(super) struct Made {
    pub(super) folder: PathBuf,
    pub(super) files: Vec<String>,
    /// The `<link>` lines for the favicon set, when it was made.
    pub(super) links: Option<String>,
}

/// What the Icon set box has chosen, and what it last did.
pub(super) struct IconState {
    pub(super) choice: Choice,
    pub(super) folder: Option<PathBuf>,
    pub(super) outcome: Option<Result<Made, String>>,
    /// The sizes the picture draws by hand (layers named for a size), and the size the others are made from.
    own: Vec<usize>,
    master: usize,
    square: bool,
}

impl IconState {
    pub(super) fn new(page: &Page, stem: &str) -> IconState {
        let (own, master) = Source::new(page).map(|s| (s.own_sizes(), s.master_size())).unwrap_or((Vec::new(), page.width.max(page.height)));
        IconState { choice: Choice::new(stem), folder: None, outcome: None, own, master, square: page.width == page.height }
    }

    /// Makes the files the boxes ask for and writes them into the folder, which is made if it isn't there.
    pub(super) fn run(&mut self, page: &Page) {
        let Some(folder) = self.folder.clone() else { return };
        self.outcome = Some(self.write(page, &folder));
    }

    fn write(&self, page: &Page, folder: &Path) -> Result<Made, String> {
        let files = iconset::build(&Source::new(page)?, &self.choice)?;
        std::fs::create_dir_all(folder).map_err(|e| tf!("Couldn't make the folder {}.\n\n{e}", folder.display()))?;
        for (name, bytes) in &files {
            let path = folder.join(name);
            crate::codec::write_file(&path, bytes).map_err(|e| tf!("Couldn't save {}.\n\n{e}", path.display()))?;
        }
        Ok(Made { folder: folder.to_path_buf(), files: files.into_iter().map(|(n, _)| n).collect(), links: self.choice.favicon.then(|| iconset::link_lines(&self.choice)) })
    }

    /// How many of the files to be made are in the folder already.
    fn existing(&self) -> usize {
        let Some(folder) = &self.folder else { return 0 };
        iconset::file_names(&self.choice).iter().filter(|n| folder.join(n).exists()).count()
    }
}

fn sizes_text(sizes: &[usize]) -> String {
    sizes.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")
}

/// Draws the box's contents; true when the person has finished with it.
pub(super) fn icons_ui(ui: &mut egui::Ui, s: &mut IconState, page: &Page) -> bool {
    let mut done = false;
    ui.set_max_width(520.0);
    ui.label(tr("Makes the icon files for a web site or an app from this picture. Draw it at 512 pixels across or more, and the other sizes are made from it."));
    ui.label(tr("To draw a small size by hand instead, name a layer for it (\"16\", \"32\" or \"16x16\"): the top left corner of that layer, of that size, is used as it is."));
    if !s.own.is_empty() {
        let list = sizes_text(&s.own);
        ui.label(tf!("Sizes drawn by hand: {list}"));
    }
    if !s.square {
        ui.label(egui::RichText::new(tr("The picture isn't square, so it is put in the middle of a clear square.")).color(ui.visuals().warn_fg_color));
    }
    if s.master < 512 && s.choice.favicon {
        ui.label(egui::RichText::new(tr("The picture is smaller than 512 pixels, so the largest icons are enlarged and will look soft.")).color(ui.visuals().warn_fg_color));
    }
    ui.add_space(4.0);
    ui.checkbox(&mut s.choice.favicon, tr("Favicon set: favicon.ico, the PNG files, apple-touch-icon.png and site.webmanifest"));
    if s.choice.favicon {
        egui::Grid::new("paint-icon-manifest").num_columns(2).show(ui, |ui| {
            ui.label(tr("Site name"));
            ui.add(egui::TextEdit::singleline(&mut s.choice.name).desired_width(220.0));
            ui.end_row();
            ui.label(tr("Short name"));
            ui.add(egui::TextEdit::singleline(&mut s.choice.short_name).desired_width(220.0));
            ui.end_row();
            ui.label(tr("Theme colour"));
            crate::colour_edit::colour_button_rgb(ui, &mut s.choice.theme);
            ui.end_row();
            ui.label(tr("Background colour"));
            crate::colour_edit::colour_button_rgb(ui, &mut s.choice.background);
            ui.end_row();
        });
    }
    ui.checkbox(&mut s.choice.windows, tr("Windows icon (.ico): 16, 24, 32, 48, 64 and 256"));
    ui.checkbox(&mut s.choice.mac, tr("macOS icon (.icns): 16, 32, 64, 128, 256, 512 and 1024"));
    if s.choice.windows || s.choice.mac {
        ui.horizontal(|ui| {
            ui.label(tr("File name"));
            ui.add(egui::TextEdit::singleline(&mut s.choice.stem).desired_width(160.0));
        });
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(tr("Folder"));
        match &s.folder {
            Some(f) => ui.label(f.display().to_string()),
            None => ui.label(egui::RichText::new(tr("none chosen")).color(ui.visuals().weak_text_color())),
        };
        if ui.button(tr("Choose folder\u{2026}")).clicked()
            && let Some(f) = crate::sys_dialogs::folder_dialog().set_title(tr("Folder for the icon files")).pick_folder()
        {
            s.folder = Some(f);
            s.outcome = None;
        }
    });
    let n = s.existing();
    if n > 0 {
        ui.label(egui::RichText::new(tf!("{n} of these files are in the folder already and will be replaced.")).color(ui.visuals().warn_fg_color));
    }
    match &s.outcome {
        Some(Ok(made)) => {
            let (count, folder) = (made.files.len(), made.folder.display().to_string());
            ui.label(tf!("Made {count} files in {folder}."));
            ui.label(egui::RichText::new(made.files.join(", ")).small().color(ui.visuals().weak_text_color()));
            if let Some(links) = &made.links {
                ui.add_space(4.0);
                ui.label(tr("Put these lines in the <head> of your pages:"));
                let mut shown = links.clone();
                ui.add(egui::TextEdit::multiline(&mut shown).code_editor().desired_width(f32::INFINITY).desired_rows(6));
                if ui.button(tr("Copy")).clicked() {
                    ui.ctx().copy_text(links.clone());
                }
            }
        }
        Some(Err(e)) => {
            ui.label(egui::RichText::new(e).color(ui.visuals().error_fg_color));
        }
        None => {}
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(tr("Close")).clicked() {
                done = true;
            }
            if ui.add_enabled(s.choice.any() && s.folder.is_some(), egui::Button::new(tr("Export"))).clicked() {
                s.run(page);
            }
        });
    });
    done
}
