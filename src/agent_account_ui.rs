//! The session's bar for its MCP servers and its account: a menu listing each server with how it is and where it's
//! set, a switch for each and Reconnect for one that failed; a menu showing who the tool is signed in as, with Sign
//! in and Sign out; and, when the tool has said it isn't signed in, a line offering to. What needs the window (a
//! terminal, a sign-out to confirm) is handed back as [`Ask`]s.

use crate::agent_account::{McpServer, McpState};
use crate::agent_panel::{Act, Tab};
use crate::agent_session::{Command, Tool};
use crate::theme;
use eframe::egui::{Color32, RichText, Ui};

/// What the window is asked to do about the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    SignIn(Tool),
    SignOut(Tool),
}

fn state_colour(state: McpState) -> Color32 {
    match state {
        McpState::Connected => Color32::from_rgb(0x3c, 0xb0, 0x6a),
        McpState::Failed => theme::rainbow_mistake(),
        McpState::NeedsSignIn => Color32::from_rgb(0xe0, 0x9a, 0x2a),
        McpState::Off => theme::text_faint(),
        McpState::Starting => theme::text_dim(),
    }
}

/// How many servers are a problem: failed, or wanting a sign-in.
pub fn trouble(servers: &[McpServer]) -> usize {
    servers.iter().filter(|s| matches!(s.state, McpState::Failed | McpState::NeedsSignIn)).count()
}

/// What the button for the servers says.
pub fn mcp_title(servers: &[McpServer]) -> String {
    match trouble(servers) {
        0 => crate::i18n::tf!("MCP servers ({})", servers.len()),
        problems => crate::i18n::tf!("MCP servers ({}, {} need attention)", servers.len(), problems),
    }
}

/// The offer to sign in, as a line under the session's top, and the two menus.
pub fn bar(ui: &mut Ui, tab: &mut Tab, acts: &mut Vec<Act>) {
    let number = tab.number;
    let session = &mut tab.session;
    if session.sign_in_needed {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(crate::i18n::tf!("{} isn't signed in.", session.tool.name())).color(theme::rainbow_mistake()).size(12.0));
            if ui.small_button(crate::i18n::tr("Sign in")).clicked() {
                acts.push(Act::Account(Ask::SignIn(session.tool)));
            }
            if ui.small_button(crate::i18n::tr("I've signed in")).on_hover_text(crate::i18n::tr("Hides this. Then say what you want done again.")).clicked() {
                session.sign_in_needed = false;
                session.send_command(Command::AskAccount);
            }
        });
    }
    let servers = session.mcp.clone();
    let tool = session.tool;
    ui.horizontal_wrapped(|ui| {
        ui.push_id(("agent-mcp", number), |ui| {
            let shown = crate::fit::menu_button(ui, RichText::new(mcp_title(&servers)).size(11.5), |ui| mcp_menu(ui, tool, &servers));
            // The list is asked for each time the menu is opened, as a server may have come up since.
            if shown.response.clicked() {
                session.send_command(Command::McpList);
            }
            if let Some(chosen) = shown.inner {
                if let Some((name, enabled)) = chosen.switch {
                    session.mcp_switch(&name, enabled);
                }
                if let Some(name) = chosen.reconnect {
                    session.mcp_reconnect(&name);
                }
            }
        });
        let account = session.account.clone();
        let title = account.as_ref().map_or_else(|| crate::i18n::tr("Account").to_string(), |a| if a.signed_in { a.who.clone().or_else(|| a.plan.clone()).unwrap_or_else(|| crate::i18n::tr("Account").to_string()) } else { crate::i18n::tr("Not signed in").to_string() });
        ui.push_id(("agent-account", number), |ui| {
            crate::fit::menu_button(ui, RichText::new(title).size(11.5), |ui| {
                ui.label(account.as_ref().map_or_else(|| crate::i18n::tr("It hasn't said who it's signed in as.").to_string(), |a| a.text()));
                ui.separator();
                if ui.button(crate::i18n::tr("Sign in\u{2026}")).clicked() {
                    acts.push(Act::Account(Ask::SignIn(tool)));
                    ui.close();
                }
                if account.as_ref().is_none_or(|a| a.signed_in) && ui.button(crate::i18n::tr("Sign out\u{2026}")).clicked() {
                    acts.push(Act::Account(Ask::SignOut(tool)));
                    ui.close();
                }
            });
        });
    });
}

/// What the menu did.
#[derive(Default)]
struct Chosen {
    switch: Option<(String, bool)>,
    reconnect: Option<String>,
}

/// The menu's content: a row for each server, and what the person chose in it.
fn mcp_menu(ui: &mut Ui, tool: Tool, servers: &[McpServer]) -> Chosen {
    let mut chosen = Chosen::default();
    ui.set_min_width(300.0);
    if servers.is_empty() {
        ui.label(RichText::new(crate::i18n::tr("No MCP servers are set up for this session.")).color(theme::text_dim()));
    }
    for server in servers {
        ui.horizontal(|ui| {
            ui.label(RichText::new("\u{25CF}").color(state_colour(server.state)));
            ui.label(RichText::new(&server.name).strong());
            ui.label(RichText::new(server.state_text()).color(state_colour(server.state)).size(11.5));
            ui.label(RichText::new(crate::i18n::tf!("set in {}", server.where_text())).color(theme::text_faint()).size(11.0));
        });
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            if server.is_own() {
                ui.label(RichText::new(crate::i18n::tr("Limoniter's task board and claims, which the session needs: it can't be switched off.")).color(theme::text_faint()).size(11.0));
            } else if tool.can_switch_mcp() {
                let mut on = server.state != McpState::Off;
                if ui.checkbox(&mut on, crate::i18n::tr("On for this session")).changed() {
                    chosen.switch = Some((server.name.clone(), on));
                }
            }
            if server.state == McpState::Failed && ui.small_button(crate::i18n::tr("Reconnect")).clicked() {
                chosen.reconnect = Some(server.name.clone());
            }
        });
        if let Some(error) = &server.error {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.label(RichText::new(error).color(theme::text_faint()).size(11.0));
            });
        }
        if server.state == McpState::NeedsSignIn {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(18.0);
                let how = if tool == Tool::Claude { crate::i18n::tr("Sign in to it with /mcp in a terminal session of Claude Code.") } else { crate::i18n::tr("Sign in to it with codex mcp login, in a terminal.") };
                ui.label(RichText::new(how).color(theme::text_faint()).size(11.0));
            });
        }
        ui.add_space(2.0);
    }
    if !tool.can_switch_mcp() {
        ui.separator();
        ui.label(RichText::new(crate::i18n::tr("Codex can't switch a server off for one session. To turn one off, set enabled = false for it in Codex's config.toml.")).color(theme::text_faint()).size(11.0));
    }
    chosen
}
