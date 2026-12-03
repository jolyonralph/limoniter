//! "Please wait…": a small box in the middle of the window, with a spinner and a few words on what's happening, for
//! the few opens that still keep the window from drawing (a large picture into Paint, a large tile map, a large
//! file, the files of a project being brought back). The work waits one frame, so the box is on the screen before
//! it starts, and the box goes when it's done. A long job with known steps does one step a frame, with a bar.
//!
//! Work that keeps the window waiting can't be timed before it's done, so whether the box is worth showing is told
//! from what's known: how much there is to read, and how long the same kind of work took the last time. Anything
//! that should be over in less than [`SHOW_AFTER`] is done straight away, with no box, so the box never just
//! flashes. Work done in the background is only ever waited on, and the box shows once it's been [`SHOW_AFTER`].

use eframe::egui::{self, RichText};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// How long a wait has to be before the box is worth showing: anything quicker would only flash it.
pub const SHOW_AFTER: Duration = Duration::from_millis(300);

/// How long reading a file of so many bytes as text takes, roughly (half a second for 50 MB, measured on Linux).
pub fn reading(bytes: u64) -> Duration {
    Duration::from_nanos(bytes.saturating_mul(10))
}

/// How long a picture of so many pixels takes to open in Paint and be drawn the first time, roughly: just over a
/// second for 6000 × 4000, and two for a tile map of 8000 × 8000 (measured on Linux).
pub fn picture(pixels: u64) -> Duration {
    Duration::from_nanos(pixels.saturating_mul(40))
}

/// A piece of work that keeps the window waiting, put off until the box is on the screen.
struct Step<T> {
    label: String,
    /// The step's place in a job of known steps (counted from one), and how many steps there are.
    progress: Option<(usize, usize)>,
    work: Box<dyn FnOnce(&mut T)>,
}

/// What's waiting to be done behind the box, for an app of type `T`.
pub struct Busy<T> {
    steps: VecDeque<Step<T>>,
    /// The frame the box was drawn in for the step at the front, which is done in a later frame, once that one is on
    /// the screen.
    drawn_in: Option<u64>,
    /// While a step is being done: anything it asks to have put off is done straight away instead.
    running: bool,
    /// How long each kind of work took the last time, by its label.
    took: HashMap<String, Duration>,
    /// A box with no work behind it, for a picture of it: what it says, and its step.
    pub for_picture: Option<(String, Option<(usize, usize)>)>,
}

impl<T> Default for Busy<T> {
    fn default() -> Self {
        Self { steps: VecDeque::new(), drawn_in: None, running: false, took: HashMap::new(), for_picture: None }
    }
}

impl<T> Busy<T> {
    /// Whether work is expected to take a while: by `estimate`, or by how long the same kind of work took the last
    /// time.
    pub fn expect_slow(&self, label: &str, estimate: Duration) -> bool {
        estimate >= SHOW_AFTER || self.took.get(label).is_some_and(|took| *took >= SHOW_AFTER)
    }

    /// Whether work is better put off behind the box: it's expected to take a while, and isn't itself part of work
    /// already being done behind it.
    pub fn worth_showing(&self, label: &str, estimate: Duration) -> bool {
        !self.running && self.expect_slow(label, estimate)
    }

    /// Puts work off until the box saying `label` has been drawn.
    pub fn put_off(&mut self, label: &str, work: impl FnOnce(&mut T) + 'static) {
        self.steps.push_back(Step { label: label.to_string(), progress: None, work: Box::new(work) });
    }

    /// Puts off a job of known steps, done one a frame with a bar showing how far it's got.
    pub fn put_off_steps(&mut self, label: &str, steps: Vec<Box<dyn FnOnce(&mut T)>>) {
        let total = steps.len();
        for (n, work) in steps.into_iter().enumerate() {
            self.steps.push_back(Step { label: label.to_string(), progress: Some((n + 1, total)), work });
        }
    }

