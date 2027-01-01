//! The notices of a window's panels as messages of its bottom bar, and the end of those that a later success settles.

use super::Window;
use sw_api::sw_api_types::SessionId;
use sw_session_ui::Notice;
use ve_dash::{Message, MessageHandle};
use ve_theme::Tone;

/// Most sessions whose failed save is followed; the message of the oldest stays as it is.
const FOLLOWED_MAX: usize = 64;

/// A message that a save failed.
struct FailedSave {
    of: SessionId,
    text: String,
    message: MessageHandle,
}

/// The messages of the saves that failed, oldest first, until a later save of the session works.
#[derive(Default)]
pub(super) struct FailedSaves(Vec<FailedSave>);

impl FailedSaves {
    /// Follows `failed`, which takes the place of the message before it about the same session.
    fn follow(&mut self, failed: FailedSave) {
        if let Some(at) = self.0.iter().position(|before| before.of == failed.of) {
            self.0.remove(at).message.withdraw();
        }
        if self.0.len() >= FOLLOWED_MAX {
            self.0.remove(0);
        }
        self.0.push(failed);
    }

    /// Ends the message about `session`, which was saved: it turns neutral and offers nothing any more.
    fn end(&mut self, session: SessionId) {
        if let Some(at) = self.0.iter().position(|failed| failed.of == session) {
            let FailedSave { text, message, .. } = self.0.remove(at);
            message.change(Message::new(Tone::Neutral, format!("{text}. A later save worked")));
        }
    }
}

impl Window {
    /// Shows `notices` in the window's messages.
    pub(crate) fn tell(&mut self, notices: impl IntoIterator<Item = Notice>) {
        for Notice { tone, text, offer, unsaved } in notices {
            let message = Message::new(tone, text.clone());
            let message = match offer {
                Some((label, id)) => message.action(label, id),
                None => message,
            };
            let message = self.shell.messages().push(message);
            if let Some(of) = unsaved {
                self.failed_saves.follow(FailedSave { of, text, message });
            }
        }
    }

    /// Whether the device the hub lists under `key` is connected, as last read.
    pub(crate) fn has_device(&self, key: &str) -> bool {
        self.starts.is_connected(key)
    }

    /// Ends the messages of failed saves whose session was saved since.
    pub(super) fn end_failed_saves(&mut self) {
        for session in self.keeper.take_saved().into_iter().chain(self.projects.take_saved()) {
            self.failed_saves.end(session);
        }
    }
}
