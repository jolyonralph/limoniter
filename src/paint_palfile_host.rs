//! Palette, Load palette file and Save palette: a palette file's colours beside what they become on the picture's
//! machine, with one undo step to use them; and the picture's palette written as a `.gpl`, `.pal`, `.act`, `.hex`,
//! `.ase` or assembler file. The matching is `paint::palette_match`, the formats `paint::palette_formats`.

use super::*;
use crate::i18n::{tf, tr};
use crate::paint::palette::Rgb;
use crate::paint::palette_formats::Loaded;
use crate::paint::palette_match::{self, Plan, Way};

pub(super) struct PalFileBox {
    /// The Paint tab, by its document's number.
    doc: u64,
    name: String,
    loaded: Loaded,
    /// The pixels take the nearest of the new colours (otherwise they keep their indexes).
    remap: bool,
    /// The bank the colours go into, for machines with palette banks (none: filled in order).
    bank: Option<usize>,
    plan: Plan,
}

impl PalFileBox {
    pub(super) fn new(doc: u64, name: String, loaded: Loaded, page: &crate::paint::page::Page) -> PalFileBox {
        let plan = palette_match::plan(page, &loaded.colours, None);
        PalFileBox { doc, name, loaded, remap: true, bank: None, plan }
    }

    #[cfg(test)]
    pub(super) fn set_remap(&mut self, remap: bool) {
        self.remap = remap;
    }

    #[cfg(test)]
    pub(super) fn plan(&self) -> &Plan {
        &self.plan
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Stay,
    Use,
    Cancel,
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

impl Limoniter {
    /// Palette, Load palette file: asks for the file, and opens the box if it holds a palette.
    pub(super) fn load_paint_palette_file(&mut self) {
        if self.paint_tab_ref().is_none() {
            return;
        }
        let Some(path) = crate::sys_dialogs::file_dialog()
            .set_title(tr("Load palette file"))
            .add_filter(tr("Palettes"), &["gpl", "pal", "act", "hex", "ase", "aco", "iff", "ilbm", "lbm", "s", "asm", "i", "c", "h", "txt"])
            .add_filter(tr("All files"), &["*"])
            .pick_file()
        else {
            return;
        };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(&path) {
            Ok(bytes) => self.open_paint_palfile(name, &bytes),
            Err(e) => self.message("Limonite Paint", tf!("Couldn't read {}.\n\n{e}", path.display())),
        }
    }

    /// Opens the box for the bytes of a palette file called `name`, or says there is no palette in it.
    pub(super) fn open_paint_palfile(&mut self, name: String, bytes: &[u8]) {
        let doc = self.docs[self.active].id;
        let Some(tab) = self.docs[self.active].paint.as_deref() else { return };
        match paint_import::read_palette_loaded(bytes) {
            Some(loaded) => self.paint_palfile = Some(Box::new(PalFileBox::new(doc, name, loaded, &tab.editor.page))),
            None => self.message("Limonite Paint", tf!("No palette was found in {name}.")),
        }
    }

    pub(super) fn paint_palfile_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_palfile.take() else { return };
        let Some(at) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
        let Some(tab) = self.docs[at].paint.as_deref() else { return };
        let page = &tab.editor.page;
        let mut open = true;
        let mut reply = Reply::Stay;
        crate::fit::Dialog::new(tr("Load palette file")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| reply = palfile_ui(ui, &mut b, page));
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            reply = Reply::Cancel;
        }
        match reply {
            Reply::Stay => self.paint_palfile = Some(b),
            Reply::Cancel => {}
            Reply::Use => {
                if let Some(tab) = self.docs[at].paint.as_deref_mut() {
                    tab.editor.use_palette_plan(&b.plan, b.remap);
                }
            }
        }
    }

    /// Palette, Save palette: the picture's palette in the form the file's name asks for.
    pub(super) fn save_paint_palette_file(&mut self) {
        let Some(tab) = self.paint_tab_ref() else { return };
        let page = &tab.editor.page;
        let base = if page.palette.half_bright { page.palette.len() / 2 } else { page.palette.len() };
        let colours: Vec<Rgb> = page.palette.colours.iter().take(base).copied().collect();
        let words = paint_shared_palette::Words::of(&page.format);
        let title = tab_title(self);
        let Some(path) = crate::sys_dialogs::file_dialog()
            .set_title(tr("Save palette"))
            .set_file_name("palette.gpl")
            .add_filter(tr("GIMP palette"), &["gpl"])
            .add_filter(tr("Paint Shop Pro palette"), &["pal"])
            .add_filter(tr("Photoshop colour table"), &["act"])
            .add_filter(tr("Lospec palette"), &["hex"])
            .add_filter(tr("Adobe swatches"), &["ase"])
            .add_filter(tr("Assembler source"), &["s", "asm", "i", "inc", "c", "h"])
            .save_file()
        else {
            return;
        };
        let (bytes, path) = palette_bytes(&path, &title, &colours, words);
        match std::fs::write(&path, bytes) {
            Ok(()) => {}
            Err(e) => self.message("Limonite Paint", tf!("Couldn't save {}.\n\n{e}", path.display())),
        }
    }
}

