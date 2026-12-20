//! The window's side of the file and picture tools: Tidy SVG (Format), Resize and convert pictures, the QR code
//! maker, Add a .gitignore, Add a licence (Tools) and the references for HTTP status codes and MIME types
//! (Tools, References). What each does is in its own module (`svg_tidy`, `picture_resize`, `qr_code`,
//! `licence_files`, `references`); this is the boxes and putting results in files and at the cursor.

use super::*;
use crate::picture_resize as pr;
use crate::qr_code as qr;

/// Something the menus ask of these tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    TidySvg,
    ResizePictures,
    CropGif,
    ConvertVideos,
    GifFromVideo,
    QrCode,
    AddGitignore,
    AddLicence,
    HttpStatus,
    MimeTypes,
}

impl Action {
    /// Whether it means something with no file open (all but Tidy SVG).
    pub fn works_without_file(self) -> bool {
        self != Action::TidySvg
    }
}

#[derive(Default)]
pub(super) struct AssetTools {
    /// The last WebP choice (lossless or lossy, and the quality), kept for the session: Resize and convert and Paint's
    /// Save as WebP both start from it and both change it.
    pub(super) webp: crate::webp_lossy::Choice,
    tidy: Option<Tidy>,
    pictures: Option<Pictures>,
    qr: Option<QrTool>,
    ignore: Option<Ignore>,
    licence: Option<LicenceTool>,
    refs: Option<Refs>,
}

struct Tidy {
    options: crate::svg_tidy::Options,
    /// The result for the document and options it was made for.
    made: Option<((u64, u64, bool), crate::svg_tidy::Options, usize, Result<String, String>)>,
}

struct Pictures {
    options: pr::Options,
    /// The picture in front: its name and bytes.
    front: Option<(String, Vec<u8>)>,
    files: Vec<PathBuf>,
    folder: Option<PathBuf>,
    said: Vec<String>,
}

struct QrTool {
    text: String,
    ecc: qr::Ecc,
    module: usize,
    margin: usize,
    least: usize,
    fg: [u8; 3],
    bg: [u8; 3],
    said: String,
    made: Option<(String, qr::Ecc, usize, usize, [u8; 3], [u8; 3], Result<qr::Qr, String>, Option<egui::TextureHandle>)>,
}

struct Ignore {
    chosen: Vec<bool>,
    said: String,
}

