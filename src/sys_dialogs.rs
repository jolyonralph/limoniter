//! The system's own dialogs (file pickers and message boxes), opened over Limoniter's window. Given the window
//! as their parent, the system keeps them in front of it and modal: a click on the window behind can't send one
//! to the back, which would leave Limoniter looking frozen while it waits for an answer nobody can see.
//!
//! Every dialog is made here (clippy refuses `rfd::FileDialog::new` and `rfd::MessageDialog::new` elsewhere).

use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle};
use std::sync::OnceLock;

#[cfg(not(test))]
pub use rfd::{FileDialog, MessageDialog};
#[cfg(test)]
pub type FileDialog = unseen::Unseen<rfd::FileDialog>;
#[cfg(test)]
pub type MessageDialog = unseen::Unseen<rfd::MessageDialog>;

/// Limoniter's main window, as the system knows it.
struct Handles {
    window: RawWindowHandle,
    display: RawDisplayHandle,
}

// SAFETY: these are only the system's names for the main window, which lasts as long as the program. They're
// handed to the system's dialog code, from whichever thread opens a dialog, and never used to reach memory.
unsafe impl Send for Handles {}
unsafe impl Sync for Handles {}

static MAIN: OnceLock<Handles> = OnceLock::new();

/// Remembers the main window once it exists, so the dialogs opened after can sit over it.
pub fn remember_window(window: &(impl HasWindowHandle + HasDisplayHandle)) {
    if let (Ok(w), Ok(d)) = (window.window_handle(), window.display_handle()) {
        let _ = MAIN.set(Handles { window: w.as_raw(), display: d.as_raw() });
    }
}

/// The main window as a dialog's parent.
struct Parent(&'static Handles);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: the main window outlives every dialog (see `Handles`).
        Ok(unsafe { WindowHandle::borrow_raw(self.0.window) })
    }
}

impl HasDisplayHandle for Parent {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        // SAFETY: as above.
        Ok(unsafe { DisplayHandle::borrow_raw(self.0.display) })
    }
}

/// A folder picker over Limoniter's window, with rfd's names (`set_title`, `set_directory`, `pick_folder`). On
/// Windows it asks the shell for file-system folders only (as VS Code and .NET do), so a virtual place such as the
/// Desktop at the top of the tree gives its real folder; rfd's picker doesn't ask, and the shell then says "No object
/// for moniker" for a Desktop kept in OneDrive. Elsewhere, and if the shell's picker can't be made, it's rfd's.
pub struct FolderDialog {
    title: String,
    directory: Option<std::path::PathBuf>,
}

pub fn folder_dialog() -> FolderDialog {
    FolderDialog { title: String::new(), directory: None }
}

impl FolderDialog {
    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    pub fn set_directory(mut self, directory: impl AsRef<std::path::Path>) -> Self {
        self.directory = Some(directory.as_ref().to_path_buf());
        self
    }

    /// The folder chosen; None if the picker was cancelled.
    pub fn pick_folder(self) -> Option<std::path::PathBuf> {
        #[cfg(windows)]
        if !cfg!(test)
            && let Ok(chosen) = shell_folder_picker(&self.title, self.directory.as_deref())
        {
            return chosen;
        }
        let mut dialog = file_dialog();
        if !self.title.is_empty() {
            dialog = dialog.set_title(self.title);
        }
        if let Some(directory) = self.directory {
            dialog = dialog.set_directory(directory);
        }
        dialog.pick_folder()
    }
}

