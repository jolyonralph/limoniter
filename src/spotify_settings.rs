//! Settings, Sound, Spotify: the Client ID, the steps to get one, and signing in and out. The account itself lives in
//! `spotify`; this only draws what the Settings window shows and says what was pressed.

use crate::settings::Outcome;
use crate::spotify::Account;
use crate::spotify_auth::REDIRECT;
use crate::theme;
use eframe::egui::{self, RichText, Ui};

/// Where an app is made.
pub const DASHBOARD: &str = "https://developer.spotify.com/dashboard";

/// What the section needs to show.
pub struct View<'a> {
    pub client_id: &'a mut String,
    pub account: Account,
    /// Who is signed in.
    pub name: String,
    /// Why the last sign-in didn't work, or what's wrong now, in words.
    pub trouble: Option<String>,
}

pub fn draw(ui: &mut Ui, view: &mut View<'_>, outcome: &mut Option<Outcome>) {
    let dim = |text: String| RichText::new(text).color(theme::text_dim());
    ui.add(egui::Label::new(dim(crate::i18n::tr("Spotify plays the sound; Limoniter is its remote control (Spotify Connect). Controlling playback needs Spotify Premium. Each person makes their own free Spotify app and pastes its Client ID here: Spotify allows only a few people on each one, so Limoniter has none of its own. Nothing is sent anywhere but to Spotify.").to_string())).wrap());
    ui.add_space(4.0);
    egui::CollapsingHeader::new(crate::i18n::tr("How to get a Client ID")).id_salt("spotify-guide").default_open(view.client_id.trim().is_empty()).show(ui, |ui| {
        let step = |ui: &mut Ui, text: &str| {
            ui.add(egui::Label::new(RichText::new(crate::i18n::tr(text)).color(theme::text())).wrap());
        };
        step(ui, "1. Open the Spotify developer dashboard and log in with your Spotify account.");
        if ui.button(crate::i18n::tr("Open the dashboard")).on_hover_text(DASHBOARD).clicked() {
            let _ = crate::platform::open_web_page(DASHBOARD);
        }
        step(ui, "2. Choose Create app. Give it any name and description. Under APIs used, tick Web API.");
        step(ui, "3. In Redirect URIs, add exactly this address (Spotify doesn't accept localhost):");
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(REDIRECT).monospace()).selectable(true));
            if ui.button(crate::i18n::tr("Copy")).clicked() {
                ui.ctx().copy_text(REDIRECT.to_string());
            }
        });
        step(ui, "4. Save, then open the app's Settings and copy its Client ID. There's no secret to copy.");
        step(ui, "5. Paste the Client ID below and choose Sign in. Your browser asks you to agree, then you can close its tab.");
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Client ID"));
        let busy = view.account != Account::SignedOut;
        ui.add_enabled(!busy, egui::TextEdit::singleline(view.client_id).desired_width(260.0).hint_text(crate::i18n::tr("Paste the Client ID")).char_limit(64));
    });
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| match view.account {
        Account::SignedIn => {
            ui.label(crate::i18n::tf!("Signed in as {name}", name = view.name));
            if ui.button(crate::i18n::tr("Sign out")).on_hover_text(crate::i18n::tr("Forgets the sign-in kept in the system's secret store")).clicked() {
                *outcome = Some(Outcome::SpotifySignOut);
            }
        }
        Account::Waiting => {
            ui.label(RichText::new(crate::i18n::tr("Waiting for the browser\u{2026}")).color(theme::accent()));
            if ui.button(crate::i18n::tr("Cancel")).clicked() {
                *outcome = Some(Outcome::SpotifyCancel);
            }
        }
        Account::SignedOut => {
            let ready = !view.client_id.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Sign in"))).on_hover_text(crate::i18n::tr("Opens Spotify's page in your browser, where you agree to let Limoniter control playback")).clicked() {
                *outcome = Some(Outcome::SpotifySignIn);
            }
            ui.label(dim(crate::i18n::tr("Not signed in").to_string()));
        }
    });
    if let Some(trouble) = &view.trouble {
        ui.add(egui::Label::new(RichText::new(trouble).color(theme::problem_mark())).wrap());
    }
}