    /// Whether anything is waiting to be done.
    pub fn waiting(&self) -> bool {
        !self.steps.is_empty()
    }

    /// What the box says now, and how far a job of steps has got, if there's anything waiting.
    pub fn showing(&self) -> Option<(&str, Option<(usize, usize)>)> {
        self.steps.front().map(|step| (step.label.as_str(), step.progress))
    }

    /// The box has been drawn in this frame.
    pub fn drawn(&mut self, frame: u64) {
        if !self.steps.is_empty() && self.drawn_in.is_none() {
            self.drawn_in = Some(frame);
        }
    }

    /// Does the step at the front if the box for it was drawn in an earlier frame, which is on the screen now. Says
    /// whether one was done.
    pub fn do_due(app: &mut T, busy: impl Fn(&mut T) -> &mut Self, frame: u64) -> bool {
        let this = busy(app);
        if this.drawn_in.is_none_or(|drawn| drawn >= frame) {
            return false;
        }
        let Some(step) = this.steps.pop_front() else { return false };
        this.drawn_in = None;
        this.running = true;
        let started = Instant::now();
        (step.work)(app);
        let this = busy(app);
        this.running = false;
        this.took.insert(step.label, started.elapsed());
        true
    }

    /// Does work straight away, keeping how long it took, so that the box shows next time if it took a while.
    pub fn do_now(app: &mut T, busy: impl Fn(&mut T) -> &mut Self, label: &str, work: impl FnOnce(&mut T)) {
        let started = Instant::now();
        work(app);
        busy(app).took.insert(label.to_string(), started.elapsed());
    }
}