/// Windows' own folder picker, file-system folders only. Ok(None) when cancelled; Err if it couldn't be shown.
#[cfg(windows)]
fn shell_folder_picker(title: &str, start: Option<&std::path::Path>) -> windows::core::Result<Option<std::path::PathBuf>> {
    use windows::Win32::System::Com::{COINIT, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
    // SAFETY: COM is set up on this thread for the picker, and undone only if this call did it (the window's thread
    // usually has it already).
    unsafe {
        let started = CoInitializeEx(None, COINIT(COINIT_APARTMENTTHREADED.0 | COINIT_DISABLE_OLE1DDE.0)).is_ok();
        let chosen = show_shell_folder_picker(title, start);
        if started {
            CoUninitialize();
        }
        chosen
    }
}

#[cfg(windows)]
fn show_shell_folder_picker(title: &str, start: Option<&std::path::Path>) -> windows::core::Result<Option<std::path::PathBuf>> {
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::{FDAP_TOP, FILEOPENDIALOGOPTIONS, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
    use windows::core::HSTRING;
    // SAFETY: COM calls on a thread set up for it, each result checked; the path string is freed once copied.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()?;
        dialog.SetOptions(FILEOPENDIALOGOPTIONS(options.0 | FOS_PICKFOLDERS.0 | FOS_FORCEFILESYSTEM.0 | FOS_PATHMUSTEXIST.0 | FOS_NOCHANGEDIR.0))?;
        if !title.is_empty() {
            dialog.SetTitle(&HSTRING::from(title))?;
        }
        if let Some(start) = start
            && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start.as_os_str()), None)
        {
            let _ = dialog.SetFolder(&item);
        }
        // WSL's Linux files. Asking for file-system folders only hides the "Linux" entry in the left-hand list, and
        // the same goes for it added as a place: it's a virtual folder. What's in it (\\wsl.localhost\Ubuntu, one
        // per distribution) is ordinary folders, so each is put there as a place of its own, in Linux's own order.
        for place in wsl_places().iter().rev() {
            let _ = dialog.AddPlace(place, FDAP_TOP);
        }
        let owner = MAIN.get().and_then(|main| match main.window {
            RawWindowHandle::Win32(w) => Some(HWND(w.hwnd.get() as *mut core::ffi::c_void)),
            _ => None,
        });
        if let Err(e) = dialog.Show(owner) {
            return if e.code() == ERROR_CANCELLED.to_hresult() { Ok(None) } else { Err(e) };
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0 as *const core::ffi::c_void));
        Ok(path.ok().map(std::path::PathBuf::from))
    }
}

/// WSL's distributions as the shell lists them under "Linux" (\\wsl.localhost, or \\wsl$ before Windows 11), the
/// ones that are ordinary folders. Empty where WSL isn't installed. COM must be set up on this thread.
#[cfg(windows)]
fn wsl_places() -> Vec<windows::Win32::UI::Shell::IShellItem> {
    use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
    use windows::Win32::UI::Shell::{BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
    use windows::core::HSTRING;
    let mut places = Vec::new();
    for root in ["\\\\wsl.localhost", "\\\\wsl$"] {
        // SAFETY: COM calls on a thread set up for it (see above), each result checked.
        unsafe {
            let Ok(linux) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(root), None) else { continue };
            let Ok(items) = linux.BindToHandler::<Option<&IBindCtx>, IEnumShellItems>(None, &BHID_EnumItems) else { continue };
            loop {
                let mut next = [None];
                if items.Next(&mut next, None).is_err() {
                    break;
                }
                let Some(item) = next[0].take() else { break };
                // Only an ordinary folder has a file-system path (the name is freed once seen).
                if let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                    CoTaskMemFree(Some(name.0 as *const core::ffi::c_void));
                    places.push(item);
                }
            }
        }
        if !places.is_empty() {
            break;
        }
    }
    places
}

/// A file picker (open, save or choose a folder) over Limoniter's window.
#[allow(clippy::disallowed_methods)] // The one place a file dialog is made.
pub fn file_dialog() -> FileDialog {
    let dialog = rfd::FileDialog::new();
    let dialog = match MAIN.get() {
        Some(main) => dialog.set_parent(&Parent(main)),
        None => dialog,
    };
    #[cfg(test)]
    let dialog = unseen::Unseen(dialog);
    dialog
}

