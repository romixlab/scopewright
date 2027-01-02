//! A timeline's playback while it is not drawn: on a page not shown, or in a window minimized.

use super::{Ask, State, publish, take};
use crate::TimelinePanel;
use crate::drawn::{Drawn, Now};
use crate::play::Playback;
use crate::shown::Lanes;
use eventfull_timeline::active::TimelineId;
use eventfull_view::{PlayClock, SystemPlayClock, ViewState};
use std::sync::Arc;
use std::time::Duration;
use sw_across::Across;
use sw_api_types::ww_si::Millis;
use sw_commands::Commands;
use sw_linked_ui::linked;

/// Why the bar's transport is off while the demo loop's timeline is not drawn.
const DEMO_UNSEEN: &str = "the demo plays while the Timeline page shows";
/// How often a timeline that plays unseen moves on.
const UNSEEN_REPAINT: Millis<u64> = Millis::new(33);

/// What a timeline remembers between its frames for the window's bar.
pub(crate) struct Seen {
    /// Its name among the timelines, with the bar too: the same whichever project it draws.
    id: TimelineId,
    /// Whether its playhead moved at the last frame.
    plays: bool,
    /// Whether it was drawn since its logic last ran.
    drawn: bool,
    /// Whether no timeline of its session led at its last frame that drew nothing.
    unled: bool,
    /// The clock its playhead moves by, drawn or not.
    clock: Arc<dyn PlayClock>,
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            id: TimelineId::new(),
            plays: false,
            drawn: false,
            unled: false,
            clock: Arc::new(SystemPlayClock::default()),
        }
    }
}

/// The timeline of the app that started to play last, in whichever window.
#[derive(Default)]
struct Plays(Option<TimelineId>);

impl Seen {
    /// The clock its playhead moves by.
    pub(crate) fn clock(&self) -> Arc<dyn PlayClock> {
        Arc::clone(&self.clock)
    }

    /// Moves its playhead by `clock` from the next session drawn on.
    pub(crate) fn set_clock(&mut self, clock: Arc<dyn PlayClock>) {
        self.clock = clock;
    }

    /// Its name among the timelines.
    pub(crate) fn id(&self) -> TimelineId {
        self.id
    }

    /// Says it is drawn this frame.
    pub(crate) const fn draw(&mut self) {
        self.drawn = true;
        self.unled = false;
    }

    /// Goes on as `before`, a timeline that is gone: under its name, by its clock.
    pub(crate) fn go_on(&mut self, before: Self) {
        *self = Self { drawn: self.drawn, ..before };
    }

    /// Has `view`, which is not drawn, lead where no timeline of its session does, so that it goes where the shared view is
    /// moved. It waits a frame: one on screen takes the lead as it is drawn.
    fn lead_unseen(&mut self, ctx: &egui::Context, view: &mut ViewState) {
        let nobody = view.context().is_some_and(|context| context.lead().is_none());
        if nobody && self.unled {
            view.lead();
        } else if nobody {
            ctx.request_repaint();
        }
        self.unled = nobody && !self.unled;
    }

    /// Keeps play, and its sound, to one timeline of the app: `view`, this one's, pauses once another started after it.
    pub(crate) fn play_alone(&mut self, ctx: &egui::Context, view: &mut ViewState) {
        let across = Across::of(ctx);
        let mut plays = view.transport().playing().is_some();
        if plays && !self.plays {
            // the window of the one that played draws again and pauses it
            across.change(|Plays(last)| *last = Some(self.id));
            ctx.request_repaint();
        } else if plays && across.show(ctx, |Plays(last)| *last) != Some(self.id) {
            view.pause();
            plays = false;
        }
        self.plays = plays;
    }
}

