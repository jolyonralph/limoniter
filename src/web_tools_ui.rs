//! The windows of Tools, Web: the shadow builder, the easing curve builder, the CSS units converter and the palette
//! from a colour. What each holds and works out is in `css_shadow`, `css_easing`, `css_units` and `css_palette`; the
//! editor's side (inserting, saving, the cursor) is `web_tools_host`.

use crate::colour_picker::Rgb;
use crate::css_easing::{self as easing, Bezier, Curve, Jump};
use crate::css_palette::{self as palette, Harmony};
use crate::css_shadow::{self as shadow, Kind, Layer, Preset};
use crate::css_units::{self as units, Unit};
use crate::gradient_css::Scale;
use crate::i18n::tr;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// What a window asks the editor for.
pub enum Asked {
    /// Text at the cursor.
    Insert(String),
    Copy(String),
    /// Text for a file: its start name and extension.
    Save(String, String, &'static str),
    /// A table of numbers, for the file's language.
    Table(Vec<i64>),
    /// The length at the cursor, to work from.
    TakeValue,
    /// Text to put where the length was taken from, or at the cursor.
    PutIn(String),
}

fn c32(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

/// A read-only box of what's written, with Insert and Copy under it.
fn output(ui: &mut Ui, text: &str, rows: usize, asked: &mut Option<Asked>) {
    let mut shown = text;
    ui.add(egui::TextEdit::multiline(&mut shown).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(rows));
    ui.horizontal(|ui| {
        if ui.button(tr("Put in at the cursor")).clicked() {
            *asked = Some(Asked::Insert(format!("{text}\n")));
        }
        if ui.button(tr("Copy")).clicked() {
            *asked = Some(Asked::Copy(text.to_string()));
        }
    });
}

fn name_tabs<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, all: &[(T, &str)]) {
    ui.horizontal(|ui| {
        for (v, name) in all {
            ui.selectable_value(value, *v, tr(name));
        }
    });
}

// ---------- Shadows ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShadowOut {
    #[default]
    Css,
    Tailwind,
    Svg,
}

pub struct ShadowTool {
    pub kind: Kind,
    pub layers: Vec<Layer>,
    pub background: Rgb,
    pub element: Rgb,
    pub sample: String,
    pub out: ShadowOut,
    /// The layer the preview drags (counted from 0).
    pub selected: usize,
    /// While the preview is being dragged: where the layer started and where the pointer did.
    drag: Option<((f32, f32), Pos2)>,
    /// The picture of the box, and what it was drawn from, so it is only drawn again when something changes.
    picture: Option<(String, egui::TextureHandle)>,
}

impl Default for ShadowTool {
    fn default() -> ShadowTool {
        ShadowTool { kind: Kind::Box, layers: Preset::Soft.layers(), background: [241, 245, 249], element: [255, 255, 255], sample: "Shadow".into(), out: ShadowOut::Css, selected: 0, drag: None, picture: None }
    }
}

const PREVIEW: egui::Vec2 = egui::vec2(420.0, 170.0);

impl ShadowTool {
    pub fn text(&self) -> String {
        match self.out {
            ShadowOut::Css => shadow::css(&self.layers, self.kind),
            ShadowOut::Tailwind => shadow::tailwind(&self.layers, self.kind),
            ShadowOut::Svg => shadow::svg_filter(&self.layers, "shadow"),
        }
    }

    /// The box's picture, as a browser would draw it, kept until something it depends on changes.
    fn box_texture(&mut self, ui: &Ui) -> egui::TextureId {
        let key = format!("{:?}{:?}{:?}", self.layers, self.background, self.element);
        if self.picture.as_ref().is_none_or(|(made, _)| *made != key) {
            let (w, h) = (PREVIEW.x as usize, PREVIEW.y as usize);
            let body = shadow::Shape { x: (PREVIEW.x - 150.0) / 2.0, y: (PREVIEW.y - 80.0) / 2.0, width: 150.0, height: 80.0, radius: 8.0 };
            let rgba = shadow::render_box(w, h, body, &self.layers, self.background, self.element);
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            let texture = ui.ctx().load_texture("shadow-preview", image, egui::TextureOptions::LINEAR);
            self.picture = Some((key, texture));
        }
        self.picture.as_ref().map_or(egui::TextureId::default(), |(_, t)| t.id())
    }

