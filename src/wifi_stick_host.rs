//! The window's side of Wi-Fi sticks and cards: their fields in the Devices box, and setting a Raspberry Pi up as
//! a Wi-Fi USB stick over SSH. What setting it up would change on the Pi is shown first, and done only when the
//! person agrees.

use super::*;
use crate::deploy::{Device, Place};
use crate::remote::Refused;
use crate::wifi_stick::{self, Change, PiState};
use std::sync::mpsc::{Receiver, TryRecvError};

/// Setting a Pi up, in the Devices box.
pub(super) struct PiSetup {
    /// The device as it was filled in when the Pi was looked at: a change to its fields starts over.
    pub place: Option<Place>,
    /// What the last look found.
    pub state: Option<PiState>,
    /// The size of image to make, in MB.
    pub size: u64,
    /// Working in the background: the steps said so far, and where its result comes.
    pub work: Option<(Arc<Mutex<Vec<String>>>, Receiver<Finished>)>,
    /// The steps of the last setting up, and anything to say about it.
    pub steps: Vec<String>,
    pub note: String,
    pub failed: bool,
    /// The Pi didn't accept the sign-in: a password (or a key's passphrase) to try.
    pub ask_password: bool,
    pub password: String,
}

impl Default for PiSetup {
    fn default() -> Self {
        PiSetup { place: None, state: None, size: 1024, work: None, steps: Vec::new(), note: String::new(), failed: false, ask_password: false, password: String::new() }
    }
}

/// What came of working with the Pi.
pub(super) enum Finished {
    Looked(Result<PiState, Refused>),
    /// Set up, and whether it's restarting.
    SetUp(Result<bool, Refused>),
}

/// What the person asked for, in the setup section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PiAsk {
    Look,
    SetUp(Vec<Change>),
}

fn faint(text: &str) -> RichText {
    RichText::new(text.to_string()).color(theme::text_faint())
}

/// The Pi stick's fields, in the Devices box's grid.
pub(super) fn stick_rows(ui: &mut Ui, host: &mut String, user: &mut String, key_file: &mut String, image: &mut String, folder: &mut String, hint: &dyn Fn(&str) -> RichText) {
    let note = super::deploy_host::note;
    ui.label(crate::i18n::tr("Address:"));
    ui.add(egui::TextEdit::singleline(host).hint_text(crate::i18n::tr("pizero.local, or 192.168.1.50")).desired_width(200.0));
    ui.end_row();
    ui.label(crate::i18n::tr("User:"));
    ui.add(egui::TextEdit::singleline(user).hint_text(crate::i18n::tr("The user made on the Pi")).desired_width(200.0));
    ui.end_row();
    ui.label(crate::i18n::tr("Key file:"));
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(key_file).hint_text(crate::i18n::tr("None: sign in with a password")).desired_width(250.0))
            .on_hover_text(crate::i18n::tr("A password is asked for when sending, the first time. The Pi's key is checked as for remote files."));
        if ui.button(crate::i18n::tr("Browse\u{2026}")).clicked()
            && let Some(file) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Private key")).pick_file()
        {
            *key_file = file.display().to_string();
        }
    });
    ui.end_row();
    ui.label(crate::i18n::tr("Image on the Pi:"));
    ui.add(egui::TextEdit::singleline(image).hint_text(wifi_stick::DEFAULT_IMAGE).desired_width(250.0));
    ui.end_row();
    ui.label(crate::i18n::tr("Folder on the stick:"));
    ui.add(egui::TextEdit::singleline(folder).hint_text(crate::i18n::tr("Blank for the top, or GAMES/NEW")).desired_width(250.0))
        .on_hover_text(crate::i18n::tr("A Gotek with FlashFloppy reads ADF, HFE, IMG, ST, DSK and more by their own names. With a 7-segment display it sees only the top folder, and in indexed mode only names such as DSKA0000.ADF (anything may follow the number)."));
    ui.end_row();
    ui.label(crate::i18n::tr(""));
    note(ui, hint(crate::i18n::tr("A Pi Zero W or Zero 2 W shows its image to the machine as a USB stick. Sending takes the stick away, puts the file in, and gives it back, as if it were pulled out and plugged in again.")));
    ui.end_row();
    ui.label(crate::i18n::tr(""));
    note(ui, hint(crate::i18n::tr("Power: a Pi draws more than a stick. ADF On-The-Go's author warns to cut or block the +5V line in the USB cable between the Pi and the machine, and power the Pi on its own; otherwise the Pi feeds a switched-off machine, leaving it half on.")));
    ui.end_row();
    ui.label(crate::i18n::tr(""));
    ui.hyperlink_to(crate::i18n::tr("Why, from ADF On-The-Go"), wifi_stick::ADFOTG_URL);
    ui.end_row();
}

