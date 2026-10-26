//! The echo area (design §12).

use std::time::Instant;

/// What the bottom line shows when the minibuffer isn't being edited.
#[derive(Clone, Debug, Default)]
pub struct Echo {
    /// The current message, shown until the next key.
    pub message: Option<String>,
    /// Keys of an unfinished command being echoed (`C-x-`), after
    /// `echo-keystrokes` seconds.
    pub keystrokes: Option<String>,
    /// A message shown in brackets after the minibuffer's contents
    /// (`minibuffer-message`), until the deadline or the next key.
    pub minibuffer_message: Option<(String, Option<Instant>)>,
    /// Set when a message was posted while a key sequence was being read,
    /// so reading the rest of it doesn't clear the message.
    pub posted_during_read: bool,
    /// A message shown for a while over the current one
    /// (`with-temp-message`), then removed.
    pub temp_message: Option<(String, std::time::Instant)>,
}

impl Echo {
    pub fn clear(&mut self) {
        self.message = None;
        self.keystrokes = None;
        self.temp_message = None;
    }
}