    /// The preview, which can be dragged to set the selected layer's x and y (Shift keeps to one axis).
    fn preview(&mut self, ui: &mut Ui) {
        let (rect, response) = ui.allocate_exact_size(PREVIEW, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        match self.kind {
            Kind::Box => {
                let texture = self.box_texture(ui);
                painter.image(texture, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            Kind::Text => {
                painter.rect_filled(rect, 4.0, c32(self.background));
                let font = FontId::proportional(54.0);
                for l in self.layers.iter().rev() {
                    let at = rect.center() + vec2(l.x, l.y);
                    // The blur as copies of the text, each as strong as the Gaussian's weight at its offset.
                    for (dx, dy, weight) in shadow::text_blur_copies(l.blur) {
                        let a = (f32::from(l.alpha) * weight).round().clamp(0.0, 255.0) as u8;
                        if a > 0 {
                            painter.text(at + vec2(dx, dy), Align2::CENTER_CENTER, &self.sample, font.clone(), Color32::from_rgba_unmultiplied(l.rgb[0], l.rgb[1], l.rgb[2], a));
                        }
                    }
                }
                painter.text(rect.center(), Align2::CENTER_CENTER, &self.sample, font, c32(self.element));
            }
        }
        // Dragging moves the selected layer.
        self.selected = self.selected.min(self.layers.len().saturating_sub(1));
        if response.drag_started()
            && let (Some(l), Some(at)) = (self.layers.get(self.selected), response.interact_pointer_pos())
        {
            self.drag = Some(((l.x, l.y), at));
        }
        if response.dragged()
            && let (Some(((x, y), from)), Some(at)) = (self.drag, response.interact_pointer_pos())
            && let Some(l) = self.layers.get_mut(self.selected)
        {
            let shift = ui.input(|i| i.modifiers.shift);
            (l.x, l.y) = shadow::dragged_offset((x, y), (at.x - from.x, at.y - from.y), shift);
            l.x = l.x.clamp(-200.0, 200.0);
            l.y = l.y.clamp(-200.0, 200.0);
        }
        if response.drag_stopped() {
            self.drag = None;
        }
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        }
    }

    pub fn draw(&mut self, ui: &mut Ui) -> Option<Asked> {
        let mut asked = None;
        name_tabs(ui, &mut self.kind, &[(Kind::Box, "box-shadow"), (Kind::Text, "text-shadow")]);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Start from"));
            for p in Preset::ALL {
                if ui.button(tr(p.name())).clicked() {
                    self.layers = p.layers();
                    if p == Preset::Neumorphic {
                        self.background = [224, 229, 236];
                        self.element = [224, 229, 236];
                    }
                }
            }
        });
        self.preview(ui);
        ui.horizontal(|ui| {
            ui.label(tr("Background"));
            crate::colour_edit::colour_button_rgb(ui, &mut self.background);
            ui.label(if self.kind == Kind::Box { tr("Box") } else { tr("Text") });
            crate::colour_edit::colour_button_rgb(ui, &mut self.element);
            if self.kind == Kind::Text {
                ui.add(egui::TextEdit::singleline(&mut self.sample).desired_width(120.0));
            }
        });
        ui.label(RichText::new(tr("Drag the preview to move the layer picked below (its number is lit); hold Shift to keep to one direction.")).small().color(crate::theme::text_dim()));
        ui.separator();
        let (mut remove, mut up, mut down, mut picked) = (None, None, None, None);
        let selected = self.selected;
        let count = self.layers.len();
        let kind = self.kind;
        for (n, l) in self.layers.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(n == selected, format!("{}", n + 1)).on_hover_text(tr("Pick this layer to drag it on the preview")).clicked() {
                    picked = Some(n);
                }
                let value = |ui: &mut Ui, v: &mut f32, name: &str| {
                    ui.label(tr(name));
                    ui.add(egui::DragValue::new(v).speed(0.5).range(-200.0..=200.0).max_decimals(1));
                };
                value(ui, &mut l.x, "x");
                value(ui, &mut l.y, "y");
                value(ui, &mut l.blur, "blur");
                l.blur = l.blur.max(0.0);
                if kind == Kind::Box {
                    value(ui, &mut l.spread, "spread");
                    ui.checkbox(&mut l.inset, tr("inset"));
                }
                let mut c = Color32::from_rgba_unmultiplied(l.rgb[0], l.rgb[1], l.rgb[2], l.alpha);
                if crate::colour_edit::colour_button(ui, &mut c, crate::colour_edit::Alpha::OnlyBlend).changed() {
                    let [r, g, b, a] = c.to_srgba_unmultiplied();
                    (l.rgb, l.alpha) = ([r, g, b], a);
                }
                if ui.add_enabled(n > 0, egui::Button::new("\u{25B2}").small()).on_hover_text(tr("Move up: it goes over the ones below")).clicked() {
                    up = Some(n);
                }
                if ui.add_enabled(n + 1 < count, egui::Button::new("\u{25BC}").small()).on_hover_text(tr("Move down")).clicked() {
                    down = Some(n);
                }
                if ui.add(egui::Button::new("\u{2715}").small()).on_hover_text(tr("Remove this layer")).clicked() {
                    remove = Some(n);
                }
            });
        }
        if let Some(n) = picked {
            self.selected = n;
        }
        if let Some(n) = up {
            self.layers.swap(n, n - 1);
            self.selected = if self.selected == n { n - 1 } else if self.selected == n - 1 { n } else { self.selected };
        }
        if let Some(n) = down {
            self.layers.swap(n, n + 1);
            self.selected = if self.selected == n { n + 1 } else if self.selected == n + 1 { n } else { self.selected };
        }
        if let Some(n) = remove {
            self.layers.remove(n);
            if self.selected >= n {
                self.selected = self.selected.saturating_sub(1);
            }
        }
        if ui.add_enabled(self.layers.len() < 16, egui::Button::new(tr("Add a layer"))).clicked() {
            self.layers.push(Layer::new(0.0, 4.0, 8.0, 0.0, [0, 0, 0], 60));
        }
        ui.separator();
        name_tabs(ui, &mut self.out, &[(ShadowOut::Css, "CSS"), (ShadowOut::Tailwind, "Tailwind"), (ShadowOut::Svg, "SVG filter")]);
        if self.out == ShadowOut::Svg {
            ui.label(RichText::new(tr("For text or a graphic in an SVG: filter=\"url(#shadow)\"")).small().color(crate::theme::text_dim()));
            if let Some(note) = shadow::svg_notes(&self.layers) {
                ui.label(RichText::new(tr(note)).small().color(crate::theme::text_dim()));
            }
        }
        let text = self.text();
        output(ui, &text, if self.out == ShadowOut::Svg { 8 } else { 3 }, &mut asked);
        asked
    }
}

