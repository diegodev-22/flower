//! Handles explicit text copies and pastes through the system clipboard.
//!
//! The clipboard opens lazily when a shortcut needs it. Tests use private
//! memory to avoid reading or overwriting the developer's real clipboard.
//! The caller chooses the target buffer or explorer item; this module handles
//! transferring text and applying the corresponding buffer operation.

use crate::editor::text::TextBuffer;

#[derive(Default)]
pub(super) struct Clipboard {
    #[cfg(not(test))]
    system: Option<arboard::Clipboard>,
    #[cfg(test)]
    text: Option<String>,
}

impl Clipboard {
    #[cfg(not(test))]
    fn system(&mut self) -> Result<&mut arboard::Clipboard, arboard::Error> {
        match &mut self.system {
            Some(clipboard) => Ok(clipboard),
            slot @ None => Ok(slot.insert(arboard::Clipboard::new()?)),
        }
    }

    pub(super) fn copy(&mut self, text: &str) -> Result<(), arboard::Error> {
        #[cfg(not(test))]
        {
            self.system()?.set_text(text)
        }
        #[cfg(test)]
        {
            self.text = Some(text.to_owned());
            Ok(())
        }
    }

    pub(super) fn read(&mut self) -> Result<String, arboard::Error> {
        #[cfg(not(test))]
        {
            self.system()?.get_text()
        }
        #[cfg(test)]
        {
            self.text.clone().ok_or(arboard::Error::ContentNotAvailable)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ClipboardAction {
    Copy,
    Cut,
    Paste,
}

impl ClipboardAction {
    /// Applies the action to an editable buffer with its paste policy.
    ///
    /// # Errors
    ///
    /// Returns the clipboard error without modifying the buffer if the
    /// clipboard could not be read or written.
    pub(super) fn apply(
        self,
        clipboard: &mut Clipboard,
        buffer: &mut TextBuffer,
        single_line: bool,
    ) -> Result<(), arboard::Error> {
        match self {
            Self::Copy | Self::Cut => {
                if let Some(text) = buffer.selected_text() {
                    clipboard.copy(text)?;
                    // Keep the source intact when the clipboard is unavailable.
                    if self == Self::Cut {
                        buffer.delete_selection();
                    }
                }
            }
            Self::Paste => {
                let text = clipboard.read()?;
                if single_line {
                    buffer.paste_single_line(&text);
                } else {
                    buffer.paste(&text);
                }
            }
        }
        Ok(())
    }
}
