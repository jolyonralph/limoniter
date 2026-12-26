//! A saved machine's settings as the Machines box changes them: a PC's model, memory, display and sound cards, an
//! Amiga's model. They're kept in the machine's description (see `machine_store`) in the words `pc_host` and the
//! Amiga's core read; a setting this doesn't know is left as it is.

use crate::i18n::{tf, tr};
use crate::machine_store::Saved;
use crate::pc::machine::{Config, Display, Model};
use eframe::egui;

/// The Amiga models offered, as PUAE names them.
pub const AMIGA_MODELS: [&str; 4] = ["A500", "A500+", "A600", "A1200"];

/// The PC's sound cards: as settings name them, and as they're called.
pub const SOUND_CARDS: [(&str, &str); 3] = [("adlib", "AdLib"), ("blaster", "Sound Blaster"), ("mpu401", "MPU-401")];

#[derive(Clone, Debug, PartialEq)]
pub enum MachineSettings {
    Pc { model: Model, memory_kb: u32, display: Display, cards: [bool; 3] },
    Amiga { model: usize },
}

/// The memory sizes a PC model is offered with, K.
fn memory_sizes(model: Model) -> Vec<u32> {
    let (least, most) = model.memory_range();
    [64, 128, 256, 384, 512, 640].into_iter().filter(|k| (least..=most).contains(k)).collect()
}

impl MachineSettings {
    /// A new machine's.
    pub fn fresh(kind: &str) -> MachineSettings {
        if kind == "amiga" {
            return MachineSettings::Amiga { model: AMIGA_MODELS.len() - 1 };
        }
        let config = Config::new(Model::Ibm5160);
        MachineSettings::Pc { model: config.model, memory_kb: config.memory_kb, display: config.display, cards: [false; 3] }
    }

    /// A saved machine's, as `pc_host` would start it.
    pub fn of(saved: &Saved) -> MachineSettings {
        let mut settings = MachineSettings::fresh(&saved.kind);
        match &mut settings {
            MachineSettings::Amiga { model } => {
                if let Some(at) = AMIGA_MODELS.iter().position(|m| saved.setting("model") == Some(*m)) {
                    *model = at;
                }
            }
            MachineSettings::Pc { model, memory_kb, display, cards } => {
                if let Some(m) = saved.setting("model").and_then(Model::from_id) {
                    *model = m;
                }
                if let Some(m) = saved.setting("memory").and_then(|m| m.parse().ok()) {
                    *memory_kb = m;
                }
                if let Some(d) = saved.setting("display").and_then(Display::from_id) {
                    *display = d;
                }
                let there = saved.setting("cards").unwrap_or_default();
                *cards = SOUND_CARDS.map(|(id, _)| there.split_whitespace().any(|c| c == id));
            }
        }
        settings.settle();
        settings
    }

    /// The memory one the model can have.
    fn settle(&mut self) {
        if let MachineSettings::Pc { model, memory_kb, .. } = self {
            let (least, most) = model.memory_range();
            *memory_kb = (*memory_kb).clamp(least, most);
        }
    }

    /// Puts them in a machine's description, which the caller saves.
    pub fn write(&self, saved: &mut Saved) {
        match self {
            MachineSettings::Amiga { model } => saved.set_setting("model", AMIGA_MODELS[(*model).min(AMIGA_MODELS.len() - 1)]),
            MachineSettings::Pc { model, memory_kb, display, cards } => {
                saved.set_setting("model", model.id());
                saved.set_setting("memory", &memory_kb.to_string());
                saved.set_setting("display", display.id());
                let there: Vec<&str> = SOUND_CARDS.iter().zip(cards).filter(|(_, on)| **on).map(|((id, _), _)| *id).collect();
                saved.set_setting("cards", &there.join(" "));
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        match self {
            MachineSettings::Amiga { model } => {
                ui.horizontal(|ui| {
                    ui.label(tr("Model"));
                    egui::ComboBox::from_id_salt("machine-model").selected_text(AMIGA_MODELS[*model]).show_ui(ui, |ui| {
                        for (i, name) in AMIGA_MODELS.iter().enumerate() {
                            ui.selectable_value(model, i, *name);
                        }
                    });
                });
            }
            MachineSettings::Pc { model, memory_kb, display, cards } => {
                ui.horizontal(|ui| {
                    ui.label(tr("Model"));
                    egui::ComboBox::from_id_salt("machine-pc-model").selected_text(model.name()).show_ui(ui, |ui| {
                        for m in Model::ALL {
                            ui.selectable_value(model, m, m.name());
                        }
                    });
                });
                let sizes = memory_sizes(*model);
                ui.horizontal(|ui| {
                    ui.label(tr("Memory"));
                    ui.add_enabled_ui(sizes.len() > 1, |ui| {
                        egui::ComboBox::from_id_salt("machine-pc-memory").selected_text(tf!("{memory_kb}K")).show_ui(ui, |ui| {
                            for k in sizes {
                                ui.selectable_value(memory_kb, k, tf!("{k}K"));
                            }
                        });
                    });
                });
                if !model.has_own_display() {
                    ui.horizontal(|ui| {
                        ui.label(tr("Display"));
                        egui::ComboBox::from_id_salt("machine-pc-display").selected_text(display.name()).show_ui(ui, |ui| {
                            for d in Display::ALL {
                                ui.selectable_value(display, d, d.name());
                            }
                        });
                    });
                }
                ui.horizontal(|ui| {
                    ui.label(tr("Sound cards"));
                    for ((_, name), on) in SOUND_CARDS.iter().zip(cards) {
                        ui.checkbox(on, *name);
                    }
                });
            }
        }
        self.settle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_go_into_the_description_and_come_back() {
        let mut saved = Saved { name: "Junior".into(), kind: "pc".into(), ..Saved::default() };
        saved.set_setting("speed", "slow");
        let mut chosen = MachineSettings::of(&saved);
        assert_eq!(chosen, MachineSettings::fresh("pc"));
        chosen = MachineSettings::Pc { model: Model::Tandy1000, memory_kb: 256, display: Display::Cga, cards: [true, false, true] };
        chosen.write(&mut saved);
        assert_eq!(MachineSettings::of(&saved), chosen);
        assert_eq!((saved.setting("cards"), saved.setting("speed")), (Some("adlib mpu401"), Some("slow")));
        // A model that can't have the memory gets what it can.
        saved.set_setting("model", "pc1640");
        assert!(matches!(MachineSettings::of(&saved), MachineSettings::Pc { model: Model::Pc1640, memory_kb: 640, .. }));
        let mut amiga = Saved { kind: "amiga".into(), ..Saved::default() };
        MachineSettings::Amiga { model: 0 }.write(&mut amiga);
        assert_eq!(MachineSettings::of(&amiga), MachineSettings::Amiga { model: 0 });
    }
}