fn tab_title(app: &Limoniter) -> String {
    app.docs.get(app.active).and_then(|d| d.path.as_deref()).and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The palette written in the form the path's extension asks for (a GIMP palette, with `.gpl` added, if it asks for none).
pub(super) fn palette_bytes(path: &std::path::Path, title: &str, colours: &[Rgb], words: paint_shared_palette::Words) -> (Vec<u8>, PathBuf) {
    use crate::paint::palette_formats as formats;
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let title = if title.is_empty() { "Palette" } else { title };
    match ext.as_str() {
        "pal" => (paint_shared_palette::jasc(colours).into_bytes(), path.to_path_buf()),
        "act" => (paint_shared_palette::act(colours), path.to_path_buf()),
        "hex" => (formats::hex(colours).into_bytes(), path.to_path_buf()),
        "ase" => (formats::ase(title, colours, None), path.to_path_buf()),
        "s" | "asm" | "i" | "inc" | "c" | "h" => (paint_shared_palette::source("palette", colours, words).into_bytes(), path.to_path_buf()),
        "gpl" => (formats::gpl(title, colours, None, None).into_bytes(), path.to_path_buf()),
        _ => (formats::gpl(title, colours, None, None).into_bytes(), path.with_extension(if ext.is_empty() { "gpl".to_string() } else { format!("{ext}.gpl") })),
    }
}

/// A little pair of squares for each colour: the file's above, what it becomes below.
fn pairs_ui(ui: &mut egui::Ui, plan: &Plan) {
    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
            ui.set_max_width(460.0);
            for p in &plan.pairs {
                let (rect, response) = ui.allocate_exact_size(egui::vec2(14.0, 30.0), egui::Sense::hover());
                let paint = |r: egui::Rect, c: Rgb| ui.painter().rect_filled(r, 0.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
                paint(egui::Rect::from_min_size(rect.min, egui::vec2(14.0, 14.0)), p.file);
                paint(egui::Rect::from_min_size(rect.min + egui::vec2(0.0, 16.0), egui::vec2(14.0, 14.0)), p.becomes);
                let place = p.place.map(|i| format!(" ({} {i})", tr("place"))).unwrap_or_default();
                response.on_hover_text(format!("{} \u{2192} {}{place}", hex(p.file), hex(p.becomes)));
            }
        });
    });
}

fn palfile_ui(ui: &mut egui::Ui, b: &mut PalFileBox, page: &crate::paint::page::Page) -> Reply {
    let mut reply = Reply::Stay;
    ui.set_min_width(470.0);
    let n = b.loaded.colours.len();
    let title = b.loaded.title.clone().filter(|t| !t.is_empty());
    ui.label(egui::RichText::new(match title {
        Some(t) => tf!("{name}: {t}, {n} colours", name = b.name),
        None => tf!("{name}: {n} colours", name = b.name),
    }).strong());
    if let Some(note) = &b.loaded.note {
        ui.label(egui::RichText::new(note.clone()).weak());
    }
    if !b.loaded.groups.is_empty() {
        let groups: Vec<String> = b.loaded.groups.iter().map(|(name, _, count)| format!("{name} ({count})")).collect();
        ui.label(egui::RichText::new(tf!("Groups: {}", groups.join(", "))).weak());
    }
    if b.loaded.approximate {
        ui.label(egui::RichText::new(tr("Some of these colours are CMYK or Lab, which red, green and blue can only approximate.")).color(ui.visuals().warn_fg_color));
    }
    ui.label(tr("The file's colours above, what they become below:"));
    pairs_ui(ui, &b.plan);
    ui.add_space(4.0);
    let plan = &b.plan;
    if let Some(why) = &plan.refused {
        ui.label(egui::RichText::new(why.clone()).color(ui.visuals().warn_fg_color));
    } else {
        let says = match plan.way {
            Way::Levels => tf!("{} colours go into the palette from the first place, as the machine keeps them.", plan.set),
            Way::Pool => tf!("{} colours go into the palette, each the nearest different colour the machine has.", plan.set),
            Way::Banks => tf!("{} colours go into the palette banks in order, leaving each bank's see-through colour as it is.", plan.set),
            Way::Ham => tf!("{} colours become the HAM base colours, and the picture is encoded again.", plan.set),
            Way::TrueColour => tf!("{} colours become the swatches to pick from.", plan.set),
            Way::Fixed => String::new(),
        };
        ui.label(says);
        if plan.merged {
            ui.label(tr("The file has more colours than the machine has places, so the colours that best cover the file were chosen."));
        }
    }
    // A file the size of one bank can go into the bank chosen.
    if let (Some((count, per)), Way::Banks) = (plan.banks, plan.way)
        && n <= per
    {
        let mut bank = b.bank;
        egui::ComboBox::from_id_salt("paint-palfile-bank").selected_text(bank.map_or_else(|| tr("In order").to_string(), |k| tf!("Bank {}", k + 1))).show_ui(ui, |ui| {
            ui.selectable_value(&mut bank, None, tr("In order"));
            for k in 0..count {
                ui.selectable_value(&mut bank, Some(k), tf!("Bank {}", k + 1));
            }
        });
        if bank != b.bank {
            b.bank = bank;
            b.plan = palette_match::plan(page, &b.loaded.colours, bank);
        }
    }
    let remaps = page.is_indexed() && b.plan.refused.is_none() && !matches!(b.plan.way, Way::Ham | Way::TrueColour);
    if remaps {
        ui.radio_value(&mut b.remap, true, tr("Remap the picture")).on_hover_text(tr("Each pixel takes the nearest of the new colours, so the picture looks as it did"));
        ui.radio_value(&mut b.remap, false, tr("Keep the indexes")).on_hover_text(tr("The pixels stay as they are, so the picture changes with the palette"));
    }
    ui.horizontal(|ui| {
        if ui.add_enabled(b.plan.refused.is_none(), egui::Button::new(tr("Use"))).on_hover_text(tr("Put these colours into the picture's palette as the machine keeps them")).clicked() {
            reply = Reply::Use;
        }
        if ui.button(tr("Cancel")).clicked() {
            reply = Reply::Cancel;
        }
    });
    reply
}