/// The FlashAir's fields, in the Devices box's grid.
pub(super) fn flashair_rows(ui: &mut Ui, host: &mut String, folder: &mut String, hint: &dyn Fn(&str) -> RichText) {
    let note = super::deploy_host::note;
    ui.label(crate::i18n::tr("Address:"));
    ui.add(egui::TextEdit::singleline(host).hint_text(crate::i18n::tr("flashair, or 192.168.0.1")).desired_width(200.0));
    ui.end_row();
    ui.label(crate::i18n::tr("Folder on the card:"));
    ui.add(egui::TextEdit::singleline(folder).hint_text(crate::i18n::tr("Blank for the top, or GAMES")).desired_width(250.0));
    ui.end_row();
    ui.label(crate::i18n::tr(""));
    note(ui, hint(crate::i18n::tr("A Toshiba FlashAir (W-03 or W-04) needs uploads switched on: UPLOAD=1 in the card's SD_WLAN/CONFIG. It can make its own network (at 192.168.0.1) or join yours (APPMODE).")));
    ui.end_row();
    ui.label(crate::i18n::tr(""));
    note(ui, hint(crate::i18n::tr("The machine is kept from writing to the card while it's sent to, until the card is switched off and on, and may need the card put back in, or a reset, to see the new file.")));
    ui.end_row();
    ui.label(crate::i18n::tr(""));
    note(ui, hint(crate::i18n::tr("Many retro SD slots (DivMMC, SD2IEC…) use the old SPI mode and may not power a Wi-Fi card well: one that works in a camera may not work in the machine.")));
    ui.end_row();
}

/// The setup section under a Pi stick's fields. Returns what the person asked for.
pub(super) fn setup_section(ui: &mut Ui, pi: &mut PiSetup, device: &Device) -> Option<PiAsk> {
    let note = super::deploy_host::note;
    let Place::PiStick { image, .. } = &device.place else {
        return None;
    };
    // What was found is about the Pi as it was filled in then.
    if pi.work.is_none() && pi.place.as_ref().is_some_and(|place| *place != device.place) {
        *pi = PiSetup { size: pi.size, ..PiSetup::default() };
    }
    let mut ask = None;
    ui.add_space(6.0);
    ui.separator();
    ui.label(RichText::new(crate::i18n::tr("Setting the Pi up")).strong());
    note(ui, faint(crate::i18n::tr("Over SSH, Limoniter looks at the Pi first and shows what it would change. Nothing is changed until you agree.")));
    let key = device.place.ssh_site().is_some_and(|site| site.key_file.is_some());
    if pi.ask_password && pi.work.is_none() {
        ui.horizontal(|ui| {
            ui.label(if key { crate::i18n::tr("Passphrase:") } else { crate::i18n::tr("Password:") });
            ui.add(egui::TextEdit::singleline(&mut pi.password).password(true).desired_width(180.0));
        });
    }
    let tick = |ui: &mut Ui, text: &str| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("\u{2713}").color(theme::text_dim()));
            ui.label(text);
        });
    };
    if let Some((steps, _)) = &pi.work {
        let said = steps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        for step in said.iter().take(said.len().saturating_sub(1)) {
            tick(ui, step);
        }
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(12.0));
            ui.label(said.last().map_or_else(|| crate::i18n::tr("Connecting\u{2026}").to_string(), String::clone));
        });
        return None;
    }
    let ready = device.problem().is_none();
    let words = if pi.state.is_some() { crate::i18n::tr("Look again") } else { crate::i18n::tr("Look at the Pi") };
    if ui.add_enabled(ready, egui::Button::new(words)).on_hover_text(crate::i18n::tr("Signs in to the Pi and sees how it's set up, changing nothing")).clicked() {
        ask = Some(PiAsk::Look);
    }
    for step in &pi.steps {
        tick(ui, step);
    }
    if !pi.note.is_empty() {
        note(ui, if pi.failed { RichText::new(pi.note.as_str()).color(theme::rainbow_mistake()) } else { RichText::new(pi.note.as_str()) });
    }
    let Some(state) = &pi.state else {
        return ask;
    };
    if !state.model.is_empty() {
        note(ui, faint(&crate::i18n::tf!("Found: {}", state.model)));
    }
    let (changes, problems) = wifi_stick::plan(state, image.trim(), pi.size);
    for problem in &problems {
        note(ui, RichText::new(problem.as_str()).color(theme::rainbow_mistake()));
    }
    if changes.is_empty() {
        if problems.is_empty() {
            note(ui, RichText::new(crate::i18n::tr("It's set up as a stick: there's nothing to change.")).color(theme::text_dim()));
        }
        return ask;
    }
    ui.label(crate::i18n::tr("Setting it up would:"));
    for change in &changes {
        note(ui, RichText::new(format!("\u{2022} {}", wifi_stick::describe(change, state, image.trim()))));
    }
    if state.image.is_none() {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Image size:"));
            egui::ComboBox::from_id_salt("pi-image-size").selected_text(wifi_stick::size_words(pi.size)).show_ui(ui, |ui| {
                for size in wifi_stick::SIZES {
                    ui.selectable_value(&mut pi.size, size, wifi_stick::size_words(size));
                }
            });
        });
    }
    if ui.button(crate::i18n::tr("Make these changes")).on_hover_text(crate::i18n::tr("Signs in to the Pi and makes the changes listed, in turn")).clicked() {
        ask = Some(PiAsk::SetUp(changes));
    }
    ask
}

