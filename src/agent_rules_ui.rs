//! The choices for Approve by rule and for limits, as they are drawn in the box for a new session and in a
//! session's own panel (the same rows in both, so what is set in one is read the same in the other).

use crate::agent_limits::{Budget, Used};
use crate::agent_panel::Tab;
use crate::agent_rules::Rules;
use crate::agent_session::Tool;
use crate::theme;
use eframe::egui::{self, RichText, Ui};

/// A whole number that says "No limit" for nothing.
fn limit_box(ui: &mut Ui, value: &mut Option<u32>, most: u32) -> bool {
    let mut number = value.unwrap_or(0);
    let response = ui.add(egui::DragValue::new(&mut number).range(0..=most).custom_formatter(|n, _| if n < 0.5 { crate::i18n::tr("No limit").to_string() } else { format!("{n:.0}") }).custom_parser(|text| text.trim().parse::<f64>().ok()));
    *value = (number > 0).then_some(number);
    response.changed()
}

/// The rows: the switch and list for Approve by rule, then the three limits (with what's been used beside them,
/// when it's a session that has used something). Returns whether anything was changed.
pub fn rows(ui: &mut Ui, tool: Tool, rules: &mut Rules, budget: &mut Budget, used: Option<&Used>) -> bool {
    let mut changed = false;
    changed |= ui
        .checkbox(&mut rules.on, crate::i18n::tr("Approve by rule"))
        .on_hover_text(crate::i18n::tr("Edits and new files inside this session's own folder, and the commands on the list below, go ahead without asking. Anything else is asked about as usual, and so is any command that chains, pipes or redirects. A build or test command runs whatever the project's build files say, and the agent may change those, so list only commands you'd trust it to run code of its own with."))
        .changed();
    if rules.on {
        ui.label(RichText::new(crate::i18n::tr("Commands let through, one on each line (a command that starts with one of these):")).color(theme::text_dim()).size(11.5));
        changed |= ui.add(egui::TextEdit::multiline(&mut rules.text).desired_rows(3).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace).hint_text("cargo build\ncargo test\nmake")).changed();
        if tool == Tool::Codex {
            ui.label(RichText::new(crate::i18n::tr("Codex's own sandbox still applies to what it does.")).color(theme::text_faint()).size(11.0));
        }
    }
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::tr("Limits (the session is stopped after the step it is on when one is reached):")).color(theme::text_dim()).size(11.5));
    egui::Grid::new(("agent-limits-grid", tool.name())).num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Rounds:")).on_hover_text(crate::i18n::tr("A round is one step the agent takes: a tool it uses, or a reply it gives."));
        changed |= limit_box(ui, &mut budget.rounds, 100_000);
        ui.label(RichText::new(used.map(|u| crate::i18n::tf!("{} used", u.rounds)).unwrap_or_default()).color(theme::text_faint()).size(11.0));
        ui.end_row();
        ui.label(crate::i18n::tr("Minutes:")).on_hover_text(crate::i18n::tr("Time the agent spends at work. Waiting for you doesn't count."));
        changed |= limit_box(ui, &mut budget.minutes, 100_000);
        ui.label(RichText::new(used.map(|u| crate::i18n::tf!("{} used", u.seconds / 60)).unwrap_or_default()).color(theme::text_faint()).size(11.0));
        ui.end_row();
        ui.label(crate::i18n::tr("Spending ($):")).on_hover_text(crate::i18n::tr("What the tool says the session has cost. Codex doesn't say, so this limit can't hold it."));
        let mut spend = budget.spend.unwrap_or(0.0);
        let response = ui.add(egui::DragValue::new(&mut spend).range(0.0..=100_000.0).speed(0.1).custom_formatter(|n, _| if n < 0.005 { crate::i18n::tr("No limit").to_string() } else { format!("{n:.2}") }).custom_parser(|text| text.trim().trim_start_matches('$').parse::<f64>().ok()));
        budget.spend = (spend >= 0.005).then_some(spend);
        changed |= response.changed();
        ui.label(RichText::new(used.map(|u| format!("${:.2}", u.spend)).unwrap_or_default()).color(theme::text_faint()).size(11.0));
        ui.end_row();
    });
    changed
}

/// What the header of the session's rules and limits says in a line.
pub fn summary(rules: &Rules, budget: &Budget, used: &Used) -> String {
    let mut parts = Vec::new();
    if rules.on {
        parts.push(crate::i18n::tr("approving by rule").to_string());
    }
    if let Some(max) = budget.rounds {
        parts.push(crate::i18n::tf!("{} of {} rounds", used.rounds, max));
    }
    if let Some(max) = budget.minutes {
        parts.push(crate::i18n::tf!("{} of {} minutes", used.seconds / 60, max));
    }
    if let Some(max) = budget.spend {
        parts.push(crate::i18n::tf!("${:.2} of ${:.2}", used.spend, max));
    }
    if parts.is_empty() { crate::i18n::tr("Rules and limits").to_string() } else { crate::i18n::tf!("Rules and limits: {}", parts.join(", ")) }
}

/// The session's own rules and limits, under its top: a header that opens to the rows, and when a limit stopped
/// the session, the line saying so with the way to go on.
pub fn bar(ui: &mut Ui, tab: &mut Tab) {
    let number = tab.number;
    let session = &mut tab.session;
    let used = session.used();
    if let Some(which) = session.limit_hit {
        ui.horizontal_wrapped(|ui| {
            let said = match which {
                crate::agent_limits::Which::Rounds => crate::i18n::tr("The limit of rounds was reached."),
                crate::agent_limits::Which::Minutes => crate::i18n::tr("The limit of minutes was reached."),
                crate::agent_limits::Which::Spend => crate::i18n::tr("The spending limit was reached."),
            };
            ui.label(RichText::new(said).color(theme::rainbow_mistake()).size(12.0));
            if ui.small_button(crate::i18n::tr("Continue once")).on_hover_text(crate::i18n::tr("Lets it work on with no limits until it next stops. Or raise the limit under Rules and limits.")).clicked() {
                session.continue_once();
            }
        });
    }
    let title = summary(&session.rules, &session.budget, &used);
    egui::CollapsingHeader::new(RichText::new(title).size(12.0)).id_salt(("agent-rules", number)).default_open(false).show(ui, |ui| {
        let tool = session.tool;
        rows(ui, tool, &mut session.rules, &mut session.budget, Some(&used));
        if ui.small_button(crate::i18n::tr("Keep for new sessions on this account")).on_hover_text(crate::i18n::tr("New sessions start with these rules and limits.")).clicked() {
            let kept = crate::agent_rules::Kept { rules: session.rules.clone(), budget: session.budget };
            let profile = session.profile.clone();
            crate::agent_rules::with_store(|store| {
                store.set(tool, &profile, kept);
                store.save();
            });
        }
    });
}
