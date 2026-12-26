//! Keeping the computer awake while a DJ routing plays: Windows would otherwise let it sleep mid-set when no key has
//! been pressed for a while. Asked of the mixing thread itself, and let go of when that thread ends. Elsewhere
//! nothing is done yet (macOS and Linux don't sleep while sound plays through their own sound systems).

pub struct Awake;

impl Awake {
    pub fn hold() -> Awake {
        #[cfg(windows)]
        set(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        Awake
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        #[cfg(windows)]
        set(ES_CONTINUOUS);
    }
}

#[cfg(windows)]
const ES_CONTINUOUS: u32 = 0x8000_0000;
#[cfg(windows)]
const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;

#[cfg(windows)]
fn set(flags: u32) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    // A plain call with a number, which can't touch memory.
    unsafe {
        SetThreadExecutionState(flags);
    }
}