impl Drawn {
    /// Does what `ask`, a click on the bar's transport, says.
    ///
    /// # Errors
    ///
    /// The window could not move.
    pub(crate) fn asked(&mut self, ask: Option<Ask>, now: Now) -> Result<(), String> {
        let Some(ask) = ask else { return Ok(()) };
        let run = self.run(now);
        super::apply(&mut self.view, ask, run)?;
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

    /// Brings the playhead up to the clock before anything acts on it: a window that shows it is ahead of the last tick,
    /// and neither a pause nor a lane whose sound starts may take it back.
    fn catch_up(&mut self, now: Now) -> Result<(), String> {
        let run = self.run(now);
        self.view.advance(&self.clock, run).map(drop).map_err(|e| e.to_string())
    }

    /// Moves playback on by a frame that draws nothing.
    fn unseen(&mut self, ctx: &egui::Context, (now, playback): (Now, &mut Playback)) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        self.drive(ctx, (now, playback))?;
        self.follow(now, playback)?;
        let run = self.run(now);
        if run.is_none() {
            self.view.pause();
        }
        self.view.advance(&self.clock, run).map_err(|e| e.to_string())?;
        if self.view.transport().playing().is_some() {
            ctx.request_repaint_after(Duration::from_millis(UNSEEN_REPAINT.get()));
        }
        Ok(())
    }
}

impl TimelinePanel {
    /// Plays on while the panel is not drawn, and tells the window's bar where its transport stands.
    pub(crate) fn play_unseen(&mut self, ctx: &egui::Context) {
        if core::mem::take(&mut self.seen.drawn) {
            return;
        }
        let Some(commands) = self.commands.clone() else { return };
        self.error = self.rebuild(ctx, &commands).err();
        let key = self.seen.id();
        let ask = take(ctx, key, self.drawn.as_ref().map(|drawn| (&commands, &drawn.view)), &mut self.scripts.asker);
        let now = self.now(&commands);
        if now.empty && self.start.transport().is_some() {
            publish(ctx, key, State::off(DEMO_UNSEEN));
            self.shown.step_back();
            return;
        }
        if let Some(error) = self.frame_unseen(ctx, &commands, (now, ask)).err() {
            self.error = Some(error);
        }
        if let Some(drawn) = &self.drawn {
            linked::wake_behind(ctx, drawn.view.clock().key());
            publish(ctx, key, State::of(&drawn.view, drawn.run(now), now.records));
            super::now::tell(ctx, key, (commands.focused(), &drawn.view, self.playback.played_without()));
        }
    }

    /// Does what `ask` says, moves playback on and goes where the shared view of `commands` is moved.
    fn frame_unseen(&mut self, ctx: &egui::Context, commands: &Commands, (now, ask): (Now, Option<Ask>)) -> Result<(), String> {
        let Some(drawn) = &mut self.drawn else { return Ok(()) };
        self.seen.lead_unseen(ctx, &mut drawn.view);
        drawn.catch_up(now)?;
        drawn.asked(ask, now)?;
        drawn.unseen(ctx, (now, &mut self.playback))?;
        self.seen.play_alone(ctx, &mut drawn.view);
        let stage = sw_script_track_ui::Stage { ctx, api: self.api.as_ref(), commands };
        if core::mem::take(&mut self.scripts.asker.is_put) {
            drawn.lead.hand();
        }
        drawn.lead.send(ctx, self.api.as_ref(), commands);
        let run = drawn.run(now);
        self.scripts.follow_play(stage, &mut drawn.view, run)?;
        self.places.keep(drawn, now.records);
        // nobody sees a glide: the window is where it ends
        let glide = drawn.view.glide_length();
        drawn.view.glide(glide).map_err(|e| e.to_string())?;
        let moving = drawn.view.transport().holds() || self.playback.plays();
        let unshared = self.cursor.frame(ctx, self.api.as_ref(), (commands, &mut *drawn, moving), Lanes::Unseen);
        let unshown = self.shown.frame(ctx, self.api.as_ref(), (commands, drawn, moving), Lanes::Unseen);
        unshared.or(unshown).map_or(Ok(()), Err)
    }
}