impl Limoniter {
    /// Looks at the Pi, or sets it up, in the background, for the device selected in the Devices box.
    pub(super) fn pi_setup_start(&mut self, ask: PiAsk) {
        let Dialog::Devices(state) = &mut self.dialog else {
            return;
        };
        let Some(device) = state.devices.get(state.selected) else {
            return;
        };
        let (Place::PiStick { image, .. }, Some(site)) = (&device.place, device.place.ssh_site()) else {
            return;
        };
        let (image, place) = (image.trim().to_string(), device.place.clone());
        let typed = std::mem::take(&mut state.pi.password);
        // A password typed here is used for the rest of the session, as one typed in the Send box is.
        if !typed.is_empty() {
            let secret = if site.key_file.is_some() { crate::remote::Secret::KeyPassphrase(Some(typed)) } else { crate::remote::Secret::Password(typed) };
            self.remote_secrets.insert(site.key(), secret);
        }
        let secret = self.secret_for(&site);
        let known = self.known_hosts.clone();
        let steps = Arc::new(Mutex::new(Vec::new()));
        let (tell, result) = std::sync::mpsc::channel();
        let (worker_steps, worker_ask) = (steps.clone(), ask.clone());
        std::thread::spawn(move || {
            let say = |step: String| worker_steps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(step);
            say(crate::i18n::tf!("Connecting to the Pi at {}\u{2026}", site.host));
            let opened = wifi_stick::SshShell::open(&site, &secret, &known);
            let finished = match (opened, worker_ask) {
                (Err(refused), PiAsk::Look) => Finished::Looked(Err(refused)),
                (Err(refused), PiAsk::SetUp(_)) => Finished::SetUp(Err(refused)),
                (Ok(mut shell), PiAsk::Look) => {
                    say(crate::i18n::tr("Looking at how it's set up\u{2026}").into());
                    Finished::Looked(wifi_stick::look_for_setup(&mut shell, &image).map_err(Refused::Failed))
                }
                (Ok(mut shell), PiAsk::SetUp(agreed)) => Finished::SetUp(set_up_agreed(&mut shell, &image, &agreed, &say).map_err(Refused::Failed)),
            };
            let _ = tell.send(finished);
        });
        if let Dialog::Devices(state) = &mut self.dialog {
            let size = state.pi.size;
            state.pi = PiSetup { place: Some(place), size, work: Some((steps, result)), state: if matches!(ask, PiAsk::Look) { None } else { state.pi.state.take() }, ..PiSetup::default() };
        }
    }

