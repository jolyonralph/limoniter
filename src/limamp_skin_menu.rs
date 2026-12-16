//! LimAmp's Skin menu, the same in its own menu (the title bar's button, the right click on the main window) and in
//! Tools, LimAmp: the own skins, the classic skins the person has, and what else there is to do with a skin.

use super::limamp_host::Act;
use super::limamp_museum_host::{Installed, installed_in};
use crate::limamp_look::Look;
use eframe::egui::Ui;

/// The most classic skins listed before "More…".
pub(super) const MOST_LISTED: usize = 12;

/// The menu drawn open on its own, for a picture of it.
pub(super) fn shown_open(ctx: &eframe::egui::Context, current: &Look) {
    use eframe::egui;
    egui::Area::new(egui::Id::unique("limamp-skin-menu-shown")).order(egui::Order::Foreground).fixed_pos(egui::pos2(40.0, 60.0)).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(250.0);
            let _ = skin_items(ui, current, &listed());
        });
    });
}

/// What the menu asked for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Ask {
    Look(Look),
    Act(Act),
}

/// The classic skins to list: the skins folder's, by name.
pub(super) fn listed() -> Vec<Installed> {
    installed_in(crate::limamp::skins_folder().as_deref())
}

/// The menu's items: `current` is the choice made, `installed` the classic skins there are.
pub(super) fn skin_items(ui: &mut Ui, current: &Look, installed: &[Installed]) -> Option<Ask> {
    let mut ask = None;
    for look in [Look::Theme, Look::Light, Look::Dark, Look::Grey, Look::Matched] {
        let name = match look {
            Look::Theme => crate::i18n::tr("LimAmp (matches the theme)"),
            Look::Matched => crate::i18n::tr("Theme colours"),
            _ => look.title(),
        };
        if ui.radio(*current == look, name).clicked() {
            ask = Some(Ask::Look(look));
            ui.close();
        }
    }
    if !installed.is_empty() {
        ui.separator();
    }
    for skin in installed.iter().take(MOST_LISTED) {
        let path = skin.path.to_string_lossy().into_owned();
        if ui.radio(*current == Look::File(path.clone()), &skin.name).clicked() {
            ask = Some(Ask::Look(Look::File(path)));
            ui.close();
        }
    }
    if installed.len() > MOST_LISTED && ui.button(crate::i18n::tr("More\u{2026}")).clicked() {
        ask = Some(Ask::Act(Act::ChooseSkin));
        ui.close();
    }
    ui.separator();
    for (label, act) in [
        ("Choose a classic skin\u{2026}", Act::ChooseSkin),
        ("Get skins\u{2026}", Act::GetSkins),
        ("Make a skin for this window theme", Act::MakeSkinForWindowTheme),
        ("Use this skin for this window theme", Act::SkinForWindowTheme),
        ("Use this skin for this document theme", Act::SkinForDocumentTheme),
        ("Edit this skin in Limonite Paint", Act::EditSkin),
        ("New skin in Limonite Paint", Act::NewSkin),
        ("Save this look as a skin file (.wsz)\u{2026}", Act::SaveSkinFile),
    ] {
        // A classic skin is a file already; only LimAmp's own looks are written out.
        let own = !(act == Act::SaveSkinFile && matches!(current, Look::File(_)));
        if ui.add_enabled(own, eframe::egui::Button::new(crate::i18n::tr(label))).clicked() {
            ask = Some(Ask::Act(act));
            ui.close();
        }
    }
    ask
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Event, PointerButton, Pos2, RawInput, Rect};

    /// Everything the menu answers when clicked at every height down its column.
    fn clicked_everywhere(current: &Look, installed: &[Installed]) -> Vec<Ask> {
        let ctx = egui::Context::default();
        let mut found = Vec::new();
        let frame = |events: Vec<Event>, found: &mut Vec<Ask>| {
            let raw = RawInput { events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 900.0))), ..Default::default() };
            let _ = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    if let Some(ask) = skin_items(ui, current, installed)
                        && !found.contains(&ask)
                    {
                        found.push(ask);
                    }
                });
            });
        };
        frame(Vec::new(), &mut found);
        for y in (4..700).step_by(4) {
            let pos = Pos2::new(40.0, y as f32);
            frame(vec![Event::PointerMoved(pos)], &mut found);
            frame(vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Default::default() }], &mut found);
            frame(vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Default::default() }], &mut found);
        }
        found
    }

    fn skin(name: &str) -> Installed {
        Installed { name: name.into(), path: std::path::PathBuf::from(format!("/skins/{name}.wsz")) }
    }

    #[test]
    fn each_item_chooses_its_skin_and_the_classic_ones_are_listed() {
        let few = [skin("Aqua"), skin("Zinc")];
        let found = clicked_everywhere(&Look::Theme, &few);
        for look in [Look::Theme, Look::Light, Look::Dark, Look::Grey, Look::Matched, Look::File("/skins/Aqua.wsz".into()), Look::File("/skins/Zinc.wsz".into())] {
            assert!(found.contains(&Ask::Look(look.clone())), "{look:?}");
        }
        for act in [Act::ChooseSkin, Act::GetSkins, Act::SkinForWindowTheme, Act::SkinForDocumentTheme, Act::EditSkin, Act::NewSkin, Act::MakeSkinForWindowTheme, Act::SaveSkinFile] {
            assert!(found.contains(&Ask::Act(act)), "{act:?}");
        }
        // Many classic skins: the first few and More, which opens the file chooser.
        let many: Vec<Installed> = (0..30).map(|i| skin(&format!("s{i:02}"))).collect();
        let found = clicked_everywhere(&Look::Dark, &many);
        let files = found.iter().filter(|a| matches!(a, Ask::Look(Look::File(_)))).count();
        assert_eq!(files, MOST_LISTED);
        assert!(found.contains(&Ask::Act(Act::ChooseSkin)));
        assert!(!found.contains(&Ask::Look(Look::File("/skins/s29.wsz".into()))));
    }

    #[test]
    fn the_skins_folder_lists_wsz_and_zip_files_by_name() {
        let dir = std::env::temp_dir().join(format!("limamp-skin-menu-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["b.wsz", "A.zip", "notes.txt"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let names: Vec<String> = installed_in(Some(&dir)).into_iter().map(|i| i.name).collect();
        assert_eq!(names, ["A", "b"]);
    }
}
