//! The session's bar for its MCP servers and its account: a menu listing each server with how it is and where it's
//! set, a switch for each and Reconnect for one that failed; a menu showing who the tool is signed in as, with Sign
//! in and Sign out; and, when the tool has said it isn't signed in, a line offering to. What needs the window (a
//! terminal, a sign-out to confirm) is handed back as [`Ask`]s.

use crate::agent_account::{McpServer, McpState};
use crate::agent_mcp::{self, SignInStep};
use crate::agent_profile::Profiles;
use crate::agent_panel::{Act, Tab};
use crate::agent_session::{Command, Tool};
use crate::theme;
use crate::agent_session::Session;
use eframe::egui::{self, Color32, RichText, Ui};

/// What the window is asked to do about the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    SignIn(Tool),
    SignOut(Tool),
    // agent22: accounts as named profiles.
    /// Make a new account (asking its name), and sign in to it.
    AddAccount(Tool),
    /// New sessions of the tool use this account ("" for the usual one).
    UseForNew(Tool, String),
    /// Take the account off the list, after asking.
    Forget(Tool, String),
    /// Open the box for the variables given to sessions on this account ("" for the usual one).
    Environment(Tool, String),
    /// Name the user an account's sessions run as.
    RunAs(Tool, String),
    /// Open the box for a new session on this account.
    StartWith(Tool, String),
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
pub fn bar(ui: &mut Ui, tab: &mut Tab, accounts: &Profiles, acts: &mut Vec<Act>) {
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
            let off_here = session.mcp_off.clone();
            let shown = crate::fit::menu_button(ui, RichText::new(mcp_title(&servers)).size(11.5), |ui| mcp_menu(ui, tool, &servers, &off_here));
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
                if let Some(name) = chosen.sign_in {
                    session.mcp_sign_in(&name);
                }
                acts.extend(chosen.ask.map(Act::Mcp));
            }
        });
        let account = session.account.clone();
        let who = account.as_ref().map_or_else(|| crate::i18n::tr("Account").to_string(), |a| if a.signed_in { a.who.clone().or_else(|| a.plan.clone()).unwrap_or_else(|| crate::i18n::tr("Account").to_string()) } else { crate::i18n::tr("Not signed in").to_string() });
        // The account it runs on, by its name here, when it isn't the person's usual one.
        let title = if session.profile.is_empty() { who } else { format!("{} \u{b7} {}", session.profile, who) };
        let profile = session.profile.clone();
        ui.push_id(("agent-account", number), |ui| {
            crate::fit::menu_button(ui, RichText::new(title).size(11.5), |ui| {
                ui.set_min_width(260.0);
                ui.label(account.as_ref().map_or_else(|| crate::i18n::tr("It hasn't said who it's signed in as.").to_string(), |a| a.text()));
                ui.label(RichText::new(if profile.is_empty() { crate::i18n::tr("This session uses your usual account.").to_string() } else { crate::i18n::tf!("This session uses the account {}.", profile) }).color(theme::text_faint()).size(11.0));
                ui.separator();
                if ui.button(crate::i18n::tr("Sign in\u{2026}")).clicked() {
                    acts.push(Act::Account(Ask::SignIn(tool)));
                    ui.close();
                }
                if account.as_ref().is_none_or(|a| a.signed_in) && ui.button(crate::i18n::tr("Sign out\u{2026}")).clicked() {
                    acts.push(Act::Account(Ask::SignOut(tool)));
                    ui.close();
                }
                ui.separator();
                accounts_menu(ui, tool, accounts, acts);
            });
        });
    });
    mcp_sign_in_strip(ui, session);
}

