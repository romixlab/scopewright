//! The messages of the calls that wait for the person: each a warning until its call is over, then how it ended, until the
//! person clears it.

use std::collections::{HashMap, VecDeque};
use sw_actors_ui::News;
use sw_api::sw_api_types::ApprovalId;
use ve_dash::{Message, MessageHandle, Messages};
use ve_theme::Tone;

/// Most messages of ended calls that can still be cleared; the history itself keeps no more.
const ENDED_MAX: usize = 256;

/// The messages of the calls.
#[derive(Default)]
pub(super) struct Asked {
    /// Of those that still wait.
    waits: HashMap<ApprovalId, MessageHandle>,
    /// Of those that are over, oldest first.
    ended: VecDeque<(ApprovalId, MessageHandle)>,
}

impl Asked {
    /// Follows `news` in `messages`: a warning with Answer for a call that starts to wait, which turns neutral once
    /// the call is over, with Clear in place of Answer.
    pub(super) fn follow(&mut self, messages: &Messages, news: impl IntoIterator<Item = News>) {
        for news in news {
            match news {
                News::Waits { call, text } => {
                    let waits = Message::new(Tone::Warn, text).action("Answer", crate::edit::answer_id(call));
                    self.waits.insert(call, messages.push(waits.lasting()));
                }
                News::Ended { call, text } => {
                    if let Some(message) = self.waits.remove(&call) {
                        message.change(Message::new(Tone::Neutral, text).action("Clear", crate::edit::clear_id(call)));
                        if self.ended.len() >= ENDED_MAX {
                            self.ended.pop_front();
                        }
                        self.ended.push_back((call, message));
                    }
                }
            }
        }
    }

    /// Takes the message of the ended `call` out of the history, so the bar shows the one before it.
    pub(super) fn clear(&mut self, call: ApprovalId) {
        let place = self.ended.iter().position(|(ended, _)| *ended == call);
        if let Some((_, message)) = place.and_then(|place| self.ended.remove(place)) {
            message.withdraw();
        }
    }
}