struct LicenceTool {
    chosen: usize,
    year: String,
    name: String,
    replace: bool,
    said: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RefTab {
    Status,
    Mime,
}

struct Refs {
    tab: RefTab,
    query: String,
}

/// Lossless or lossy for a WebP picture, and a lossy one's quality. Paint's Save as WebP box shows the same.
pub(super) fn webp_choice_ui(ui: &mut egui::Ui, choice: &mut crate::webp_lossy::Choice) {
    ui.horizontal(|ui| {
        ui.radio_value(&mut choice.lossy, false, crate::i18n::tr("Lossless"));
        ui.radio_value(&mut choice.lossy, true, crate::i18n::tr("Lossy"));
        if choice.lossy {
            ui.label(crate::i18n::tr("Quality"));
            let mut q = u32::from(choice.quality);
            ui.add(egui::Slider::new(&mut q, 0..=100));
            choice.quality = q as u8;
        }
    });
    ui.weak(if choice.lossy {
        crate::i18n::tr("Lossy is much smaller for photographs, but loses fine detail. Transparency is kept exactly.")
    } else {
        crate::i18n::tr("Lossless keeps every pixel exactly, and suits drawings and pixel art.")
    });
}

/// Where a file goes: the project's folder, else the folder the file in front is in.
fn pick_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

impl Limoniter {
    pub(super) fn assets_command(&mut self, action: Action) {
        match action {
            Action::TidySvg => {
                if self.no_file() || self.docs[self.active].hex_mode || !crate::svg_tidy::looks_like_svg(&self.docs[self.active].text.selection_or_all().unwrap_or_default()) {
                    self.message("Tidy SVG", crate::i18n::tr("Open an SVG drawing (or select the SVG in a file) to tidy.").into());
                    return;
                }
                self.assets.tidy.get_or_insert_with(|| Tidy { options: Default::default(), made: None });
            }
            Action::ResizePictures => {
                if self.assets.pictures.is_none() {
                    let options = pr::Options { webp: self.assets.webp, ..Default::default() };
                    let mut p = Pictures { options, front: None, files: Vec::new(), folder: None, said: Vec::new() };
                    self.assets_front_picture(&mut p);
                    self.assets.pictures = Some(p);
                }
            }
            Action::CropGif => self.open_gif_box(),
            Action::ConvertVideos => self.open_convert_videos(Vec::new(), &self.window_ctx()),
            Action::GifFromVideo => self.open_video_gif_box(),
            Action::QrCode => {
                let selected = {
                    let doc = &self.docs[self.active];
                    (!self.no_file() && !doc.hex_mode && doc.text.has_selection()).then(|| doc.text.selection_text())
                };
                match (&mut self.assets.qr, selected) {
                    (Some(q), Some(text)) => q.text = text,
                    (None, selected) => {
                        self.assets.qr = Some(QrTool { text: selected.unwrap_or_else(|| "https://".into()), ecc: qr::Ecc::M, module: 8, margin: 4, least: 1, fg: [0, 0, 0], bg: [255, 255, 255], said: String::new(), made: None })
                    }
                    _ => {}
                }
            }
            Action::AddGitignore => {
                if self.assets.ignore.is_none() {
                    let mut chosen = vec![false; crate::licence_files::TEMPLATES.len()];
                    if let Some(folder) = self.assets_folder() {
                        for i in crate::licence_files::suggest(&folder) {
                            chosen[i] = true;
                        }
                    }
                    self.assets.ignore = Some(Ignore { chosen, said: String::new() });
                }
            }
            Action::AddLicence => {
                use chrono::Datelike;
                self.assets.licence.get_or_insert_with(|| LicenceTool { chosen: 0, year: chrono::Local::now().year().to_string(), name: String::new(), replace: false, said: String::new() });
            }
            Action::HttpStatus => self.assets.refs = Some(Refs { tab: RefTab::Status, query: String::new() }),
            Action::MimeTypes => self.assets.refs = Some(Refs { tab: RefTab::Mime, query: String::new() }),
        }
    }

    fn assets_folder(&self) -> Option<PathBuf> {
        if let Some(project) = &self.project {
            return Some(project.folder());
        }
        if self.no_file() {
            return None;
        }
        self.docs[self.active].path.as_deref().and_then(Path::parent).map(Path::to_path_buf)
    }

    fn assets_front_picture(&self, p: &mut Pictures) {
        p.front = None;
        if self.no_file() {
            return;
        }
        let name = pick_name(&self.docs[self.active].path_or_name());
        let name = name.rsplit('\u{203A}').next().unwrap_or(&name).trim().to_string();
        if pr::is_picture_name(&name) {
            p.front = Some((name, self.document_bytes()));
        }
    }

    pub(super) fn assets_windows(&mut self, ctx: &Context) {
        self.assets_tidy_window(ctx);
        self.assets_pictures_window(ctx);
        self.assets_qr_window(ctx);
        self.assets_ignore_window(ctx);
        self.assets_licence_window(ctx);
        self.assets_refs_window(ctx);
    }

