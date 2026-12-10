//! Team › Host the relay here: the team's relay (the `limoniter-relay` crate, in `relay/`) run inside Limoniter, for a
//! team on one network or on Tailscale. It's the same relay a server runs, on a thread of its own, keeping its passes
//! and mailbox in a `relay` folder beside Limoniter's settings; it stops when Limoniter closes. This window starts and
//! stops it, makes and revokes passes, and says who's online.

use super::*;
use limoniter_relay::{PassLink, Passes, Server, Settings};

#[derive(Default)]
pub(super) struct State {
    pub(super) open: bool,
    server: Option<Server>,
    /// The relay's settings, kept in its folder's config.toml; none until the window is first opened.
    settings: Option<Settings>,
    port: String,
    new_name: String,
    /// A pass just made, with its name: shown until the window closes, since only its hash is kept.
    made: Option<(String, String)>,
    problem: String,
}

/// Where the hosted relay keeps its passes, mailbox and certificate.
fn folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("LIMONITER_RELAY_HOST_DATA") {
        return Some(folder.into());
    }
    if cfg!(test) {
        return None;
    }
    settings_folder().map(|dir| dir.join("relay"))
}

/// The relay's settings in a folder: as kept there, with this computer's address if none is set yet.
fn settings_in(data: &Path) -> Settings {
    let mut settings = Settings::load(&data.join("config.toml")).unwrap_or_default();
    settings.data = data.to_path_buf();
    settings.first_start_summary = false;
    if settings.address.trim().is_empty() {
        settings.address = limoniter_relay::settings::outward_address().unwrap_or_else(|| "localhost".into());
    }
    settings
}

impl State {
    fn load(&mut self) {
        if self.settings.is_none()
            && let Some(data) = folder()
        {
            let settings = settings_in(&data);
            self.port = settings.port.to_string();
            self.settings = Some(settings);
        }
    }

    pub(super) fn is_running(&self) -> bool {
        self.server.as_ref().is_some_and(Server::is_running)
    }

    /// Starts the relay with the settings as they are in the window, keeping them for next time.
    fn start(&mut self) {
        let Some(settings) = self.settings.as_mut() else { return };
        let Ok(port) = self.port.trim().parse::<u16>() else {
            self.problem = crate::i18n::tf!("The port, {}, isn't a number from 1 to 65535.", self.port.trim());
            return;
        };
        settings.port = port;
        settings.address = settings.address.trim().to_string();
        let _ = std::fs::create_dir_all(&settings.data).and_then(|()| std::fs::write(settings.data.join("config.toml"), settings.to_file_text()));
        match Server::start(settings.clone()) {
            Ok(server) => {
                self.server = Some(server);
                self.problem.clear();
            }
            Err(e) => self.problem = crate::i18n::tf!("The relay couldn't start: {e}"),
        }
    }

    fn stop(&mut self) {
        if let Some(server) = self.server.take() {
            server.stop();
        }
    }

    /// Makes a pass for someone (replacing theirs, if they had one), giving its link.
    fn make_pass(&mut self, name: &str) -> Result<String, String> {
        let settings = self.settings.as_ref().ok_or_else(|| crate::i18n::tr("The relay has no folder to keep its passes in.").to_string())?;
        let pass = Passes::load(&settings.data)?.make(name)?;
        let link = match self.server.as_ref() {
            Some(server) => server.running().link(&pass),
            None => {
                let fp = limoniter_relay::certs::load_or_make(&settings.data, std::slice::from_ref(&settings.address))?.fingerprint();
                PassLink { host: settings.address.clone(), port: settings.port, pass, fp: Some(fp) }
            }
        };
        Ok(link.to_string())
    }

    fn passes(&self) -> Vec<limoniter_relay::pass::PassRecord> {
        self.settings.as_ref().and_then(|s| Passes::load(&s.data).ok()).map(|p| p.list).unwrap_or_default()
    }
}