// ---------- Easing ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Bezier,
    Steps,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EasingOut {
    #[default]
    Css,
    Keyframes,
    Table,
}

pub struct EasingTool {
    pub mode: Mode,
    pub bezier: Bezier,
    pub steps: u32,
    pub jump: Jump,
    pub points: Vec<(f64, f64)>,
    pub sample_count: usize,
    pub millis: u32,
    pub name: String,
    pub out: EasingOut,
    pub entries: usize,
    pub top: i64,
}

impl Default for EasingTool {
    fn default() -> EasingTool {
        EasingTool {
            mode: Mode::Bezier,
            bezier: easing::NAMED[1].1,
            steps: 5,
            jump: Jump::End,
            points: vec![(0.0, 0.0), (0.4, 1.1), (0.7, 0.95), (1.0, 1.0)],
            sample_count: 12,
            millis: 1200,
            name: "move".into(),
            out: EasingOut::Css,
            entries: 64,
            top: 255,
        }
    }
}

const GRAPH: egui::Vec2 = egui::vec2(300.0, 300.0);
/// The graph shows progress from this to that, so a curve that overshoots stays in view.
const LOW: f64 = -0.8;
const HIGH: f64 = 1.8;

impl EasingTool {
    pub fn curve(&self) -> Curve {
        match self.mode {
            Mode::Bezier => Curve::Bezier(self.bezier),
            Mode::Steps => Curve::Steps(self.steps, self.jump),
            Mode::Linear => Curve::Linear(self.points.clone()),
        }
    }

