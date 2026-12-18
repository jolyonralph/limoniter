//! What a window that there's only ever one of keeps between frames (the Words window, the name maker, Readability), in
//! one place for the whole program. Tests run side by side in one program, so there each has its own: one test's open
//! Words window was once drawn over another's tracker, and took its clicks.

macro_rules! one_window {
    ($of:ty) => {
        fn window() -> &'static std::sync::Mutex<$of> {
            #[cfg(not(test))]
            {
                static WINDOW: std::sync::Mutex<$of> = std::sync::Mutex::new(<$of>::new());
                &WINDOW
            }
            #[cfg(test)]
            {
                thread_local! {
                    static WINDOW: &'static std::sync::Mutex<$of> = Box::leak(Box::new(std::sync::Mutex::new(<$of>::new())));
                }
                WINDOW.with(|w| *w)
            }
        }
    };
}
pub(crate) use one_window;