/// Draws the box in the middle of the window, over everything: a spinner, what's happening (`label`, already
/// translated), and a bar for a job of steps. It's painted straight onto a layer of the window, not in a window of
/// its own, and takes no clicks or keys, so it never takes the focus from anything. (An `egui::Area` is drawn
/// invisibly the first frame it's shown, to be measured, which would be the very frame that has to show it.)
pub fn draw(ctx: &egui::Context, label: &str, progress: Option<(usize, usize)>) {
    let id = egui::Id::unique("limoniter-busy-box");
    let layer = egui::LayerId::new(egui::Order::Tooltip, id);
    let visuals = ctx.global_style().visuals.clone();
    let galley = ctx.layer_painter(layer).layout_no_wrap(label.to_string(), egui::FontId::proportional(14.0), visuals.text_color());
    let (margin, spinner, gap, bar) = (egui::vec2(20.0, 15.0), 18.0, 10.0, 18.0);
    let width = (margin.x * 2.0 + spinner + gap + galley.size().x).max(260.0);
    let height = margin.y * 2.0 + spinner.max(galley.size().y) + if progress.is_some() { gap + bar } else { 0.0 };
    let rect = egui::Rect::from_center_size(ctx.content_rect().center(), egui::vec2(width, height));
    let mut ui = egui::Ui::new(ctx.clone(), id, egui::UiBuilder::new().layer_id(layer).max_rect(rect).sense(egui::Sense::hover()));
    let corner = visuals.window_corner_radius;
    ui.painter().add(visuals.popup_shadow.as_shape(rect, corner));
    ui.painter().rect(rect, corner, visuals.window_fill, visuals.window_stroke, egui::StrokeKind::Inside);
    let top = rect.top() + margin.y;
    let line = spinner.max(galley.size().y);
    egui::Spinner::new().size(spinner).paint_at(&ui, egui::Rect::from_min_size(egui::pos2(rect.left() + margin.x, top + (line - spinner) / 2.0), egui::vec2(spinner, spinner)));
    ui.painter().galley(egui::pos2(rect.left() + margin.x + spinner + gap, top + (line - galley.size().y) / 2.0), galley, visuals.text_color());
    if let Some((done, total)) = progress {
        let share = done.saturating_sub(1) as f32 / total.max(1) as f32;
        let at = egui::Rect::from_min_size(egui::pos2(rect.left() + margin.x, top + line + gap), egui::vec2(width - margin.x * 2.0, bar));
        ui.put(at, egui::ProgressBar::new(share).text(RichText::new(crate::i18n::tf!("{done} of {total}")).size(11.5)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct App {
        busy: Busy<App>,
        done: Vec<&'static str>,
    }

    fn busy(app: &mut App) -> &mut Busy<App> {
        &mut app.busy
    }

    #[test]
    fn work_waits_for_a_frame_after_its_box_is_drawn() {
        let mut app = App::default();
        app.busy.put_off("Opening the picture\u{2026}", |app: &mut App| app.done.push("opened"));
        assert_eq!(app.busy.showing(), Some(("Opening the picture\u{2026}", None)));
        // Nothing is done before the box has been drawn, nor in the frame it's drawn in.
        assert!(!Busy::do_due(&mut app, busy, 7));
        app.busy.drawn(7);
        assert!(!Busy::do_due(&mut app, busy, 7));
        assert!(app.done.is_empty());
        // The next frame, it's done, and the box has nothing more to say.
        assert!(Busy::do_due(&mut app, busy, 8));
        assert_eq!(app.done, ["opened"]);
        assert!(!app.busy.waiting());
        assert_eq!(app.busy.showing(), None);
    }

    #[test]
    fn a_job_of_steps_does_one_a_frame_and_counts_them() {
        let mut app = App::default();
        let steps: Vec<Box<dyn FnOnce(&mut App)>> = vec![Box::new(|app: &mut App| app.done.push("a")), Box::new(|app: &mut App| app.done.push("b")), Box::new(|app: &mut App| app.done.push("c"))];
        app.busy.put_off_steps("Opening the project's files\u{2026}", steps);
        let mut seen = Vec::new();
        for frame in 1..10 {
            if let Some((_, progress)) = app.busy.showing() {
                seen.push(progress);
            }
            Busy::do_due(&mut app, busy, frame);
            app.busy.drawn(frame);
        }
        assert_eq!(app.done, ["a", "b", "c"]);
        assert_eq!(seen.into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>(), [Some((1, 3)), Some((2, 3)), Some((3, 3))]);
    }

    #[test]
    fn the_box_is_only_worth_showing_for_work_that_takes_a_while() {
        let mut app = App::default();
        assert!(!app.busy.worth_showing("Opening the file\u{2026}", reading(1024 * 1024)), "a megabyte is quick");
        assert!(app.busy.worth_showing("Opening the file\u{2026}", reading(50 * 1024 * 1024)), "fifty take a while");
        assert!(app.busy.worth_showing("Opening the picture\u{2026}", picture(6000 * 4000)));
        assert!(!app.busy.worth_showing("Opening the picture\u{2026}", picture(640 * 512)));
        // Work that turned out slow shows the box the next time, however small it looked.
        Busy::do_now(&mut app, busy, "Opening the project\u{2026}", |_| std::thread::sleep(SHOW_AFTER + Duration::from_millis(20)));
        assert!(app.busy.worth_showing("Opening the project\u{2026}", Duration::ZERO));
        assert!(!app.busy.worth_showing("Opening the file\u{2026}", Duration::ZERO));
    }

    #[test]
    fn work_asked_for_by_work_behind_the_box_is_done_at_once() {
        let mut app = App::default();
        app.busy.put_off("Opening the project\u{2026}", |app: &mut App| {
            // Opening the project opens a large file of its own: that isn't put off again.
            assert!(!app.busy.worth_showing("Opening the file\u{2026}", reading(500 * 1024 * 1024)));
            app.done.push("project");
        });
        app.busy.drawn(1);
        assert!(Busy::do_due(&mut app, busy, 2));
        assert_eq!(app.done, ["project"]);
        assert!(app.busy.worth_showing("Opening the file\u{2026}", reading(500 * 1024 * 1024)));
    }
}