    fn to_screen(rect: Rect, x: f64, y: f64) -> Pos2 {
        pos2(rect.left() + x as f32 * rect.width(), rect.bottom() - ((y - LOW) / (HIGH - LOW)) as f32 * rect.height())
    }

    fn from_screen(rect: Rect, p: Pos2) -> (f64, f64) {
        (f64::from((p.x - rect.left()) / rect.width()), LOW + f64::from((rect.bottom() - p.y) / rect.height()) * (HIGH - LOW))
    }

    fn graph(&mut self, ui: &mut Ui) {
        let (rect, background) = ui.allocate_exact_size(GRAPH, Sense::click());
        let painter = ui.painter_at(rect.expand(8.0));
        painter.rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
        let faint = Stroke::new(1.0, crate::theme::text_faint());
        let (a, b) = (Self::to_screen(rect, 0.0, 0.0), Self::to_screen(rect, 1.0, 1.0));
        painter.rect_stroke(Rect::from_two_pos(a, b), 0.0, faint, StrokeKind::Middle);
        let curve = self.curve();
        let line: Vec<Pos2> = (0..=120).map(|i| Self::to_screen(rect, f64::from(i) / 120.0, curve.at(f64::from(i) / 120.0))).collect();
        match self.mode {
            Mode::Bezier => {
                let (p0, p1, p2, p3) = (a, Self::to_screen(rect, self.bezier.x1, self.bezier.y1), Self::to_screen(rect, self.bezier.x2, self.bezier.y2), b);
                painter.line_segment([p0, p1], faint);
                painter.line_segment([p3, p2], faint);
                painter.add(egui::Shape::line(line, Stroke::new(2.5, crate::theme::accent())));
                for (n, p) in [p1, p2].into_iter().enumerate() {
                    let r = ui.interact(Rect::from_center_size(p, vec2(20.0, 20.0)), ui.make_persistent_id(("bezier-handle", n)), Sense::drag());
                    if r.dragged()
                        && let Some(at) = r.interact_pointer_pos()
                    {
                        let (x, y) = Self::from_screen(rect, at);
                        let (x, y) = ((x * 100.0).round() / 100.0, (y * 100.0).round() / 100.0);
                        if n == 0 {
                            self.bezier = Bezier { x1: x, y1: y, ..self.bezier }.clamped();
                        } else {
                            self.bezier = Bezier { x2: x, y2: y, ..self.bezier }.clamped();
                        }
                    }
                    let hot = r.hovered() || r.dragged();
                    painter.circle(p, if hot { 8.0 } else { 6.5 }, crate::theme::accent(), Stroke::new(1.5, Color32::WHITE));
                }
            }
            Mode::Steps => {
                painter.add(egui::Shape::line(line, Stroke::new(2.5, crate::theme::accent())));
            }
            Mode::Linear => {
                painter.add(egui::Shape::line(line, Stroke::new(2.0, crate::theme::accent())));
                let last = self.points.len().saturating_sub(1);
                let mut remove = None;
                for n in 0..self.points.len() {
                    let (x, y) = self.points[n];
                    let p = Self::to_screen(rect, x, y);
                    let r = ui.interact(Rect::from_center_size(p, vec2(16.0, 16.0)), ui.make_persistent_id(("linear-point", n)), Sense::click_and_drag());
                    // Right-click, or Delete with the pointer over it, takes a point away.
                    if r.secondary_clicked() || ((r.hovered() || r.dragged()) && ui.input(|i| i.key_pressed(egui::Key::Delete))) {
                        remove = Some(n);
                    }
                    if r.dragged()
                        && let Some(at) = r.interact_pointer_pos()
                    {
                        let (nx, ny) = Self::from_screen(rect, at);
                        let low = if n == 0 { 0.0 } else { self.points[n - 1].0 };
                        let high = if n == last { 1.0 } else { self.points[n + 1].0 };
                        self.points[n] = ((nx.clamp(low, high) * 100.0).round() / 100.0, (ny.clamp(LOW, HIGH) * 100.0).round() / 100.0);
                    }
                    painter.circle(p, if r.hovered() || r.dragged() { 7.0 } else { 5.0 }, crate::theme::accent(), Stroke::new(1.5, Color32::WHITE));
                }
                if let Some(n) = remove {
                    easing::remove_point(&mut self.points, n);
                } else if background.clicked()
                    && let Some(at) = background.interact_pointer_pos()
                {
                    // A click on empty graph adds a point there. One within reach of a point is that point's click.
                    let (x, y) = Self::from_screen(rect, at);
                    let near = self.points.iter().any(|p| Self::to_screen(rect, p.0, p.1).distance(at) < 10.0);
                    if !near {
                        easing::add_point(&mut self.points, x, y, LOW, HIGH);
                    }
                }
            }
        }
    }

