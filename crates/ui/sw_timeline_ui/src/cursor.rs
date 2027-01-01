//! The timeline's cursor in the session's shared view (AI-5): where it rests is the view's playhead, which a panel or
//! an agent reads with `view.get`, as File, Import does to place a file at the cursor (FILE-13). While a file plays
//! or the view follows, the cursor moves every frame: it is sent once it rests. The other way, a link followed to a
//! moment moves it ([crate::shown]), and so does the agent or program that the person follows, and a panel where the person
//! clicks on a moment, such as the largest error of a robot's joint.

use crate::drawn::Drawn;
use crate::shown::{Lanes, held};
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_api_types::{CursorId, SessionTime};
use sw_capture::Tick;
use sw_commands::{Commands, PlayheadPut};
use sw_panels::{Api, Failed, Started};

/// The cursor last sent to the view, and the calls on their way.
#[derive(Default)]
pub(crate) struct Shared {
    /// The cursor the view was last asked to hold; `None` before the first.
    sent: Option<Option<SessionTime>>,
    calls: Started<()>,
}

impl Shared {
    /// Puts the cursor of `drawn`, whose `lanes` are on screen or not, where whoever the person follows put it in the session
    /// `commands` show. Else sends it, on the session's clock, through `api` when it moved and rests, `moving` false. Why
    /// either failed, once. Of a project's timelines the active one does both.
    pub(crate) fn frame(
        &mut self,
        ctx: &egui::Context,
        api: Option<&Api>,
        (commands, drawn, moving): (&Commands, &mut Drawn, bool),
        lanes: Lanes,
    ) -> Option<String> {
        let failed = self.calls.poll().into_iter().find_map(Result::err);
        let failed = failed.map(|failure| format!("the view did not take the cursor: {failure}"));
        if !self.calls.is_empty() {
            ctx.request_repaint();
        }
        if !drawn.view.leads() {
            // another timeline's cursor is the session's now: this one's is sent anew once it leads again
            self.sent = None;
            return failed;
        }
        let failed = failed.or(self.go(ctx, (commands, drawn), lanes).err());
        let at = drawn.view.cursor().map(|tick| SessionTime::new(Nanos::new(tick.0)));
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

    /// Where the view has the playhead, once it is not where this timeline put it: a panel of the person's moved it.
    fn put_elsewhere(&self, commands: &Commands) -> Option<Option<SessionTime>> {
        let sent = self.sent.filter(|_| self.calls.is_empty())?;
        Some(commands.playhead()).filter(|now| *now != sent)
    }

    /// Goes where whoever the person follows, or a panel of theirs, put the playhead. While the person holds the lanes, that is dropped.
    fn go(&mut self, ctx: &egui::Context, (commands, drawn): (&Commands, &mut Drawn), lanes: Lanes) -> Result<(), String> {
        let Some(at) = commands.take_playhead().map(|PlayheadPut(at)| at).or_else(|| self.put_elsewhere(commands)) else {
            return Ok(());
        };
        if lanes == Lanes::Drawn && held(ctx, drawn.lanes_area) {
            // the view holds the place dropped: it is told where the cursor is
            self.sent = None;
            return Ok(());
        }
        ctx.request_repaint();
        // the view holds it already
        self.sent = Some(at);
        match at {
            Some(at) => {
                let went = drawn.view.rewind(Tick(at.raw()));
                went.map_err(|error| format!("the timeline did not go to the playhead: {error}"))
            }
            None => {
                drawn.view.set_cursor(None);
                Ok(())
            }
        }
    }
}