/// A message box (a question, a warning) over Limoniter's window.
#[allow(clippy::disallowed_methods)] // The one place a message box is made.
pub fn message_dialog() -> MessageDialog {
    let dialog = rfd::MessageDialog::new();
    let dialog = match MAIN.get() {
        Some(main) => dialog.set_parent(&Parent(main)),
        None => dialog,
    };
    #[cfg(test)]
    let dialog = unseen::Unseen(dialog);
    dialog
}

/// The dialogs the tests get: made as the real ones are, but never shown, and answered with Cancel. A real one would come up
/// on the screen of whoever runs the tests, and wait there for an answer.
#[cfg(test)]
pub mod unseen {
    use std::path::{Path, PathBuf};

    pub struct Unseen<T>(pub(super) T);

    impl Unseen<rfd::FileDialog> {
        pub fn set_title(self, title: impl Into<String>) -> Self {
            Self(self.0.set_title(title))
        }
        pub fn add_filter(self, name: impl Into<String>, endings: &[impl ToString]) -> Self {
            Self(self.0.add_filter(name, endings))
        }
        pub fn set_directory(self, folder: impl AsRef<Path>) -> Self {
            Self(self.0.set_directory(folder))
        }
        pub fn set_file_name(self, name: impl Into<String>) -> Self {
            Self(self.0.set_file_name(name))
        }
        pub fn pick_file(self) -> Option<PathBuf> {
            None
        }
        pub fn pick_files(self) -> Option<Vec<PathBuf>> {
            None
        }
        pub fn pick_folder(self) -> Option<PathBuf> {
            None
        }
        pub fn save_file(self) -> Option<PathBuf> {
            None
        }
    }

    impl Unseen<rfd::MessageDialog> {
        pub fn set_title(self, title: impl Into<String>) -> Self {
            Self(self.0.set_title(title))
        }
        pub fn set_level(self, level: rfd::MessageLevel) -> Self {
            Self(self.0.set_level(level))
        }
        pub fn set_description(self, words: impl Into<String>) -> Self {
            Self(self.0.set_description(words))
        }
        pub fn set_buttons(self, buttons: rfd::MessageButtons) -> Self {
            Self(self.0.set_buttons(buttons))
        }
        pub fn show(self) -> rfd::MessageDialogResult {
            rfd::MessageDialogResult::Cancel
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn dialogs_can_be_made_before_and_without_a_window() {
        // Before the window exists (a message at startup, or in tests), a dialog is made with no parent.
        let _ = super::file_dialog().set_title("x");
        let _ = super::message_dialog().set_title("x");
    }

    #[test]
    fn a_test_never_puts_a_dialog_on_the_screen() {
        assert_eq!(super::message_dialog().set_title("x").set_description("Save?").show(), rfd::MessageDialogResult::Cancel);
        assert!(super::file_dialog().set_title("x").save_file().is_none());
        assert!(super::folder_dialog().set_title("x").pick_folder().is_none());
    }

    #[cfg(windows)]
    #[test]
    fn the_folder_picker_offers_each_wsl_distribution_as_an_ordinary_folder() {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
        use windows::Win32::UI::Shell::SIGDN_FILESYSPATH;
        // SAFETY: COM set up for this test's thread and undone after; each name freed once copied.
        let paths: Vec<String> = unsafe {
            let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let paths = super::wsl_places()
                .iter()
                .map(|place| {
                    let name = place.GetDisplayName(SIGDN_FILESYSPATH).expect("a place with a path");
                    let path = name.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(name.0 as *const core::ffi::c_void));
                    path
                })
                .collect();
            if started {
                CoUninitialize();
            }
            paths
        };
        eprintln!("WSL places: {paths:?}");
        // None where WSL isn't installed (as on CI); otherwise \\wsl.localhost\NAME, never the virtual root.
        assert!(paths.iter().all(|p| p.starts_with("\\\\wsl") && p.trim_end_matches('\\').matches('\\').count() == 3), "{paths:?}");
    }
}