    fn preview(&self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(300.0, 90.0), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
        // The run takes the duration, then rests half a second.
        let time = ui.input(|i| i.time) * 1000.0;
        let cycle = f64::from(self.millis.max(50)) + 500.0;
        let t = ((time % cycle) / f64::from(self.millis.max(50))).min(1.0);
        let p = self.curve().at(t) as f32;
        let track = rect.shrink2(vec2(24.0, 0.0));
        painter.line_segment([pos2(track.left(), rect.top() + 24.0), pos2(track.right(), rect.top() + 24.0)], Stroke::new(1.0, crate::theme::text_faint()));
        painter.circle_filled(pos2(track.left() + p * track.width(), rect.top() + 24.0), 9.0, crate::theme::accent());
        // The box grows and changes colour with the same progress.
        let size = 20.0 + p * 40.0;
        let from = Color32::from_rgb(56, 189, 248);
        let to = Color32::from_rgb(244, 63, 94);
        let mix = p.clamp(0.0, 1.0);
        let colour = Color32::from_rgb((f32::from(from.r()) + (f32::from(to.r()) - f32::from(from.r())) * mix) as u8, (f32::from(from.g()) + (f32::from(to.g()) - f32::from(from.g())) * mix) as u8, (f32::from(from.b()) + (f32::from(to.b()) - f32::from(from.b())) * mix) as u8);
        painter.rect_filled(Rect::from_center_size(pos2(rect.center().x, rect.top() + 62.0), vec2(size.max(2.0), size.max(2.0) * 0.5)), 4.0, colour);
        ui.ctx().request_repaint();
    }