    fn assets_tidy_window(&mut self, ctx: &Context) {
        let Some(mut tidy) = self.assets.tidy.take() else { return };
        let doc = &self.docs[self.active];
        let key = (doc.id, doc.text.version(), doc.text.has_selection());
        let stale = tidy.made.as_ref().is_none_or(|(k, o, _, _)| *k != key || *o != tidy.options);
        if stale && !self.no_file() && !doc.hex_mode {
            let source = doc.text.selection_or_all();
            let (before, result) = match source {
                Some(text) => (text.len(), crate::svg_tidy::tidy(&text, &tidy.options)),
                None => (0, Err(crate::i18n::tr("This file is too large to tidy as a whole. Select the part you want instead.").to_string())),
            };
            tidy.made = Some((key, tidy.options.clone(), before, result));
        }
        let mut open = true;
        let mut apply = None;
        crate::fit::Dialog::new(crate::i18n::tr("Tidy SVG")).open(&mut open).resizable(false).default_pos([120.0, 80.0]).show(ctx, |ui| {
            use crate::svg_tidy::Layout;
            let o = &mut tidy.options;
            ui.checkbox(&mut o.editor, crate::i18n::tr("Editor leftovers (Inkscape, Illustrator, Sketch): metadata, namespaces, DOCTYPE"));
            ui.checkbox(&mut o.comments, crate::i18n::tr("Comments"));
            ui.checkbox(&mut o.empty_groups, crate::i18n::tr("Empty groups"));
            ui.checkbox(&mut o.defaults, crate::i18n::tr("Attributes that only say the default"));
            ui.checkbox(&mut o.colours, crate::i18n::tr("Shorten colours"));
            ui.checkbox(&mut o.declaration, crate::i18n::tr("Leave out the XML declaration"));
            ui.horizontal(|ui| {
                let mut on = o.round.is_some();
                ui.checkbox(&mut on, crate::i18n::tr("Round numbers to"));
                let mut places = o.round.unwrap_or(3);
                ui.add_enabled(on, egui::DragValue::new(&mut places).range(0..=8).suffix(crate::i18n::tr(" places")));
                o.round = on.then_some(places);
            });
            ui.horizontal(|ui| {
                for l in Layout::ALL {
                    ui.selectable_value(&mut o.layout, l, crate::i18n::tr(l.label()));
                }
            });
            ui.separator();
            match &tidy.made {
                Some((_, _, before, Ok(text))) => {
                    let (b, a) = (*before, text.len());
                    let saved = if b > 0 { 100.0 - a as f64 * 100.0 / b as f64 } else { 0.0 };
                    ui.label(crate::i18n::tf!("{} to {} ({:.0}% smaller)", pr::size_text(b), pr::size_text(a), saved));
                    if ui.button(crate::i18n::tr("Tidy")).clicked() {
                        apply = Some(text.clone());
                    }
                }
                Some((_, _, _, Err(problem))) => {
                    ui.colored_label(ui.visuals().warn_fg_color, problem);
                }
                None => {
                    ui.label(crate::i18n::tr("Open an SVG drawing to tidy."));
                }
            }
        });
        if let Some(text) = apply {
            // One undo puts the file back.
            let buffer = &mut self.doc().text;
            let whole = !buffer.has_selection();
            buffer.replace_selection_or_all(&text);
            if whole {
                buffer.move_caret(0, 0, false);
            }
        }
        if open {
            self.assets.tidy = Some(tidy);
        }
    }

