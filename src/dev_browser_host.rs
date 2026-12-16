//! The window's side of Limoniter's own browser window: F9 on a web page opens it in Chrome or Edge with a profile
//! of its own, where it was last put for the project, reloads it the next time instead of opening another, and
//! shows the page's console in the Output panel. Without Chrome or Edge, or if the person chose the default
//! browser, the page opens as it always has.

use super::*;
use crate::dev_browser::{Bounds, BoundsStore, Browser, Event, Open, Out};

/// The browser window being driven, if one is.
#[derive(Default)]
pub(super) struct DevBrowser {
    browser: Option<Browser>,
}

/// Where the windows' places are kept, and the browser's own profile, beside the settings.
fn places_path() -> Option<PathBuf> {
    settings_folder().map(|folder| folder.join("browser-windows.tsv"))
}

fn profile_folder() -> Option<PathBuf> {
    settings_folder().map(|folder| folder.join("browser-profile"))
}

impl Limoniter {
    /// Shows a web page that's served from `folder`: in Limoniter's own browser window if that's wanted and Chrome
    /// or Edge is here, else in the system's browser. Returns what went wrong, if the system's browser failed.
    pub(super) fn show_web_page(&mut self, address: &str, folder: &Path) -> Result<(), String> {
        let own = (!cfg!(test) && self.prefs.own_browser).then(crate::dev_browser::find_browser).flatten();
        let (Some(program), Some(profile), Some(places)) = (own, profile_folder(), places_path()) else {
            return crate::platform::open_web_page(address);
        };
        // Kept for the project the page is in, or else its folder.
        let key = self.project.as_ref().map(|p| p.folder()).filter(|f| folder.starts_with(f)).unwrap_or_else(|| folder.to_path_buf()).display().to_string();
        let open = Open { address: address.to_string(), saved: BoundsStore::new(places).get(&key), key, root: folder.to_path_buf() };
        if self.dev_browser.browser.as_ref().is_some_and(|b| b.show(open.clone())) {
            return Ok(());
        }
        let wake = self.waker.clone();
        self.dev_browser.browser = Some(Browser::start(program, profile, open, move || {
            if let Some(ctx) = &wake {
                ctx.request_repaint();
            }
        }));
        Ok(())
    }

    /// Takes in what the browser window says: its console, where it's been put, or that it's gone.
    pub(super) fn dev_browser_tick(&mut self) {
        let Some(browser) = &self.dev_browser.browser else { return };
        let mut said = Vec::new();
        while let Ok(event) = browser.events.try_recv() {
            said.push(event);
        }
        for event in said {
            match event {
                Event::Out(Out::Line(line)) => self.script_print(line, false),
                Event::Out(Out::Moved(key, bounds)) => self.keep_browser_place(&key, &bounds),
                Event::Failed(why, address) => {
                    self.dev_browser.browser = None;
                    self.script_print(crate::i18n::tf!("Limoniter's own browser window couldn't be opened ({why}), so the page is opened in the default browser."), false);
                    if let Err(problem) = crate::platform::open_web_page(&address) {
                        self.script_print(problem, false);
                    }
                }
                Event::Gone => self.dev_browser.browser = None,
            }
        }
    }

    fn keep_browser_place(&self, key: &str, bounds: &Bounds) {
        if let Some(places) = places_path() {
            BoundsStore::new(places).set(key, bounds);
        }
    }
}