    pub fn draw(&mut self, ui: &mut Ui) -> Option<Asked> {
        let mut asked = None;
        name_tabs(ui, &mut self.mode, &[(Mode::Bezier, "cubic-bezier()"), (Mode::Steps, "steps()"), (Mode::Linear, "linear()")]);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                self.graph(ui);
                self.preview(ui);
                ui.horizontal(|ui| {
                    ui.label(tr("Duration"));
                    ui.add(egui::DragValue::new(&mut self.millis).range(50..=10_000).speed(10).suffix(" ms"));
                });
            });
            ui.vertical(|ui| {
                ui.set_width(300.0);
                match self.mode {
                    Mode::Bezier => {
                        ui.horizontal(|ui| {
                            let b = &mut self.bezier;
                            for (v, lo, hi) in [(&mut b.x1, 0.0, 1.0), (&mut b.y1, LOW, HIGH), (&mut b.x2, 0.0, 1.0), (&mut b.y2, LOW, HIGH)] {
                                ui.add(egui::DragValue::new(v).speed(0.01).range(lo..=hi).max_decimals(3));
                            }
                        });
                        ui.label(RichText::new(tr("Drag the two handles on the graph.")).small().color(crate::theme::text_dim()));
                        ui.label(tr("Named eases"));
                        ui.horizontal_wrapped(|ui| {
                            for (name, b) in easing::NAMED {
                                if ui.selectable_label(self.bezier == b, RichText::new(name).small()).clicked() {
                                    self.bezier = b;
                                }
                            }
                        });
                    }
                    Mode::Steps => {
                        ui.horizontal(|ui| {
                            ui.label(tr("Steps"));
                            ui.add(egui::DragValue::new(&mut self.steps).range(1..=64));
                            egui::ComboBox::from_id_salt("jump").selected_text(self.jump.word()).show_ui(ui, |ui| {
                                for j in Jump::ALL {
                                    ui.selectable_value(&mut self.jump, j, j.word());
                                }
                            });
                        });
                        ui.label(RichText::new(tr("jump-end holds the first value till the first step; jump-start starts one step in; jump-none and jump-both leave out one end.")).small().color(crate::theme::text_dim()));
                    }
                    Mode::Linear => {
                        ui.horizontal(|ui| {
                            ui.label(tr("Points from the curve"));
                            ui.add(egui::DragValue::new(&mut self.sample_count).range(2..=64));
                            if ui.button(tr("Sample the cubic-bezier")).on_hover_text(tr("Replaces the points with ones along the cubic-bezier curve, to start from")).clicked() {
                                self.points = Curve::Bezier(self.bezier).sampled(self.sample_count);
                            }
                        });
                        if ui.button(tr("A bounce")).clicked() {
                            self.points = vec![(0.0, 0.0), (0.36, 1.0), (0.54, 0.75), (0.72, 1.0), (0.82, 0.94), (0.91, 1.0), (0.96, 0.985), (1.0, 1.0)];
                        }
                        let mut remove = None;
                        egui::ScrollArea::vertical().id_salt("linear-points").max_height(140.0).show(ui, |ui| {
                            let len = self.points.len();
                            for n in 0..len {
                                ui.horizontal(|ui| {
                                    let (low, high) = (if n == 0 { 0.0 } else { self.points[n - 1].0 }, if n + 1 == len { 1.0 } else { self.points[n + 1].0 });
                                    let mut pct = self.points[n].0 * 100.0;
                                    ui.add(egui::DragValue::new(&mut pct).range(low * 100.0..=high * 100.0).suffix("%").max_decimals(1));
                                    self.points[n].0 = pct / 100.0;
                                    ui.add(egui::DragValue::new(&mut self.points[n].1).speed(0.01).range(LOW..=HIGH).max_decimals(3));
                                    if ui.add_enabled(len > 2, egui::Button::new("\u{2715}").small()).clicked() {
                                        remove = Some(n);
                                    }
                                });
                            }
                        });
                        if let Some(n) = remove {
                            self.points.remove(n);
                        }
                        if ui.add_enabled(self.points.len() < 64, egui::Button::new(tr("Add a point"))).on_hover_text(tr("Halfway across the widest gap")).clicked() {
                            let at = (1..self.points.len()).max_by(|a, b| (self.points[*a].0 - self.points[a - 1].0).total_cmp(&(self.points[*b].0 - self.points[b - 1].0))).unwrap_or(1);
                            let x = (self.points[at].0 + self.points[at - 1].0) / 2.0;
                            let y = Curve::Linear(self.points.clone()).at(x);
                            self.points.insert(at, (x, y));
                        }
                        ui.label(RichText::new(tr("Click the graph to add a point, drag a point to move it, right-click it or press Delete over it to remove it.")).small().color(crate::theme::text_dim()));
                    }
                }
            });
        });
        ui.separator();
        name_tabs(ui, &mut self.out, &[(EasingOut::Css, "CSS"), (EasingOut::Keyframes, "@keyframes"), (EasingOut::Table, "Table of numbers")]);
        let curve = self.curve();
        match self.out {
            EasingOut::Css => {
                let text = easing::rules(&curve);
                output(ui, &text, 2, &mut asked);
            }
            EasingOut::Keyframes => {
                ui.horizontal(|ui| {
                    ui.label(tr("Name"));
                    ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(120.0));
                });
                let text = easing::keyframes(&curve, &self.name, self.millis);
                output(ui, &text, 9, &mut asked);
            }
            EasingOut::Table => {
                ui.horizontal(|ui| {
                    ui.label(tr("Entries"));
                    ui.add(egui::DragValue::new(&mut self.entries).range(2..=4096));
                    ui.label(tr("Top value"));
                    ui.add(egui::DragValue::new(&mut self.top).range(1..=65535));
                });
                let (values, negative) = easing::table(&curve, self.entries, self.top);
                let preview: Vec<String> = values.iter().take(24).map(ToString::to_string).collect();
                ui.label(RichText::new(format!("{}{}", preview.join(", "), if values.len() > 24 { ", \u{2026}" } else { "" })).monospace());
                ui.label(RichText::new(tr("Progress times the top value, from the start of the curve to its end, written as the table generator writes its tables for the file in front's language.")).small().color(crate::theme::text_dim()));
                if negative {
                    ui.label(RichText::new(tr("The curve goes below zero, so the numbers are signed.")).small().color(crate::theme::text_dim()));
                }
                if ui.button(tr("Put the table in at the cursor")).clicked() {
                    asked = Some(Asked::Table(values));
                }
            }
        }
        asked
    }
}