enum Act {
    Start,
    Stop,
    Make,
    Revoke(String),
    Copy(String),
}

impl Limoniter {
    pub(super) fn open_relay_host(&mut self) {
        self.relay_host.open = true;
        self.relay_host.load();
    }

    pub(super) fn relay_host_window(&mut self, ctx: &Context) {
        if !self.relay_host.open {
            return;
        }
        let state = &mut self.relay_host;
        state.load();
        let passes = state.passes();
        let running = state.server.as_ref().filter(|s| s.is_running()).map(|s| (s.running().clone(), s.status()));
        let mut open = true;
        let mut act = None;
        crate::fit::Dialog::new(crate::i18n::tr("Host the relay here")).open(&mut open).collapsible(false).resizable(false).default_width(560.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_min_width(540.0);
            ui.label(crate::i18n::tr(
                "Runs your team's relay on this computer, for a team on one network or on Tailscale: their Limoniters reach it with a relay pass. It stops when Limoniter closes. For a relay that's always there, install it on a server (limoniter.com/relay).",
            ));
            ui.add_space(6.0);
            let Some(settings) = state.settings.as_mut() else {
                ui.colored_label(theme::change_unsaved(), crate::i18n::tr("Limoniter has no settings folder to keep the relay's passes in."));
                return;
            };
            egui::Grid::new("relay-host-settings").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Address in passes:"));
                ui.add_enabled(running.is_none(), egui::TextEdit::singleline(&mut settings.address).desired_width(260.0)).on_hover_text(crate::i18n::tr("The address the others reach this computer by: on your network, or its Tailscale address."));
                ui.end_row();
                ui.label(crate::i18n::tr("Port:"));
                ui.add_enabled(running.is_none(), egui::TextEdit::singleline(&mut state.port).desired_width(80.0));
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if running.is_some() {
                    if ui.button(crate::i18n::tr("Stop")).clicked() {
                        act = Some(Act::Stop);
                    }
                } else if ui.button(crate::i18n::tr("Start")).clicked() {
                    act = Some(Act::Start);
                }
                match &running {
                    Some((r, _)) => {
                        let (host, port) = (r.link("").host, r.port());
                        ui.label(RichText::new(crate::i18n::tf!("Running on {host}:{port}.")).color(theme::accent()));
                    }
                    None => {
                        ui.label(crate::i18n::tr("Not running."));
                    }
                }
            });
            if !state.problem.is_empty() {
                ui.colored_label(theme::change_unsaved(), &state.problem);
            }
            if let Some((r, status)) = &running {
                if let Some(fp) = &r.fingerprint {
                    ui.label(crate::i18n::tf!("Certificate: SHA-256 {} (self-signed; each pass carries it, and Limoniter checks it).", limoniter_relay::certs::fingerprint_for_people(fp)));
                }
                let online: Vec<String> = status.online.iter().map(|e| e.name.clone()).collect();
                if online.is_empty() {
                    ui.label(crate::i18n::tr("Online: nobody just now."));
                } else {
                    ui.label(crate::i18n::tf!("Online: {}.", online.join(", ")));
                }
            }
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr("Passes")).strong());
            if passes.is_empty() {
                ui.label(crate::i18n::tr("None yet. Make one for each person, yourself included."));
            }
            egui::Grid::new("relay-host-passes").num_columns(3).spacing([14.0, 4.0]).striped(true).show(ui, |ui| {
                for pass in &passes {
                    ui.label(&pass.name);
                    let (y, m, d, _, _, _) = limoniter_relay::civil(pass.made);
                    ui.label(crate::i18n::tf!("made {d}/{m}/{y}"));
                    if pass.revoked.is_some() {
                        ui.label(crate::i18n::tr("revoked"));
                    } else if ui.button(crate::i18n::tr("Revoke")).on_hover_text(crate::i18n::tr("Their Limoniter stops reaching this relay at once.")).clicked() {
                        act = Some(Act::Revoke(pass.name.clone()));
                    }
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("New pass for:"));
                let field = ui.add(egui::TextEdit::singleline(&mut state.new_name).desired_width(200.0).hint_text(crate::i18n::tr("their name")));
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if (ui.add_enabled(!state.new_name.trim().is_empty(), Button::new(crate::i18n::tr("Make a pass"))).clicked() || enter) && !state.new_name.trim().is_empty() {
                    act = Some(Act::Make);
                }
            });
            if let Some((name, link)) = &state.made {
                ui.add_space(4.0);
                ui.label(crate::i18n::tf!("{name}'s pass, shown only now (just its hash is kept). Give it to them privately; they paste it in Team › Join a relay…"));
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(RichText::new(link).monospace()).wrap_mode(egui::TextWrapMode::Wrap).selectable(true));
                });
                if ui.button(crate::i18n::tr("Copy")).clicked() {
                    act = Some(Act::Copy(link.clone()));
                }
            }
        });
        match act {
            Some(Act::Start) => state.start(),
            Some(Act::Stop) => state.stop(),
            Some(Act::Make) => {
                let name = state.new_name.trim().to_string();
                match state.make_pass(&name) {
                    Ok(link) => {
                        state.made = Some((name, link));
                        state.new_name.clear();
                        state.problem.clear();
                    }
                    Err(e) => state.problem = e,
                }
            }
            Some(Act::Revoke(name)) => {
                if let Some(settings) = &state.settings
                    && let Err(e) = Passes::load(&settings.data).and_then(|mut p| p.revoke(&name))
                {
                    state.problem = e;
                }
            }
            Some(Act::Copy(text)) => ctx.copy_text(text),
            None => {}
        }
        if !open {
            // Closing the window leaves the relay running; the pass shown goes, as it's shown only once.
            state.open = false;
            state.made = None;
            state.problem.clear();
        } else if state.is_running() {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
    }

    /// For a screenshot: the window with the relay running in a folder of its own, two passes and one just made.
    pub(super) fn relay_host_screenshot_step(&mut self, _value: &str) {
        let data = std::env::temp_dir().join(format!("limoniter-relay-shot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let mut settings = settings_in(&data);
        settings.address = "192.168.1.20".into();
        settings.quic_port = 0;
        self.relay_host.settings = Some(settings);
        self.relay_host.port = "7457".into();
        self.relay_host.open = true;
        self.relay_host.start();
        if let Ok(link) = self.relay_host.make_pass("Jolyon") {
            let _ = self.relay_host.make_pass("Pavel");
            self.relay_host.made = Some(("Jolyon".into(), link));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hosted_relay_starts_makes_passes_and_stops() {
        let data = std::env::temp_dir().join(format!("limoniter-relay-host-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let mut state = State { settings: Some(Settings { address: "127.0.0.1".into(), listen: "127.0.0.1".into(), quic_port: 0, ..settings_in(&data) }), port: "0".into(), ..State::default() };
        state.start();
        assert!(state.problem.is_empty(), "{}", state.problem);
        assert!(state.is_running());
        let link = PassLink::parse(&state.make_pass("Pavel").unwrap()).unwrap();
        let running = state.server.as_ref().unwrap().running().clone();
        assert_eq!((link.host.as_str(), link.port, link.fp.as_ref()), ("127.0.0.1", running.local_addr.port(), running.fingerprint.as_ref()));
        assert_eq!(state.passes().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Pavel"]);
        // Its settings are kept for next time.
        assert!(std::fs::read_to_string(data.join("config.toml")).unwrap().contains("address = \"127.0.0.1\""));
        state.stop();
        assert!(!state.is_running());
        // A port that isn't one is said plainly.
        state.port = "seventy".into();
        state.start();
        assert!(state.problem.contains("seventy") && !state.is_running());
        let _ = std::fs::remove_dir_all(data);
    }
}
