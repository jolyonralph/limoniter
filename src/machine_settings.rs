//! A saved machine's settings as the Machines box changes them: a PC's model, memory, display and sound cards, an
//! Amiga's model, a Macintosh's model and memory. They're kept in the machine's description (see `machine_store`) in the words `pc_host` and the
//! Amiga's core read; a setting this doesn't know is left as it is.

use crate::amiga_machine::{self, Accelerator};
use crate::i18n::{tf, tr};
use crate::machine_store::Saved;
use crate::mac_machine::Model as Mac;
use crate::pc::machine::{Config, Display, Model};
use eframe::egui;

/// The Amiga models offered: those PUAE runs, as it names them, and those that are Limoniter's own.
pub const AMIGA_MODELS: [&str; 11] = ["A500", "A500+", "A600", "A1200", AA, A3000, A4000, A4000_40, A3000_PLUS, AAA, A5000];
/// Those of them that are.
const OURS: [&str; 7] = [AA, A3000, A4000, A4000_40, A3000_PLUS, AAA, A5000];
pub const AA: &str = "A1200 (built-in)";
pub const A3000: &str = "Amiga 3000";
pub const A4000: &str = "Amiga 4000/030";
pub const A4000_40: &str = "Amiga 4000/040";
pub const A3000_PLUS: &str = "Amiga 3000+";
pub const AAA: &str = "Amiga 1600";
/// What 0.27.0 called it, in the machines saved with it.
const AAA_BEFORE: &str = "Amiga AAA";
pub const A5000: &str = "AAA Amiga 5000";
/// The one a new machine is.
const USUAL_AMIGA: usize = 3;

/// Whether a saved machine is one that runs on the built-in Amiga.
pub fn is_built_in(saved: &Saved) -> bool {
    built_in(saved).is_some()
}

/// Which of the built-in ones it is, if it is one.
pub fn built_in(saved: &Saved) -> Option<amiga_machine::Model> {
    match saved.setting("model").filter(|_| saved.kind == "amiga")? {
        AA => Some(amiga_machine::Model::A1200),
        A3000 => Some(amiga_machine::Model::A3000),
        A4000 => Some(amiga_machine::Model::A4000),
        A4000_40 => Some(amiga_machine::Model::A4000For40),
        A3000_PLUS => Some(amiga_machine::Model::A3000Plus),
        AAA | AAA_BEFORE => Some(amiga_machine::Model::Aaa),
        A5000 => Some(amiga_machine::Model::A5000),
        _ => None,
    }
}

/// The PC's sound cards: as settings name them, and as they're called.
pub const SOUND_CARDS: [(&str, &str); 3] = [("adlib", "AdLib"), ("blaster", "Sound Blaster"), ("mpu401", "MPU-401")];

#[derive(Clone, Debug, PartialEq)]
pub enum MachineSettings {
    Pc { model: Model, memory_kb: u32, display: Display, cards: [bool; 3] },
    /// The accelerator is for Limoniter's own.
    Amiga { model: usize, accelerator: Option<Accelerator> },
    Mac { model: Mac, kilobytes: usize },
}

/// The model a saved Macintosh is.
pub fn mac_model(saved: &Saved) -> Option<Mac> {
    Mac::ALL.into_iter().find(|m| saved.setting("model") == Some(m.id()))
}