// ---------- Units ----------

pub struct UnitsTool {
    pub input: String,
    pub unit: Unit,
    pub context: units::Context,
    /// Where the value was taken from, for putting one back: line and characters.
    pub taken: Option<(usize, usize, usize)>,
    pub message: String,
}

impl Default for UnitsTool {
    fn default() -> UnitsTool {
        UnitsTool { input: "16px".into(), unit: Unit::Px, context: units::Context::default(), taken: None, message: String::new() }
    }
}

impl UnitsTool {
    fn value(&self) -> Option<(f64, Unit)> {
        let (v, u) = units::parse(&self.input)?;
        // A bare number takes the unit chosen.
        let bare = self.input.trim().parse::<f64>().is_ok();
        Some((v, if bare { self.unit } else { u }))
    }

    pub fn draw(&mut self, ui: &mut Ui) -> Option<Asked> {
        let mut asked = None;
        egui::Grid::new("units-context").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
            let c = &mut self.context;
            ui.label(tr("Root size"));
            ui.add(egui::DragValue::new(&mut c.root).range(1.0..=200.0).suffix(" px"));
            ui.label(tr("Parent size"));
            ui.add(egui::DragValue::new(&mut c.parent).range(1.0..=400.0).suffix(" px"));
            ui.end_row();
            ui.label(tr("Viewport width"));
            ui.add(egui::DragValue::new(&mut c.width).range(100.0..=10_000.0).suffix(" px"));
            ui.label(tr("height"));
            ui.add(egui::DragValue::new(&mut c.height).range(100.0..=10_000.0).suffix(" px"));
            ui.end_row();
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(tr("Length"));
            ui.add(egui::TextEdit::singleline(&mut self.input).desired_width(110.0).hint_text("1.5rem"));
            egui::ComboBox::from_id_salt("units-bare").selected_text(self.unit.word()).width(60.0).show_ui(ui, |ui| {
                for u in Unit::ALL {
                    ui.selectable_value(&mut self.unit, u, u.word());
                }
            }).response.on_hover_text(tr("The unit for a number typed with none"));
            if ui.button(tr("Take the one at the cursor")).on_hover_text(tr("Reads the length (such as 12px or 1.5rem) the cursor is in")).clicked() {
                asked = Some(Asked::TakeValue);
            }
        });
        if !self.message.is_empty() {
            ui.label(RichText::new(&self.message).small().color(crate::theme::text_dim()));
        }
        match self.value() {
            None => {
                ui.colored_label(crate::theme::rainbow_mistake(), tr("Type a number with a unit, such as 1.5rem."));
            }
            Some((v, u)) => {
                egui::Grid::new("units-all").num_columns(3).striped(true).spacing([14.0, 3.0]).show(ui, |ui| {
                    for (to, value) in self.context.all(v, u) {
                        ui.label(RichText::new(units::write(value, to)).monospace());
                        ui.label(RichText::new(if to.approximate() { tr("about").to_string() } else { String::new() }).small().color(crate::theme::text_dim()));
                        ui.horizontal(|ui| {
                            if ui.small_button(if self.taken.is_some() { tr("Put in") } else { tr("Insert") }).on_hover_text(tr("Replaces the length taken from the file, or goes in at the cursor")).clicked() {
                                asked = Some(Asked::PutIn(units::write(value, to)));
                            }
                            if ui.small_button(tr("Copy")).clicked() {
                                asked = Some(Asked::Copy(units::write(value, to)));
                            }
                        });
                        ui.end_row();
                    }
                });
                ui.label(RichText::new(tr("% is of the parent size; ch and ex take half the parent size, as most fonts have them; 96 pixels to the inch.")).small().color(crate::theme::text_dim()));
            }
        }
        asked
    }
}

