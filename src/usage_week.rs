//! The week as a graph in the Usage window: the last seven days as bars, a bar for each tool a day, stacked by
//! model. The bars are in cost where every model used has a price in `data/model-prices.txt`, and in tokens where
//! one hasn't (a mix of the two would add up to nothing). What's worked out is apart from the drawing so it can be
//! tested.

use crate::theme;
use crate::usage_logs::{Counts, Which};
use crate::usage_prices::{self, Table};
use chrono::NaiveDate;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2};

/// What the bars measure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    Tokens,
    /// Dollars, estimated at API prices.
    Cost,
}

/// One model's part of a bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub model: String,
    pub value: f64,
    pub tokens: u64,
    pub cost: Option<f64>,
}

/// What one tool used on one day.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub which: Which,
    /// Biggest first, so that the same model is at the bottom of every bar.
    pub parts: Vec<Part>,
}

impl Bar {
    pub fn value(&self) -> f64 {
        self.parts.iter().map(|p| p.value).sum()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub measure: Measure,
    pub days: Vec<(NaiveDate, Vec<Bar>)>,
    /// Every tool and model used in the week, in the order that gives them their colours.
    pub models: Vec<(Which, String)>,
    pub most: f64,
}

type Day = (NaiveDate, Vec<(Which, String, Counts)>);

/// Works out the bars from each day's use.
pub fn chart(days: &[Day], table: &Table) -> Chart {
    let mut models: Vec<(Which, String)> = days.iter().flat_map(|(_, rows)| rows.iter().map(|(which, model, _)| (*which, model.clone()))).collect();
    models.sort();
    models.dedup();
    let every_price_known = models.iter().all(|(_, model)| table.price(model).is_some());
    let measure = if every_price_known && !models.is_empty() { Measure::Cost } else { Measure::Tokens };
    let mut shown = Vec::new();
    for (day, rows) in days {
        let mut bars = Vec::new();
        for which in [Which::Claude, Which::Codex] {
            let mut parts: Vec<Part> = rows
                .iter()
                .filter(|r| r.0 == which)
                .map(|(_, model, counts)| {
                    let cost = table.cost(model, *counts);
                    Part { model: model.clone(), value: if measure == Measure::Cost { cost.unwrap_or(0.0) } else { counts.total() as f64 }, tokens: counts.total(), cost }
                })
                .filter(|p| p.tokens > 0)
                .collect();
            parts.sort_by(|a, b| a.model.cmp(&b.model));
            if !parts.is_empty() {
                bars.push(Bar { which, parts });
            }
        }
        shown.push((*day, bars));
    }
    let most = shown.iter().flat_map(|(_, bars)| bars.iter().map(Bar::value)).fold(0.0, f64::max);
    Chart { measure, days: shown, models, most }
}

/// A "nice" top for the scale: 1, 2 or 5 of a power of ten that holds the figure.
pub fn nice_top(most: f64) -> f64 {
    if most <= 0.0 {
        return 1.0;
    }
    let power = 10f64.powf(most.log10().floor());
    [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * power).find(|top| *top >= most).unwrap_or(most)
}

fn measure_text(measure: Measure, value: f64) -> String {
    match measure {
        Measure::Tokens => crate::agent_panel::compact(value.round() as u64),
        Measure::Cost if value <= 0.0 => "$0".to_string(),
        Measure::Cost => usage_prices::dollars(value),
    }
}

/// Colours that stay apart on light and dark backgrounds, given to the models in turn.
const COLOURS: [Color32; 8] = [
    Color32::from_rgb(0x3a, 0x7b, 0xd5),
    Color32::from_rgb(0xe0, 0x8a, 0x1e),
    Color32::from_rgb(0x2f, 0xa4, 0x6b),
    Color32::from_rgb(0xc2, 0x4f, 0x8f),
    Color32::from_rgb(0x8a, 0x6b, 0xd1),
    Color32::from_rgb(0xc9, 0xb3, 0x2a),
    Color32::from_rgb(0x2a, 0xa5, 0xb8),
    Color32::from_rgb(0xb5, 0x5a, 0x3c),
];

fn colour_of(chart: &Chart, which: Which, model: &str) -> Color32 {
    let at = chart.models.iter().position(|(w, m)| *w == which && m == model).unwrap_or(0);
    COLOURS[at % COLOURS.len()]
}

/// The words for the day's figures, as the hover shows them.
pub fn day_text(chart: &Chart, at: usize) -> String {
    let Some((day, bars)) = chart.days.get(at) else { return String::new() };
    let mut lines = vec![day.format("%A %e %B").to_string()];
    if bars.is_empty() {
        lines.push(crate::i18n::tr("Nothing used.").to_string());
    }
    for bar in bars {
        let tokens: u64 = bar.parts.iter().map(|p| p.tokens).sum();
        let known: Vec<f64> = bar.parts.iter().filter_map(|p| p.cost).collect();
        let cost = if known.is_empty() { String::new() } else { format!(", {}", usage_prices::dollars(known.iter().sum())) };
        lines.push(format!("{}: {}{}", bar.which.name(), crate::i18n::tf!("{} tokens", crate::agent_panel::compact(tokens)), cost));
        for part in &bar.parts {
            let cost = part.cost.map(|c| format!(", {}", usage_prices::dollars(c))).unwrap_or_default();
            lines.push(format!("   {}: {}{}", part.model, crate::i18n::tf!("{} tokens", crate::agent_panel::compact(part.tokens)), cost));
        }
    }
    lines.join("\n")
}

/// Draws the chart in the room there is, and a key under it.
pub fn draw(ui: &mut Ui, chart: &Chart) {
    let width = ui.available_width().max(260.0);
    let (response, painter) = ui.allocate_painter(Vec2::new(width, 120.0), Sense::hover());
    let area = response.rect;
    let (left, bottom) = (46.0, 16.0);
    let plot = Rect::from_min_max(Pos2::new(area.left() + left, area.top() + 4.0), Pos2::new(area.right() - 4.0, area.bottom() - bottom));
    let top = nice_top(chart.most);
    let faint = theme::text_faint();
    let font = egui::FontId::proportional(10.5);
    for step in 0..=2 {
        let value = top * f64::from(step) / 2.0;
        let y = plot.bottom() - plot.height() * (step as f32 / 2.0);
        painter.line_segment([Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)], Stroke::new(1.0, faint.gamma_multiply(0.35)));
        painter.text(Pos2::new(plot.left() - 4.0, y), egui::Align2::RIGHT_CENTER, measure_text(chart.measure, value), font.clone(), faint);
    }
    let slot = plot.width() / chart.days.len().max(1) as f32;
    let hovered = response.hover_pos().filter(|p| plot.expand2(Vec2::new(0.0, 4.0)).contains(*p)).map(|p| (((p.x - plot.left()) / slot) as usize).min(chart.days.len().saturating_sub(1)));
    for (index, (day, bars)) in chart.days.iter().enumerate() {
        let x0 = plot.left() + slot * index as f32;
        if hovered == Some(index) {
            painter.rect_filled(Rect::from_min_max(Pos2::new(x0, plot.top()), Pos2::new(x0 + slot, plot.bottom())), 2.0, faint.gamma_multiply(0.18));
        }
        // A bar for each tool, side by side in the day's slot.
        let each = ((slot - 8.0) / 2.0).clamp(6.0, 28.0);
        for (n, bar) in bars.iter().enumerate() {
            let x = x0 + slot / 2.0 - each + if bar.which == Which::Claude { 0.0 } else { each };
            let _ = n;
            let mut y = plot.bottom();
            for part in &bar.parts {
                let height = (plot.height() * (part.value / top) as f32).max(if part.value > 0.0 { 1.0 } else { 0.0 });
                let rect = Rect::from_min_max(Pos2::new(x, y - height), Pos2::new(x + each - 1.0, y));
                painter.rect_filled(rect, 0.0, colour_of(chart, bar.which, &part.model));
                y -= height;
            }
        }
        painter.text(Pos2::new(x0 + slot / 2.0, plot.bottom() + 2.0), egui::Align2::CENTER_TOP, day.format("%a").to_string(), font.clone(), faint);
    }
    if let Some(index) = hovered {
        let text = day_text(chart, index);
        response.on_hover_text(text);
    }
    // The key: each model's colour, and which tool's bar is the left one.
    ui.horizontal_wrapped(|ui| {
        for (which, model) in &chart.models {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
            ui.painter().rect_filled(rect, 1.0, colour_of(chart, *which, model));
            ui.label(egui::RichText::new(model.clone()).color(theme::text_dim()).size(11.0));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage_prices::Table;

    fn day(n: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, n).unwrap()
    }

    fn table() -> Table {
        Table::parse("claude-a 1 1 1 1\ngpt-b 2 2 0 2\n")
    }

    fn counts(output: u64) -> Counts {
        Counts { output, ..Counts::default() }
    }

    #[test]
    fn bars_are_in_cost_when_every_model_has_a_price() {
        let days = vec![(day(26), vec![(Which::Claude, "claude-a".to_string(), counts(2_000_000)), (Which::Codex, "gpt-b".to_string(), counts(1_000_000))]), (day(27), Vec::new())];
        let chart = chart(&days, &table());
        assert_eq!(chart.measure, Measure::Cost);
        assert_eq!(chart.days[0].1.len(), 2, "a bar for each tool");
        assert_eq!(chart.days[0].1[0].value(), 2.0);
        assert_eq!(chart.days[0].1[1].value(), 2.0);
        assert!(chart.days[1].1.is_empty(), "an empty day has no bars");
        assert_eq!(chart.most, 2.0);
    }

    #[test]
    fn one_model_without_a_price_makes_the_bars_tokens_and_it_shows_no_cost() {
        let days = vec![(day(26), vec![(Which::Claude, "claude-a".to_string(), counts(1000)), (Which::Claude, "claude-z".to_string(), counts(500))])];
        let chart = chart(&days, &table());
        assert_eq!(chart.measure, Measure::Tokens);
        let bar = &chart.days[0].1[0];
        assert_eq!(bar.value(), 1500.0);
        assert_eq!(bar.parts.iter().map(|p| (p.model.as_str(), p.cost.is_some())).collect::<Vec<_>>(), vec![("claude-a", true), ("claude-z", false)]);
        let text = day_text(&chart, 0);
        assert!(text.contains("claude-z: 500 tokens") && !text.contains("claude-z: 500 tokens,"), "{text}");
        assert!(text.contains("claude-a: 1.0k tokens, <$0.01"), "{text}");
    }

    #[test]
    fn the_hover_gives_the_days_figures() {
        let days = vec![(day(26), vec![(Which::Claude, "claude-a".to_string(), counts(3_000_000))]), (day(27), Vec::new())];
        let chart = chart(&days, &table());
        let text = day_text(&chart, 0);
        assert!(text.starts_with("Thursday 26 November"), "{text}");
        assert!(text.contains("Claude Code: 3.0M tokens, $3.00") && text.contains("   claude-a: 3.0M tokens, $3.00"), "{text}");
        assert!(day_text(&chart, 1).contains("Nothing used."));
        assert_eq!(day_text(&chart, 9), "");
    }

    #[test]
    fn the_scale_tops_out_at_a_round_number() {
        assert_eq!(nice_top(0.0), 1.0);
        assert_eq!(nice_top(0.7), 1.0);
        assert_eq!(nice_top(1.3), 2.0);
        assert_eq!(nice_top(3.0), 5.0);
        assert_eq!(nice_top(7.0), 10.0);
        assert_eq!(nice_top(12_000.0), 20_000.0);
    }
}
