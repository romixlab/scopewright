//! The messages of the calls that wait for the person: each a warning until its call is over, then how it ended.

use std::collections::HashMap;
use sw_actors_ui::News;
use sw_api::sw_api_types::ApprovalId;
use ve_dash::{Message, MessageHandle, Messages};
use ve_theme::Tone;

/// The messages of the calls that still wait.
#[derive(Default)]
pub(super) struct Asked(HashMap<ApprovalId, MessageHandle>);

impl Asked {
    /// Follows `news` in `messages`: a warning with Answer for a call that starts to wait, which turns neutral and
    /// loses its action once the call is over.
    pub(super) fn follow(&mut self, messages: &Messages, news: impl IntoIterator<Item = News>) {
        for news in news {
            match news {
                News::Waits { call, text } => {
                    let waits = Message::new(Tone::Warn, text).action("Answer", crate::edit::answer_id(call));
                    self.0.insert(call, messages.push(waits.lasting()));
                }
                News::Ended { call, text } => {
                    if let Some(message) = self.0.remove(&call) {
                        message.change(Message::new(Tone::Neutral, text));
                    }
                }
            }
        }
    }
}