// ---------- Palettes ----------

pub struct PaletteTool {
    pub base: Rgb,
    pub hex: String,
    pub harmony: Harmony,
    pub steps: usize,
    pub form: Scale,
    pub name: String,
}

impl Default for PaletteTool {
    fn default() -> PaletteTool {
        PaletteTool { base: [0, 122, 204], hex: "#007acc".into(), harmony: Harmony::Triadic, steps: 7, form: Scale::Variables, name: "brand".into() }
    }
}

impl PaletteTool {
    pub fn set_base(&mut self, rgb: Rgb) {
        self.base = rgb;
        self.hex = crate::gradient_css::hex(rgb);
    }

    pub fn colours(&self) -> Vec<Rgb> {
        palette::for_form(self.base, self.harmony, self.steps, self.form)
    }

    pub fn draw(&mut self, ui: &mut Ui) -> Option<Asked> {
        let mut asked = None;
        ui.horizontal(|ui| {
            ui.label(tr("Colour"));
            let mut rgb = self.base;
            if crate::colour_edit::colour_button_rgb(ui, &mut rgb).changed() {
                self.set_base(rgb);
            }
            if ui.add(egui::TextEdit::singleline(&mut self.hex).desired_width(80.0)).changed()
                && let Some((rgb, _)) = crate::colour_picker::parse_web(&self.hex)
            {
                self.base = rgb;
            }
            ui.label(RichText::new(crate::colour_picker::oklch_text(self.base)).small().color(crate::theme::text_dim()));
        });
        ui.horizontal(|ui| {
            ui.label(tr("Palette"));
            egui::ComboBox::from_id_salt("harmony").selected_text(tr(self.harmony.name())).show_ui(ui, |ui| {
                for h in Harmony::ALL {
                    ui.selectable_value(&mut self.harmony, h, tr(h.name())).on_hover_text(tr(h.hint()));
                }
            });
            ui.label(tr("Steps"));
            ui.add(egui::DragValue::new(&mut self.steps).range(2..=24)).on_hover_text(tr("For monochrome, tints, shades and tones"));
        });
        ui.label(RichText::new(tr(self.harmony.hint())).small().color(crate::theme::text_dim()));
        // The colours as swatches, to click for a copy.
        let colours = palette::make(self.base, self.harmony, self.steps);
        ui.horizontal_wrapped(|ui| {
            for c in &colours {
                let (rect, response) = ui.allocate_exact_size(vec2(56.0, 44.0), Sense::click());
                ui.painter().rect_filled(rect, 4.0, c32(*c));
                ui.painter().text(rect.center_bottom() - vec2(0.0, 3.0), Align2::CENTER_BOTTOM, crate::gradient_css::hex(*c), FontId::monospace(9.5), if crate::colour_picker::luminance(*c) > 0.4 { Color32::BLACK } else { Color32::WHITE });
                if response.on_hover_text(tr("Click to copy")).clicked() {
                    asked = Some(Asked::Copy(crate::gradient_css::hex(*c)));
                }
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(tr("Write as"));
            egui::ComboBox::from_id_salt("palette-form").selected_text(tr(self.form.name())).show_ui(ui, |ui| {
                for f in Scale::ALL {
                    ui.selectable_value(&mut self.form, f, tr(f.name()));
                }
            });
            ui.label(tr("Name"));
            ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(120.0));
        });
        if self.form == Scale::Tailwind {
            ui.label(RichText::new(tr("Tailwind's 50 to 950 are the colour in eleven even steps of lightness, whichever palette is chosen.")).small().color(crate::theme::text_dim()));
        }
        let colours = self.colours();
        let text = crate::gradient_css::scale(&colours, self.form, &self.name);
        output(ui, &text, 6, &mut asked);
        if ui.button(tr("Save as a GIMP palette\u{2026}")).on_hover_text(tr("A .gpl file, which GIMP, Krita and Inkscape read")).clicked() {
            let name = if self.name.trim().is_empty() { "palette".to_string() } else { self.name.trim().to_string() };
            asked = Some(Asked::Save(crate::gradient_css::gpl(&colours, &name), format!("{name}.gpl"), "gpl"));
        }
        asked
    }
}
