//! The echo area (design §12).

use std::time::Instant;

/// Faces over byte ranges of a string.
pub type Faces = Vec<(std::ops::Range<usize>, &'static str)>;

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
    /// Errors after the input use the prompt face.
    pub minibuffer_error: bool,
    /// Whether `minibuffer_message` was shown with `sit-for` (gone before
    /// idle), rather than an idle timer.
    pub minibuffer_sit_for: bool,
    /// Set when a message was posted while a key sequence was being read,
    /// so reading the rest of it doesn't clear the message.
    pub posted_during_read: bool,
    /// A message shown for a while over the current one
    /// (`with-temp-message`), then removed.
    pub temp_message: Option<(String, std::time::Instant)>,
    /// Faces for parts of `message`, as byte ranges, while the message is
    /// still the given text (isearch's prompt).
    pub message_faces: Option<(String, Faces)>,
}

impl Echo {
    pub fn clear(&mut self) {
        self.message = None;
        self.keystrokes = None;
        self.temp_message = None;
    }
}