    /// Takes in what working with the Pi came to, once it has.
    pub(super) fn pi_setup_poll(&mut self, ctx: &Context) {
        let Dialog::Devices(state) = &mut self.dialog else {
            return;
        };
        let Some((steps, result)) = &state.pi.work else {
            return;
        };
        ctx.request_repaint_after(Duration::from_millis(100));
        let finished = match result.try_recv() {
            Ok(finished) => finished,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Finished::Looked(Err(Refused::Failed(crate::i18n::tr("It stopped unexpectedly.").into()))),
        };
        let said = steps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let pi = &mut state.pi;
        pi.work = None;
        let site = pi.place.as_ref().and_then(Place::ssh_site);
        let refused = match finished {
            Finished::Looked(Ok(found)) => {
                pi.state = Some(found);
                return;
            }
            Finished::SetUp(Ok(restarting)) => {
                // The first step was connecting; the rest are the changes made.
                let done: Vec<String> = said.into_iter().skip(1).collect();
                if restarting {
                    pi.steps = done;
                    pi.state = None;
                    pi.note = crate::i18n::tr("Done. The Pi is restarting: look again in a minute or so, and it should be set up.").into();
                } else {
                    // Looked at again, to show it's set up, with what was done still showing.
                    self.pi_setup_start(PiAsk::Look);
                    if let Dialog::Devices(state) = &mut self.dialog {
                        state.pi.steps = done;
                        state.pi.note = crate::i18n::tr("Done.").into();
                    }
                }
                return;
            }
            Finished::Looked(Err(refused)) => refused,
            Finished::SetUp(Err(refused)) => {
                pi.steps = said.into_iter().skip(1).collect();
                refused
            }
        };
        let Some(site) = site else {
            return;
        };
        let text = refused.describe(&site);
        pi.failed = true;
        match refused {
            Refused::UnknownHost(print) => {
                pi.note = text.clone();
                if ask_yes_no("A server not met before", &crate::i18n::tf!("{text}\n\nTrust it, and look at the Pi?")) {
                    self.known_hosts.trust(&site, &print);
                    self.save_settings_if_changed();
                    self.pi_setup_start(PiAsk::Look);
                }
            }
            Refused::SignIn(_) => {
                self.remote_secrets.remove(&site.key());
                if let Dialog::Devices(state) = &mut self.dialog {
                    state.pi.note = crate::i18n::tf!("{text} Type the password, and look again.");
                    state.pi.ask_password = true;
                }
            }
            _ => pi.note = text,
        }
    }
}

/// Sets the Pi up with the changes the person agreed to that are still needed: it's looked at again first, as it
/// may have changed since, and nothing is done that wasn't agreed to. True if it's restarting.
fn set_up_agreed(shell: &mut dyn wifi_stick::Shell, image: &str, agreed: &[Change], say: &dyn Fn(String)) -> Result<bool, String> {
    let state = wifi_stick::look_for_setup(shell, image)?;
    let size = agreed.iter().find_map(|change| if let Change::Image(size) = change { Some(*size) } else { None }).unwrap_or(1024);
    let (needed, _) = wifi_stick::plan(&state, image, size);
    let changes: Vec<Change> = needed.into_iter().filter(|change| agreed.contains(change)).collect();
    wifi_stick::set_up(shell, &state, image, &changes, say)?;
    Ok(changes.contains(&Change::Restart))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Pi that answers the setup's look with what it's given, and keeps every command it's sent.
    struct FakePi {
        looks: String,
        ran: Vec<String>,
    }

    impl wifi_stick::Shell for FakePi {
        fn run(&mut self, command: &str) -> Result<(i32, String), String> {
            self.ran.push(command.to_string());
            Ok((0, if command.contains("model=") { self.looks.clone() } else { String::new() }))
        }

        fn put(&mut self, _: &crate::deploy::Payload, _: &str, _: &std::sync::atomic::AtomicU64, _: &std::sync::atomic::AtomicBool) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn only_changes_agreed_to_and_still_needed_are_made() {
        // The overlay was added by hand since the person looked: only the image, which they agreed to, is made.
        let looks = "model=Raspberry Pi Zero 2 W Rev 1.0\nuid=1000\nsudo=yes\nboot=yes\nfree=9000000\nmkfs=yes\nconfig_file=/boot/firmware/config.txt\n---config---\n[all]\ndtoverlay=dwc2\n".to_string();
        let mut pi = FakePi { looks, ran: Vec::new() };
        let said = Mutex::new(Vec::new());
        let restarting = set_up_agreed(&mut pi, "/piusb.bin", &[Change::Overlay, Change::Image(2048), Change::Restart], &|step| said.lock().unwrap().push(step)).unwrap();
        assert!(!restarting);
        assert_eq!(pi.ran.len(), 2, "{:?}", pi.ran);
        assert!(pi.ran[1].contains("mkfs.vfat -F 32") && pi.ran[1].contains("2048M") && pi.ran[1].starts_with("sudo -n sh -c"), "{}", pi.ran[1]);
        assert!(!pi.ran.iter().any(|command| command.contains("dtoverlay") || command.contains("reboot")));
        assert_eq!(said.lock().unwrap().len(), 1);
    }
}