/// The accounts: which one new sessions use, a session on another, a new one to sign in to, and forgetting one.
pub fn accounts_menu(ui: &mut Ui, tool: Tool, accounts: &Profiles, acts: &mut Vec<Act>) {
    ui.label(RichText::new(crate::i18n::tf!("{} accounts", tool.name())).strong());
    let chosen = accounts.chosen(tool).to_string();
    let names: Vec<String> = std::iter::once(String::new()).chain(accounts.list(tool).iter().cloned()).collect();
    for name in names {
        ui.horizontal(|ui| {
            let label = if name.is_empty() { crate::i18n::tr("Usual account").to_string() } else { name.clone() };
            if ui.selectable_label(chosen == name, label).on_hover_text(crate::i18n::tr("New sessions use this account")).clicked() {
                acts.push(Act::Account(Ask::UseForNew(tool, name.clone())));
                ui.close();
            }
            if ui.small_button(crate::i18n::tr("New session")).clicked() {
                acts.push(Act::Account(Ask::StartWith(tool, name.clone())));
                ui.close();
            }
            if ui.small_button(crate::i18n::tr("Environment\u{2026}")).on_hover_text(crate::i18n::tr("Variables, such as a token, given to the program for sessions on this account")).clicked() {
                acts.push(Act::Account(Ask::Environment(tool, name.clone())));
                ui.close();
            }
            let user = accounts.user_of(tool, &name);
            let label = match user {
                Some(user) => crate::i18n::tf!("As {}\u{2026}", user),
                None => crate::i18n::tr("Run as\u{2026}").to_string(),
            };
            if ui.small_button(label).on_hover_text(crate::agent_runas::setting_hover()).clicked() {
                acts.push(Act::Account(Ask::RunAs(tool, name.clone())));
                ui.close();
            }
            if !name.is_empty() && ui.small_button("\u{d7}").on_hover_text(crate::i18n::tr("Forget this account here. Its sign-in and conversations stay in its folder.")).clicked() {
                acts.push(Act::Account(Ask::Forget(tool, name.clone())));
                ui.close();
            }
        });
    }
    ui.label(RichText::new(crate::i18n::tr("The ticked one is used by new sessions.")).color(theme::text_faint()).size(11.0));
    if ui.button(crate::i18n::tr("Add an account\u{2026}")).clicked() {
        acts.push(Act::Account(Ask::AddAccount(tool)));
        ui.close();
    }
}

/// The line while a server's sign-in is under way: the address (opened in the browser, and shown to copy), a place
/// to paste where the browser ended up when the program wants that, and how it ended.
fn mcp_sign_in_strip(ui: &mut Ui, session: &mut Session) {
    let tool = session.tool;
    let Some(auth) = session.mcp_auth.as_mut() else { return };
    let now = ui.input(|i| i.time);
    let (mut cancel, mut finish, mut poll) = (false, false, false);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        match auth.step.clone() {
            SignInStep::Asking => {
                ui.label(crate::i18n::tf!("Asking {} to sign in to {}\u{2026}", tool.name(), auth.name));
                cancel = ui.small_button(crate::i18n::tr("Cancel")).clicked();
            }
            SignInStep::Waiting => {
                let url = auth.url.clone().unwrap_or_default();
                if !auth.opened {
                    auth.opened = true;
                    auth.since = Some(now);
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
                }
                ui.label(RichText::new(crate::i18n::tf!("Sign in to {}", auth.name)).strong());
                ui.label(crate::i18n::tr("The page is open in your browser. If it isn't, open this address:"));
                ui.add(egui::Label::new(RichText::new(&url).monospace().size(11.0).color(theme::accent())).wrap());
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Open the address")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
                    }
                    if ui.button(crate::i18n::tr("Copy the address")).clicked() {
                        ui.ctx().copy_text(url.clone());
                    }
                    cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
                });
                if auth.callback {
                    ui.label(RichText::new(crate::i18n::tr("If the page can't reach this computer when you're done, copy the address your browser ended on and paste it here:")).color(theme::text_dim()).size(11.5));
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut auth.pasted).desired_width(260.0).hint_text("http://localhost:\u{2026}"));
                        finish = ui.add_enabled(!auth.pasted.trim().is_empty(), egui::Button::new(crate::i18n::tr("Finish"))).clicked();
                    });
                }
                ui.label(RichText::new(crate::i18n::tf!("Waiting for {} to say it's done.", tool.name())).color(theme::text_faint()).size(11.0));
                if now - auth.since.unwrap_or(now) > agent_mcp::SIGN_IN_WAIT {
                    auth.step = SignInStep::Failed(crate::i18n::tr("It took more than 10 minutes, so it was given up.").to_string());
                } else if tool == Tool::Claude && now - auth.polled >= agent_mcp::POLL_EVERY {
                    // Claude Code doesn't say when it's done: its server list is looked at until the server is connected.
                    auth.polled = now;
                    poll = true;
                }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
            }
            SignInStep::Done => {
                ui.label(crate::i18n::tf!("Signed in to {}. {} is connecting to it.", auth.name, tool.name()));
                cancel = ui.small_button(crate::i18n::tr("Close")).clicked();
            }
            SignInStep::Failed(why) => {
                ui.label(RichText::new(crate::i18n::tf!("The sign-in to {} didn't finish: {}", auth.name, why)).color(theme::rainbow_mistake()));
                cancel = ui.small_button(crate::i18n::tr("Close")).clicked();
            }
        }
    });
    let pasted = auth.pasted.clone();
    if finish {
        session.mcp_callback(&pasted);
    }
    if poll {
        session.send_command(Command::McpList);
    }
    if cancel {
        session.mcp_sign_in_cancel();
    }
}

