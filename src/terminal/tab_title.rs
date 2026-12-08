//! Updates the Windows Terminal tab title for this console.
//!
//! ConPTY forwards console title changes to the terminal. Saving the title
//! through the console API lets Flower restore it even when the shell stays open.
//! Project changes affect the displayed title for the current session only.

use std::path::Path;

use windows_sys::Win32::System::Console::{GetConsoleTitleW, SetConsoleTitleW};

use crate::app::file_name;

pub(super) struct TabTitle {
    previous: Vec<u16>,
    current: String,
}

impl TabTitle {
    /// Captures the console's current UTF-16 title before the first update.
    pub(super) fn new() -> Self {
        // Windows limits console titles to less than 64 KiB.
        let mut previous = vec![0; 64 * 1024];
        // SAFETY: The buffer has the specified number of writable UTF-16 units.
        let length =
            unsafe { GetConsoleTitleW(previous.as_mut_ptr(), previous.len() as u32) } as usize;
        previous.truncate(length + 1);
        Self {
            previous,
            current: String::new(),
        }
    }

    /// Uses the workspace root so switching editor files leaves the title alone.
    pub(super) fn update(&mut self, project: Option<&Path>) {
        let mut title = String::from(crate::BRAND);
        if let Some(project) = project {
            title.push_str(" | ");
            title.extend(file_name(project).chars().filter(|ch| !ch.is_control()));
        }
        if title != self.current {
            let wide = title.encode_utf16().chain([0]).collect::<Vec<_>>();
            // SAFETY: The UTF-16 buffer is null-terminated and lives through the call.
            if unsafe { SetConsoleTitleW(wide.as_ptr()) } != 0 {
                self.current = title;
            }
        }
    }
}

impl Drop for TabTitle {
    fn drop(&mut self) {
        if !self.current.is_empty() {
            // SAFETY: The saved buffer includes a terminator written by the
            // console, or its original zero when the console has no title.
            unsafe { SetConsoleTitleW(self.previous.as_ptr()) };
        }
    }
}
