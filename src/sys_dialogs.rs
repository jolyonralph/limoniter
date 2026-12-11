//! The system's own dialogs (file pickers and message boxes), opened over Limoniter's window. Given the window
//! as their parent, the system keeps them in front of it and modal: a click on the window behind can't send one
//! to the back, which would leave Limoniter looking frozen while it waits for an answer nobody can see.
//!
//! Every dialog is made here (clippy refuses `rfd::FileDialog::new` and `rfd::MessageDialog::new` elsewhere).

use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle};
use std::sync::OnceLock;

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
        if let Ok(chosen) = shell_folder_picker(&self.title, self.directory.as_deref()) {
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
        // WSL's Linux files. Asking for file-system folders only hides the "Linux" entry in the left-hand list (it's a
        // virtual folder), though what's inside it is ordinary \\wsl.localhost\… paths, so its root is put there as a
        // place of its own (\\wsl$ on Windows before 11). Nothing is added where WSL isn't installed.
        for root in ["\\\\wsl.localhost", "\\\\wsl$"] {
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(root), None) {
                let _ = dialog.AddPlace(&item, FDAP_TOP);
                break;
            }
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

/// A file picker (open, save or choose a folder) over Limoniter's window.
#[allow(clippy::disallowed_methods)] // The one place a file dialog is made.
pub fn file_dialog() -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new();
    match MAIN.get() {
        Some(main) => dialog.set_parent(&Parent(main)),
        None => dialog,
    }
}

/// A message box (a question, a warning) over Limoniter's window.
#[allow(clippy::disallowed_methods)] // The one place a message box is made.
pub fn message_dialog() -> rfd::MessageDialog {
    let dialog = rfd::MessageDialog::new();
    match MAIN.get() {
        Some(main) => dialog.set_parent(&Parent(main)),
        None => dialog,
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
}
