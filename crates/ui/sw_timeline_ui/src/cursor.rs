//! The timeline's cursor in the session's shared view (AI-5): where it rests is the view's playhead, which a panel or
//! an agent reads with `view.get`, as File, Import does to place a file at the cursor (FILE-13). While a file plays
//! or the view follows, the cursor moves every frame: it is sent once it rests.

use eventfull_time::Tick;
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_api_types::{CursorId, SessionTime};
use sw_panels::Api;
use ve_basics::calls::Calls;

/// What `view.set_cursor` answered: why it failed.
type Sent = Result<(), String>;

/// The cursor last sent to the view, and the calls on their way.
#[derive(Default)]
pub(crate) struct Shared {
    /// The cursor the view was last asked to hold; `None` before the first.
    sent: Option<Option<SessionTime>>,
    calls: Calls<Sent>,
}

impl Shared {
    /// Sends `cursor`, a tick of the session's clock, to the view through `api` when it moved and rests, `moving`
    /// false; why the last send failed, once.
    pub(crate) fn frame(&mut self, ctx: &egui::Context, api: Option<&Api>, (cursor, moving): (Option<Tick>, bool)) -> Option<String> {
        let failed = self.calls.poll(ctx).into_iter().find_map(Result::err);
        let at = cursor.map(|tick| SessionTime::new(Nanos::new(tick.0)));
        if moving || self.sent == Some(at) {
            return failed;
        }
        let Some(api) = api.cloned() else { return failed };
        let call = async move {
            let moved = api.view().set_cursor(&api.cx(), CursorId::Playhead, at).await;
            moved.map_err(|e| format!("the view did not take the cursor: {e}"))
        };
        // A call refused while others wait is tried again in the next frame.
        if self.calls.start(call).is_ok() {
            self.sent = Some(at);
        }
        failed
    }
}
