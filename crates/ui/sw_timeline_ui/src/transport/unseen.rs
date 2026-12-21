//! A timeline's playback while it is not drawn: on a page not shown, or in a window minimized.

use super::{Ask, Key, State, publish, take};
use crate::TimelinePanel;
use crate::drawn::{Drawn, Now};
use crate::play::Playback;
use eventfull_view::{PlayClock, SystemPlayClock};
use std::sync::Arc;
use std::time::Duration;
use sw_api_types::ww_si::Millis;
use sw_capture::Tick;
use ve_widget::context::Context;

/// Why the bar's transport is off while the demo loop's timeline is not drawn.
const DEMO_UNSEEN: &str = "the demo plays while the Timeline page shows";
/// How often a timeline that plays unseen moves on.
const UNSEEN_REPAINT: Millis<u64> = Millis::new(33);

/// What a timeline remembers between its frames for the window's bar.
pub(crate) struct Seen {
    /// Its name with the bar, from its first frame on.
    key: Option<Key>,
    /// Whether it was drawn since its logic last ran.
    drawn: bool,
    /// The clock its playhead moves by, drawn or not.
    clock: Arc<dyn PlayClock>,
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            key: None,
            drawn: false,
            clock: Arc::new(SystemPlayClock::default()),
        }
    }
}

impl Seen {
    /// The clock its playhead moves by.
    pub(crate) fn clock(&self) -> Arc<dyn PlayClock> {
        Arc::clone(&self.clock)
    }

    /// Moves its playhead by `clock` from the next session drawn on.
    pub(crate) fn set_clock(&mut self, clock: Arc<dyn PlayClock>) {
        self.clock = clock;
    }

    /// Its name with the bar of `ctx`.
    fn key(&mut self, ctx: &egui::Context) -> Key {
        *self.key.get_or_insert_with(|| Key::new(ctx))
    }

    /// Says it is drawn this frame; its name with the bar.
    pub(crate) fn draw(&mut self, ctx: &egui::Context) -> Key {
        self.drawn = true;
        self.key(ctx)
    }
}

impl Drawn {
    /// Does what `ask`, a click on the bar's transport, says; `lane` is where the lane that plays starts.
    ///
    /// # Errors
    ///
    /// The window could not move.
    pub(crate) fn asked(&mut self, ask: Option<Ask>, (now, lane): (Now, Option<Tick>)) -> Result<(), String> {
        let Some(ask) = ask else { return Ok(()) };
        let run = self.run(now);
        super::apply(&mut self.view, ask, (run, lane))?;
        self.hold(now)
    }

    /// Settles who holds the window while the session records. Asked right after a Stop too: the player moves the
    /// playhead to a whole sample at its next frame, off the place Stop put it.
    ///
    /// # Errors
    ///
    /// The window could not move.
    pub(crate) fn hold(&mut self, now: Now) -> Result<(), String> {
        self.replay = self.replay.next(&mut self.view, now.records)?;
        Ok(())
    }

    /// Moves playback on by a frame that draws nothing.
    fn unseen(&mut self, ctx: &egui::Context, (now, playback): (Now, &mut Playback)) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        self.drive(ctx, playback)?;
        self.follow(now, playback)?;
        let run = self.run(now);
        if run.is_none() {
            self.view.transport_mut().pause();
        }
        self.view.advance(&*self.clock, run).map_err(|e| e.to_string())?;
        if self.view.transport().playing().is_some() {
            ctx.request_repaint_after(Duration::from_millis(UNSEEN_REPAINT.get()));
        }
        Ok(())
    }
}

impl TimelinePanel {
    /// Plays on while the panel is not drawn, and tells the window's bar where its transport stands.
    pub(crate) fn play_unseen(&mut self, ctx: &egui::Context, cx: &Context) {
        if core::mem::take(&mut self.seen.drawn) {
            return;
        }
        let Some(commands) = self.commands.clone() else { return };
        let key = self.seen.key(ctx);
        let ask = take(ctx, key);
        self.error = self.rebuild(ctx, cx, &commands).err();
        let now = self.now(&commands);
        if now.demo && now.empty {
            publish(ctx, key, State::off(DEMO_UNSEEN));
            return;
        }
        if let Some(error) = self.frame_unseen(ctx, (now, ask)).err() {
            self.error = Some(error);
        }
        if let Some(drawn) = &self.drawn {
            publish(ctx, key, State::of(&drawn.view, drawn.run(now)));
        }
    }

    /// Does what `ask` says and moves playback on.
    fn frame_unseen(&mut self, ctx: &egui::Context, (now, ask): (Now, Option<Ask>)) -> Result<(), String> {
        let Some(drawn) = &mut self.drawn else { return Ok(()) };
        drawn.asked(ask, (now, self.playback.lane_start()))?;
        drawn.unseen(ctx, (now, &mut self.playback))?;
        let rests = (drawn.view.cursor(), drawn.view.transport().playing().is_some() || self.playback.plays());
        self.cursor.frame(ctx, self.api.as_ref(), rests).map_or(Ok(()), Err)
    }
}
