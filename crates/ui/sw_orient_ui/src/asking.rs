//! A question to the session on its way, and its last answer (TL-386).

use sw_panels::Failed;
use ve_basics::calls::im_promise::Promise;

/// One question at a time.
pub(crate) struct Asking<T: Send + 'static> {
    sent: Option<Promise<T, Failed>>,
    answer: Option<Result<T, String>>,
}

impl<T: Send + 'static> Default for Asking<T> {
    fn default() -> Self {
        Self { sent: None, answer: None }
    }
}

impl<T: Send + 'static> Asking<T> {
    /// Waits for the answer of `sent`, and forgets the last one.
    pub(crate) fn ask(&mut self, sent: Promise<T, Failed>) {
        *self = Self { sent: Some(sent), answer: None };
    }

    /// Whether the answer is still to come.
    pub(crate) const fn is_waiting(&self) -> bool {
        self.sent.is_some()
    }

    /// The last answer, or why there is none.
    pub(crate) fn answer(&self) -> Option<Result<&T, &str>> {
        self.answer.as_ref().map(|answer| answer.as_ref().map_err(String::as_str))
    }

    /// Takes the answer once it is there. Called each frame.
    pub(crate) fn follow(&mut self, ctx: &egui::Context) {
        let Some(sent) = &mut self.sent else { return };
        if sent.is_waiting() {
            ctx.request_repaint();
            return;
        }
        let answer = sent.take();
        self.sent = None;
        self.answer = answer.map(|answer| answer.map_err(|why| why.to_string()));
    }
}