/// What the menu did.
#[derive(Default)]
struct Chosen {
    switch: Option<(String, bool)>,
    reconnect: Option<String>,
    /// agent22: start the program's own sign-in to this server; or something for the window to do.
    sign_in: Option<String>,
    ask: Option<agent_mcp::Ask>,
}

/// The menu's content: a row for each server, and what the person chose in it.
fn mcp_menu(ui: &mut Ui, tool: Tool, servers: &[McpServer], off_here: &[String]) -> Chosen {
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
            } else {
                // Codex: switching starts it again with the server off, which is said where it's offered.
                let mut on = server.state != McpState::Off && !off_here.contains(&server.name);
                if ui.checkbox(&mut on, crate::i18n::tr("On for this session")).on_hover_text(crate::i18n::tr("Switching starts Codex again, with this conversation picked up where it was.")).changed() {
                    chosen.ask = Some(agent_mcp::Ask::Switch { name: server.name.clone(), enabled: on });
                }
                if server.state != McpState::Off && ui.small_button(crate::i18n::tr("Turn off everywhere\u{2026}")).on_hover_text(crate::i18n::tr("Changes Codex's own config.toml, after asking.")).clicked() {
                    chosen.ask = Some(agent_mcp::Ask::OffEverywhere(server.name.clone()));
                }
            }
            if !server.is_own() && agent_mcp::removable(tool, &server.scope) && ui.small_button(crate::i18n::tr("Remove\u{2026}")).clicked() {
                chosen.ask = Some(agent_mcp::Ask::Remove { name: server.name.clone(), scope: server.scope.clone() });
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
                if ui.small_button(crate::i18n::tr("Sign in\u{2026}")).on_hover_text(crate::i18n::tr("Starts the program's own sign-in for this server and opens the page in your browser.")).clicked() {
                    chosen.sign_in = Some(server.name.clone());
                    ui.close();
                }
            });
        }
        ui.add_space(2.0);
    }
    ui.separator();
    if ui.button(crate::i18n::tr("Add a server\u{2026}")).clicked() {
        chosen.ask = Some(agent_mcp::Ask::Add);
        ui.close();
    }
    if !tool.can_switch_mcp() {
        ui.label(RichText::new(crate::i18n::tr("Codex has no switch for one session, so switching a server starts Codex again with it off, and your config.toml is left as it is.")).color(theme::text_faint()).size(11.0));
    }
    chosen
}
