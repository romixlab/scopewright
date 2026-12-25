//! The timeline's cursor in the session's shared view (AI-5): where it rests is the view's playhead, which a panel or
//! an agent reads with `view.get`, as File, Import does to place a file at the cursor (FILE-13). While a file plays
//! or the view follows, the cursor moves every frame: it is sent once it rests. The other way, a link followed to a
//! moment moves it ([crate::shown]).

use eventfull_view::ViewState;
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_api_types::{CursorId, SessionTime};
use sw_panels::{Api, Failed, Started};

/// The cursor last sent to the view, and the calls on their way.
#[derive(Default)]
pub(crate) struct Shared {
    /// The cursor the view was last asked to hold; `None` before the first.
    sent: Option<Option<SessionTime>>,
    calls: Started<()>,
}

impl Shared {
    /// Sends the cursor of `view`, on the session's clock, through `api` when it moved and rests, `moving` false; why
    /// the last send failed, once. Of a project's timelines the active one sends its own.
    pub(crate) fn frame(&mut self, ctx: &egui::Context, api: Option<&Api>, (view, moving): (&ViewState, bool)) -> Option<String> {
        let failed = self.calls.poll().into_iter().find_map(Result::err);
        let failed = failed.map(|failure| format!("the view did not take the cursor: {failure}"));
        if !self.calls.is_empty() {
            ctx.request_repaint();
        }
        if !view.leads() {
            // another timeline's cursor is the session's now: this one's is sent anew once it leads again
            self.sent = None;
            return failed;
        }
        let at = view.cursor().map(|tick| SessionTime::new(Nanos::new(tick.0)));
        if moving || self.sent == Some(at) {
            return failed;
        }
        let Some(api) = api else { return failed };
        let call = |caller: sw_api::Caller| async move {
            caller.view().set_cursor(&caller.cx(), CursorId::Playhead, at).await.map_err(Failed::from)
        };
        // A call refused while others wait is tried again in the next frame.
        if self.calls.start(|| sw_panels::spawn(api, "timeline.cursor", call)).is_ok() {
            self.sent = Some(at);
        }
        failed
    }
}