    fn assets_pictures_window(&mut self, ctx: &Context) {
        let Some(mut p) = self.assets.pictures.take() else { return };
        let mut open = true;
        let mut crop_gif = false;
        let (mut refresh, mut save_front, mut choose, mut run_batch, mut folder_pick) = (false, false, false, false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Resize and convert pictures")).open(&mut open).resizable(false).default_pos([140.0, 70.0]).show(ctx, |ui| {
            let o = &mut p.options;
            ui.horizontal(|ui| {
                for by in pr::By::ALL {
                    ui.selectable_value(&mut o.by, by, crate::i18n::tr(by.label()));
                }
            });
            ui.horizontal(|ui| match o.by {
                pr::By::Width => {
                    ui.add(egui::DragValue::new(&mut o.width).range(1..=pr::MOST_SIDE).suffix(" px"));
                }
                pr::By::Height => {
                    ui.add(egui::DragValue::new(&mut o.height).range(1..=pr::MOST_SIDE).suffix(" px"));
                }
                pr::By::Percent => {
                    ui.add(egui::DragValue::new(&mut o.percent).range(1.0..=1000.0).suffix(" %"));
                }
                pr::By::Box => {
                    ui.add(egui::DragValue::new(&mut o.width).range(1..=pr::MOST_SIDE).suffix(" px"));
                    ui.label("\u{D7}");
                    ui.add(egui::DragValue::new(&mut o.height).range(1..=pr::MOST_SIDE).suffix(" px"));
                    for m in pr::Mode::ALL {
                        ui.selectable_value(&mut o.mode, m, crate::i18n::tr(m.label()));
                    }
                }
            });
            ui.checkbox(&mut o.never_enlarge, crate::i18n::tr("Never make a picture bigger"));
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Write as"));
                for f in pr::Format::ALL {
                    ui.selectable_value(&mut o.format, f, crate::i18n::tr(f.label()));
                }
            });
            if o.format == pr::Format::WebP {
                webp_choice_ui(ui, &mut o.webp);
            }
            if matches!(o.format, pr::Format::Jpeg | pr::Format::Avif) {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Quality"));
                    let mut q = u32::from(o.quality);
                    ui.add(egui::Slider::new(&mut q, 1..=100));
                    o.quality = q as u8;
                    ui.label(crate::i18n::tr("Behind see-through parts"));
                    crate::colour_edit::colour_button_rgb(ui, &mut o.background);
                });
            }
            if o.format == pr::Format::Avif {
                ui.weak(crate::i18n::tr("AVIF takes a few seconds for a large picture."));
            }
            ui.separator();
            ui.strong(crate::i18n::tr("The picture in front"));
            match &p.front {
                // Any of these kinds would keep only its first frame, so it has a box of its own.
                Some((name, bytes)) if crate::gif::is_moving(bytes) => {
                    ui.label(crate::i18n::tf!("{name} moves, and these kinds of picture don't. To keep it moving, crop or resize it as a GIF."));
                    crop_gif = ui.button(crate::i18n::tr("Crop, resize and trim a GIF\u{2026}")).clicked();
                }
                Some((name, bytes)) => {
                    match crate::quantise::read_picture(name, bytes) {
                        Ok(img) => {
                            let to = pr::target_size(img.width, img.height, o);
                            ui.label(crate::i18n::tf!("{name}: {}\u{D7}{} ({}) will be {}\u{D7}{}", img.width, img.height, pr::size_text(bytes.len()), to.0, to.1));
                        }
                        Err(e) => {
                            ui.colored_label(ui.visuals().warn_fg_color, e);
                        }
                    }
                    save_front = ui.button(crate::i18n::tr("Save the new picture\u{2026}")).clicked();
                }
                None => {
                    ui.label(crate::i18n::tr("No PNG, JPEG, WebP or GIF picture is in front."));
                }
            }
            refresh = ui.button(crate::i18n::tr("Use the picture in front")).clicked();
            ui.separator();
            ui.strong(crate::i18n::tr("Files"));
            ui.horizontal(|ui| {
                choose = ui.button(crate::i18n::tr("Choose pictures\u{2026}")).clicked();
                folder_pick = ui.button(crate::i18n::tr("Folder for the results\u{2026}")).clicked();
                if p.folder.is_some() && ui.button(crate::i18n::tr("Beside the originals")).clicked() {
                    p.folder = None;
                }
            });
            ui.label(match &p.folder {
                Some(f) => crate::i18n::tf!("{} chosen; results go in {}", p.files.len(), f.display()),
                None => crate::i18n::tf!("{} chosen; results go beside the originals", p.files.len()),
            });
            if ui.add_enabled(!p.files.is_empty(), egui::Button::new(crate::i18n::tr("Convert the files"))).clicked() {
                run_batch = true;
            }
            if !p.said.is_empty() {
                egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                    for line in &p.said {
                        ui.label(line);
                    }
                });
            }
        });
        self.assets.webp = p.options.webp;
        if crop_gif {
            self.open_gif_box();
        }
        if refresh {
            self.assets_front_picture(&mut p);
        }
        if choose && let Some(files) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose pictures")).add_filter(crate::i18n::tr("Pictures"), &["png", "jpg", "jpeg", "webp", "gif"]).pick_files() {
            p.files = files;
            p.said.clear();
        }
        if folder_pick && let Some(f) = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("Folder for the results")).pick_folder() {
            p.folder = Some(f);
        }
        if run_batch {
            p.said = pr::batch(&p.files, p.folder.as_deref(), &p.options);
        }
        if save_front && let Some((name, bytes)) = p.front.clone() {
            match pr::convert(&name, &bytes, &p.options) {
                Ok(made) => {
                    let default = pr::output_name(&name, made.to, p.options.format);
                    let ext = p.options.format.extension();
                    if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the new picture")).set_file_name(default).add_filter(p.options.format.label(), &[ext]).save_file() {
                        match codec::write_file(&path, &made.bytes) {
                            Ok(()) => p.said = vec![pr::result_line(&name, bytes.len(), &made, made.bytes.len())],
                            Err(e) => self.message("Resize and convert pictures", crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display())),
                        }
                    }
                }
                Err(e) => self.message("Resize and convert pictures", e),
            }
        }
        if open {
            self.assets.pictures = Some(p);
        }
    }

    fn assets_qr_window(&mut self, ctx: &Context) {
        let Some(mut q) = self.assets.qr.take() else { return };
        // Make the code again when anything it depends on has changed.
        let same = q.made.as_ref().is_some_and(|m| m.0 == q.text && m.1 == q.ecc && m.2 == q.module && m.3 == q.margin && m.4 == q.fg && m.5 == q.bg);
        if !same {
            let result = qr::encode(q.text.as_bytes(), q.ecc, q.least, None);
            let texture = result.as_ref().ok().map(|code| {
                let (w, h, rgba) = code.rgba(q.module.clamp(1, 16), q.margin, q.fg, q.bg);
                ctx.load_texture("qr-code", egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), egui::TextureOptions::NEAREST)
            });
            q.made = Some((q.text.clone(), q.ecc, q.module, q.margin, q.fg, q.bg, result, texture));
        }
        let mut open = true;
        let (mut save_png, mut save_svg, mut copy, mut insert) = (false, false, false, false);
        crate::fit::Dialog::new(crate::i18n::tr("QR code maker")).open(&mut open).resizable(false).default_pos([160.0, 60.0]).show(ctx, |ui| {
            ui.add(egui::TextEdit::multiline(&mut q.text).desired_width(360.0).desired_rows(3).hint_text(crate::i18n::tr("Text or a web address")));
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Error correction"));
                for e in qr::Ecc::ALL {
                    ui.selectable_value(&mut q.ecc, e, e.letter()).on_hover_text(match e {
                        qr::Ecc::L => crate::i18n::tr("About 7% can be lost"),
                        qr::Ecc::M => crate::i18n::tr("About 15% can be lost"),
                        qr::Ecc::Q => crate::i18n::tr("About 25% can be lost"),
                        qr::Ecc::H => crate::i18n::tr("About 30% can be lost"),
                    });
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Pixels a square"));
                ui.add(egui::DragValue::new(&mut q.module).range(1..=64));
                ui.label(crate::i18n::tr("Margin (squares)"));
                ui.add(egui::DragValue::new(&mut q.margin).range(0..=16));
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Dark"));
                crate::colour_edit::colour_button_rgb(ui, &mut q.fg);
                ui.label(crate::i18n::tr("Light"));
                crate::colour_edit::colour_button_rgb(ui, &mut q.bg);
            });
            match q.made.as_ref().map(|m| (&m.6, &m.7)) {
                Some((Ok(code), texture)) => {
                    ui.label(crate::i18n::tf!("Version {}, {}\u{D7}{} squares, mask {}", code.version, code.size(), code.size(), code.mask));
                    if let Some(t) = texture {
                        let side = t.size_vec2();
                        let scale = (300.0 / side.x.max(side.y)).min(1.0);
                        ui.add(egui::Image::new(t).fit_to_exact_size(side * scale));
                    }
                    ui.horizontal(|ui| {
                        save_png = ui.button(crate::i18n::tr("Save as PNG\u{2026}")).clicked();
                        save_svg = ui.button(crate::i18n::tr("Save as SVG\u{2026}")).clicked();
                        copy = ui.button(crate::i18n::tr("Copy the picture")).clicked();
                        insert = ui.button(crate::i18n::tr("Put in as SVG text")).clicked();
                    });
                }
                Some((Err(e), _)) => {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
                None => {}
            }
            if !q.said.is_empty() {
                ui.label(&q.said);
            }
        });
        let code = q.made.as_ref().and_then(|m| m.6.as_ref().ok()).cloned();
        if let Some(code) = code {
            let (module, margin, fg, bg) = (q.module.max(1), q.margin, q.fg, q.bg);
            if save_png && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the QR code")).set_file_name("qr-code.png").add_filter(crate::i18n::tr("PNG picture"), &["png"]).save_file() {
                q.said = match code.png(module, margin, fg, bg).and_then(|b| codec::write_file(&path, &b).map_err(|e| e.to_string())) {
                    Ok(()) => crate::i18n::tr("Saved.").to_string(),
                    Err(e) => e,
                };
            }
            if save_svg && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the QR code")).set_file_name("qr-code.svg").add_filter("SVG", &["svg"]).save_file() {
                q.said = match codec::write_file(&path, code.svg(module, margin, fg, bg).as_bytes()) {
                    Ok(()) => crate::i18n::tr("Saved.").to_string(),
                    Err(e) => e.to_string(),
                };
            }
            if copy {
                let (w, h, rgba) = code.rgba(module, margin, fg, bg);
                let image = arboard::ImageData { width: w, height: h, bytes: std::borrow::Cow::Borrowed(&rgba) };
                q.said = match arboard::Clipboard::new().and_then(|mut c| c.set_image(image)) {
                    Ok(()) => crate::i18n::tr("The picture is on the clipboard.").to_string(),
                    Err(e) => e.to_string(),
                };
            }
            if insert {
                self.insert_from_tool("QR code maker", &code.svg(module, margin, fg, bg));
            }
        }
        if open {
            self.assets.qr = Some(q);
        }
    }

    fn assets_ignore_window(&mut self, ctx: &Context) {
        use crate::licence_files::{TEMPLATES, gitignore_text, merge_into};
        let Some(mut st) = self.assets.ignore.take() else { return };
        let folder = self.assets_folder();
        let mut open = true;
        let (mut write, mut insert, mut like_git) = (false, false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Add a .gitignore")).open(&mut open).resizable(false).default_pos([180.0, 60.0]).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                let mut group = "";
                for (i, t) in TEMPLATES.iter().enumerate() {
                    if t.group != group {
                        group = t.group;
                        ui.strong(crate::i18n::tr(match group {
                            "Language" => "Languages",
                            "Tool" => "Tools",
                            _ => "Systems",
                        }));
                    }
                    ui.checkbox(&mut st.chosen[i], t.name);
                }
            });
            match &folder {
                Some(f) => ui.label(crate::i18n::tf!("For the folder {}", f.display())),
                None => ui.weak(crate::i18n::tr("Open a file or a project to say which folder.")),
            };
            ui.horizontal(|ui| {
                write = ui.add_enabled(folder.is_some(), egui::Button::new(crate::i18n::tr("Add to the folder's .gitignore"))).clicked();
                insert = ui.button(crate::i18n::tr("Put in at the cursor")).clicked();
                like_git = ui.add_enabled(folder.is_some(), egui::Button::new(crate::i18n::tr("Choose what Git setup would"))).clicked();
            });
            if !st.said.is_empty() {
                ui.label(&st.said);
            }
        });
        let chosen: Vec<usize> = st.chosen.iter().enumerate().filter(|(_, c)| **c).map(|(i, _)| i).collect();
        if like_git && let Some(f) = &folder {
            // The starting file git init writes, used as it is.
            st.chosen.iter_mut().for_each(|c| *c = false);
            for i in crate::licence_files::suggest(f) {
                st.chosen[i] = true;
            }
        }
        if insert {
            self.insert_from_tool("Add a .gitignore", &gitignore_text(&chosen));
        }
        if write && let Some(f) = &folder {
            let path = f.join(".gitignore");
            let existing = std::fs::read_to_string(&path).unwrap_or_default();
            let text = if existing.is_empty() { gitignore_text(&chosen) } else { merge_into(&existing, &gitignore_text(&chosen)) };
            st.said = match std::fs::write(&path, text) {
                Ok(()) => crate::i18n::tf!("Written to {}", path.display()),
                Err(e) => crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()),
            };
        }
        if open {
            self.assets.ignore = Some(st);
        }
    }

    fn assets_licence_window(&mut self, ctx: &Context) {
        use crate::licence_files::{LICENCES, licence_text, spdx_line};
        let Some(mut st) = self.assets.licence.take() else { return };
        let folder = self.assets_folder();
        let mut open = true;
        let (mut create, mut insert, mut spdx, mut copy) = (false, false, false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Add a licence")).open(&mut open).resizable(false).default_pos([200.0, 70.0]).show(ctx, |ui| {
            for (i, l) in LICENCES.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut st.chosen, i, format!("{} ({})", l.name, l.spdx));
                });
                if st.chosen == i {
                    ui.weak(crate::i18n::tr(l.summary));
                }
            }
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Year"));
                ui.add(egui::TextEdit::singleline(&mut st.year).desired_width(50.0));
                ui.label(crate::i18n::tr("Name"));
                ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(180.0));
            });
            if !LICENCES[st.chosen].fills_in {
                ui.weak(crate::i18n::tr("This licence's text has no place for a year or name, and is used word for word."));
            }
            match &folder {
                Some(f) => ui.label(crate::i18n::tf!("For the folder {}", f.display())),
                None => ui.weak(crate::i18n::tr("Open a file or a project to say which folder.")),
            };
            ui.checkbox(&mut st.replace, crate::i18n::tr("Replace a LICENSE file that is there"));
            ui.horizontal(|ui| {
                create = ui.add_enabled(folder.is_some(), egui::Button::new(crate::i18n::tr("Create LICENSE"))).clicked();
                insert = ui.button(crate::i18n::tr("Put the text in at the cursor")).clicked();
                spdx = ui.button(crate::i18n::tr("Put the SPDX line in")).clicked();
                copy = ui.button(crate::i18n::tr("Copy")).clicked();
            });
            if !st.said.is_empty() {
                ui.label(&st.said);
            }
        });
        let l = &LICENCES[st.chosen];
        let text = licence_text(l, st.year.trim(), st.name.trim());
        if insert {
            self.insert_from_tool("Add a licence", &text);
        }
        if spdx {
            self.insert_from_tool("Add a licence", &format!("{}\n", spdx_line(l)));
        }
        if copy {
            ctx.copy_text(text.clone());
            st.said = crate::i18n::tr("Copied.").to_string();
        }
        if create && let Some(f) = &folder {
            let path = f.join("LICENSE");
            st.said = if path.exists() && !st.replace {
                crate::i18n::tr("A LICENSE file is already there. Tick Replace to write over it.").to_string()
            } else {
                match std::fs::write(&path, text) {
                    Ok(()) => crate::i18n::tf!("Written to {}", path.display()),
                    Err(e) => crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()),
                }
            };
        }
        if open {
            self.assets.licence = Some(st);
        }
    }

    fn assets_refs_window(&mut self, ctx: &Context) {
        use crate::references as r;
        let Some(mut st) = self.assets.refs.take() else { return };
        let mut open = true;
        let mut put: Option<String> = None;
        let mut copy: Option<String> = None;
        let mine = (!self.no_file()).then(|| pick_name(&self.docs[self.active].path_or_name())).and_then(|n| r::mime_for_name(&n).map(|m| (n, m)));
        crate::fit::Dialog::new(crate::i18n::tr("References")).open(&mut open).resizable(true).default_width(560.0).default_pos([200.0, 60.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut st.tab, RefTab::Status, crate::i18n::tr("HTTP status codes"));
                ui.selectable_value(&mut st.tab, RefTab::Mime, crate::i18n::tr("MIME types"));
                ui.add(egui::TextEdit::singleline(&mut st.query).hint_text(crate::i18n::tr("Search")).desired_width(180.0));
            });
            if st.tab == RefTab::Mime
                && let Some((name, m)) = &mine
            {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tf!("{name} is {}", m.kind));
                    if ui.small_button(crate::i18n::tr("Put in")).clicked() {
                        put = Some(m.kind.to_string());
                    }
                });
            }
            ui.separator();
            egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| match st.tab {
                RefTab::Status => {
                    let found = r::find_status(&st.query);
                    if found.is_empty() {
                        ui.label(crate::i18n::tr("Nothing matches."));
                    }
                    for s in found {
                        ui.horizontal_wrapped(|ui| {
                            ui.monospace(s.code.to_string());
                            ui.strong(s.name);
                            ui.weak(crate::i18n::tr(r::class_of(s.code)));
                            if !s.registered {
                                ui.weak(crate::i18n::tr("(not registered)"));
                            }
                            if ui.small_button(crate::i18n::tr("Copy")).clicked() {
                                copy = Some(r::status_line(s));
                            }
                            if ui.small_button(crate::i18n::tr("Put in")).clicked() {
                                put = Some(r::status_line(s));
                            }
                        });
                        ui.label(s.text);
                        ui.add_space(4.0);
                    }
                }
                RefTab::Mime => {
                    let found = r::find_mime(&st.query);
                    if found.is_empty() {
                        ui.label(crate::i18n::tr("Nothing matches."));
                    }
                    for m in found {
                        ui.horizontal_wrapped(|ui| {
                            ui.monospace(m.kind);
                            if !m.extensions.is_empty() {
                                ui.weak(m.extensions.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" "));
                            }
                            ui.label(m.note);
                            if ui.small_button(crate::i18n::tr("Copy")).clicked() {
                                copy = Some(m.kind.to_string());
                            }
                            if ui.small_button(crate::i18n::tr("Put in")).clicked() {
                                put = Some(m.kind.to_string());
                            }
                        });
                    }
                }
            });
        });
        if let Some(text) = copy {
            ctx.copy_text(text);
        }
        if let Some(text) = put {
            self.insert_from_tool("References", &text);
        }
        if open {
            self.assets.refs = Some(st);
        }
    }

    /// Each window at a setting, for a picture of it ("tidy", "pictures", "pictures/webp", "gif/80x80/top", "qr/H", "ignore", "licence",
    /// "status/404", "mime/png").
    pub(super) fn assets_screenshot_step(&mut self, value: &str) {
        let (which, arg) = value.split_once('/').unwrap_or((value, ""));
        match which {
            "tidy" => self.assets_command(Action::TidySvg),
            "pictures" => {
                self.assets_command(Action::ResizePictures);
                // "pictures/webp" shows the WebP choice, lossy with its quality.
                if arg == "webp"
                    && let Some(p) = self.assets.pictures.as_mut()
                {
                    p.options.format = pr::Format::WebP;
                    p.options.webp.lossy = true;
                }
            }
            "gif" => self.gif_screenshot_step(arg, false),
            "video-gif" => self.gif_screenshot_step(arg, true),
            "qr" => {
                self.assets_command(Action::QrCode);
                if let Some(q) = self.assets.qr.as_mut() {
                    q.text = "https://limoniter.example/".into();
                    q.ecc = qr::Ecc::from_key(arg).unwrap_or_default();
                }
            }
            "ignore" => self.assets_command(Action::AddGitignore),
            "licence" => self.assets_command(Action::AddLicence),
            "status" | "mime" => {
                self.assets_command(if which == "status" { Action::HttpStatus } else { Action::MimeTypes });
                if let Some(r) = self.assets.refs.as_mut() {
                    r.query = arg.to_string();
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "assets_host_tests.rs"]
mod tests;