/// A Macintosh's memory in words.
pub fn mac_memory(kilobytes: usize) -> String {
    match kilobytes {
        0..1024 => tf!("{kilobytes}K"),
        k if k.is_multiple_of(1024) => tf!("{} MB", k / 1024),
        k => tf!("{} MB", k as f32 / 1024.0),
    }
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
            return MachineSettings::Amiga { model: USUAL_AMIGA, accelerator: None };
        }
        if kind == "mac" {
            // One there's a ROM for, of those that can have a hard disk, with room for System 7.
            let model = crate::mac_roms::chosen().model().filter(|m| m.has_scsi()).unwrap_or(Mac::Plus);
            return MachineSettings::Mac { model, kilobytes: *model.memory().last().expect("it has some") };
        }
        let config = Config::new(Model::Ibm5160);
        MachineSettings::Pc { model: config.model, memory_kb: config.memory_kb, display: config.display, cards: [false; 3] }
    }

    /// A saved machine's, as `pc_host` would start it.
    pub fn of(saved: &Saved) -> MachineSettings {
        let mut settings = MachineSettings::fresh(&saved.kind);
        match &mut settings {
            MachineSettings::Amiga { model, accelerator } => {
                *accelerator = saved.setting("accelerator").and_then(amiga_machine::accelerator_from);
                let name = saved.setting("model").map(|name| if name == AAA_BEFORE { AAA } else { name });
                if let Some(at) = AMIGA_MODELS.iter().position(|m| name == Some(*m)) {
                    *model = at;
                }
            }
            MachineSettings::Mac { model, kilobytes } => {
                if let Some(m) = mac_model(saved) {
                    *model = m;
                }
                if let Some(k) = saved.setting("memory").and_then(|m| m.parse().ok()) {
                    *kilobytes = k;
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

    /// Whether the model can have a hard disk.
    pub fn has_hard_disks(&self) -> bool {
        !matches!(self, MachineSettings::Mac { model, .. } if !model.has_scsi())
    }

    /// The memory one the model can have.
    fn settle(&mut self) {
        if let MachineSettings::Pc { model, memory_kb, .. } = self {
            let (least, most) = model.memory_range();
            *memory_kb = (*memory_kb).clamp(least, most);
        }
        if let MachineSettings::Mac { model, kilobytes } = self
            && !model.memory().contains(kilobytes)
        {
            *kilobytes = model.memory()[0];
        }
    }

    /// Puts them in a machine's description, which the caller saves.
    pub fn write(&self, saved: &mut Saved) {
        match self {
            MachineSettings::Amiga { model, accelerator } => {
                let model = AMIGA_MODELS[(*model).min(AMIGA_MODELS.len() - 1)];
                saved.set_setting("model", model);
                if OURS.contains(&model) {
                    saved.set_setting("accelerator", &amiga_machine::accelerator_id(*accelerator));
                    // One's little use with nothing but the chips' memory.
                    if accelerator.is_some() && saved.setting("fast-ram").is_none_or(|n| n == "0") {
                        saved.set_setting("fast-ram", "8");
                    }
                }
            }
            MachineSettings::Mac { model, kilobytes } => {
                saved.set_setting("model", model.id());
                saved.set_setting("memory", &kilobytes.to_string());
            }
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
            MachineSettings::Amiga { model, accelerator } => {
                ui.horizontal(|ui| {
                    ui.label(tr("Model"));
                    egui::ComboBox::from_id_salt("machine-model").selected_text(AMIGA_MODELS[*model]).show_ui(ui, |ui| {
                        for (i, name) in AMIGA_MODELS.iter().enumerate() {
                            ui.selectable_value(model, i, *name);
                        }
                    });
                });
                if OURS.contains(&AMIGA_MODELS[*model]) {
                    ui.horizontal(|ui| {
                        ui.label(tr("Accelerator"));
                        amiga_machine::accelerator_box(ui, "machine-accelerator", accelerator);
                    });
                }
                let words = match AMIGA_MODELS[*model] {
                    AA => tr("Limoniter's own A1200: a 68EC020, the AA chips, 2 MB of chip RAM and up to 8 MB of fast RAM. It needs your Kickstart 3.0 or 3.1. The A1200 above it runs on the Amiga emulator that's downloaded."),
                    A3000 => tr("Commodore's large Amiga of 1990: the ECS chips, a 68030 and 68882 at 25 MHz, 1 MB of chip RAM, 1 MB of fast RAM and its hard disk on SCSI. Its panel can give it more memory. It runs on Limoniter's own Amiga, and needs a Kickstart 3.1 for the A3000."),
                    A4000 => tr("Commodore's large Amiga of 1992: the AA chips, a 68EC030 at 25 MHz, 2 MB of chip RAM, 2 MB of fast RAM and an IDE hard disk. Its panel can give it more memory. It runs on Limoniter's own Amiga, and needs a Kickstart 3.0 or 3.1 for the A4000: the A1200's doesn't know its hard disk or its memory."),
                    A4000_40 => tr("The Amiga 4000 with a 68040 at 25 MHz and its FPU, and 4 MB of fast RAM. It runs on Limoniter's own Amiga, and needs a Kickstart 3.0 or 3.1 for the A4000. Workbench needs the 68040.library that its Install disk has."),
                    A3000_PLUS => tr("Commodore's prototype of 1991, which was never sold: an Amiga 3000 with the AA chips, a 68030 and 68882 at 25 MHz, a DSP3210 signal processor at 50 MHz, 2 MB of chip RAM, 8 MB of fast RAM and its hard disk on SCSI. It runs on Limoniter's own Amiga, and needs a Kickstart 3.1 for the A3000: the A1200's doesn't know its hard disk."),
                    AAA => tr("The Amiga Commodore never released, with the AAA chips: a 68EC030 at 25 MHz, 4 MB of video RAM and 4 MB of fast RAM. It runs on Limoniter's own Amiga with Kickstart 3.3, which needs your Kickstart 3.1."),
                    A5000 => tr("A large AAA Amiga, as Commodore might have made one: a 68040 at 33 MHz with its FPU, a DSP3210 signal processor at 50 MHz, 4 MB of video RAM and 8 MB of fast RAM. It runs on Limoniter's own Amiga with Kickstart 3.3, which needs your Kickstart 3.1."),
                    _ => "",
                };
                if !words.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new(words).color(crate::theme::text_faint()).size(12.0)).wrap());
                }
            }
            MachineSettings::Mac { model, kilobytes } => {
                ui.horizontal(|ui| {
                    ui.label(tr("Model"));
                    egui::ComboBox::from_id_salt("machine-mac-model").selected_text(model.name()).show_ui(ui, |ui| {
                        for m in Mac::ALL {
                            ui.selectable_value(model, m, m.name());
                        }
                    });
                });
                if !model.memory().contains(kilobytes) {
                    *kilobytes = *model.memory().last().expect("it has some");
                }
                ui.horizontal(|ui| {
                    ui.label(tr("Memory"));
                    ui.add_enabled_ui(model.memory().len() > 1, |ui| {
                        egui::ComboBox::from_id_salt("machine-mac-memory").selected_text(mac_memory(*kilobytes)).show_ui(ui, |ui| {
                            for k in model.memory() {
                                ui.selectable_value(kilobytes, *k, mac_memory(*k));
                            }
                        });
                    });
                });
                let mut words = String::new();
                if !model.has_scsi() {
                    words = tr("This Mac came before hard disks were made for it: it runs from floppies only.").into();
                }
                if crate::mac_roms::chosen().rom_for(*model).is_none() {
                    words = format!("{words} {}", tr("Its ROM hasn't been chosen yet: Limoniter asks for it when the machine is started.")).trim().into();
                }
                if !words.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new(words).color(crate::theme::text_faint()).size(12.0)).wrap());
                }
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
        MachineSettings::Amiga { model: 0, accelerator: None }.write(&mut amiga);
        assert_eq!(MachineSettings::of(&amiga), MachineSettings::Amiga { model: 0, accelerator: None });
        assert_eq!(built_in(&amiga), None);
        let fast = MachineSettings::Amiga { model: AMIGA_MODELS.iter().position(|m| *m == A5000).unwrap(), accelerator: Some(Accelerator::m68040(40)) };
        fast.write(&mut amiga);
        assert!(built_in(&amiga) == Some(amiga_machine::Model::A5000) && MachineSettings::of(&amiga) == fast);
        // The Amiga 1600 by its first name.
        amiga.set_setting("model", AAA_BEFORE);
        assert_eq!(built_in(&amiga), Some(amiga_machine::Model::Aaa));
        assert!(matches!(MachineSettings::of(&amiga), MachineSettings::Amiga { model, .. } if AMIGA_MODELS[model] == "Amiga 1600"));
        let mut mac = Saved { kind: "mac".into(), ..Saved::default() };
        assert!(matches!(MachineSettings::of(&mac), MachineSettings::Mac { model: Mac::Plus, kilobytes: 4096 }));
        let se = MachineSettings::Mac { model: Mac::Se, kilobytes: 2560 };
        se.write(&mut mac);
        assert!(MachineSettings::of(&mac) == se && se.has_hard_disks());
        mac.set_setting("model", "512k");
        let small = MachineSettings::of(&mac);
        assert!(small == MachineSettings::Mac { model: Mac::Mac512, kilobytes: 512 } && !small.has_hard_disks());
    }
}
