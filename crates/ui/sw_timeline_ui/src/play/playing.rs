//! Every lane of sound with its one player ([Playing]).

use super::edge::{AT_NEWEST, Course, Edge};
use super::{How, SoundOut, Stage};
use eventfull_player::{AudioOut, NoVideo, Player, PlayerInput, PlayerSettings, RenewalState};
use eventfull_view::{Speed, ViewState};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;
use sw_api_types::TrackId;
use sw_capture::{Tick, Ticks};
use sw_sound::{LaneSound, TimelineMix, Trouble};

/// How long the sign that the sound was turned down stays after it was.
const LIMITED_SHOWN: Ticks = Ticks(1_000_000_000);

/// How long play whose clock a test moves waits for the changed mix; against a hang only.
const RENEWED_WITHIN: Duration = Duration::from_secs(60);

/// The mix of the lanes with its player.
pub(super) struct Playing {
    player: Player,
    edge: Edge,
    mix: TimelineMix,
    /// The mix changed since the player last opened its sound.
    is_changed: bool,
    /// Whether play waits for every read ([SoundOut::waits]).
    waits: bool,
    /// The playhead as of the last frame, while it plays forward.
    heard_at: Option<Tick>,
}

impl Playing {
    /// A player of `mix` on `device`, silent without one, by the clock of `out`; none for a mix without a lane.
    pub(super) fn new(
        mix: TimelineMix,
        device: Option<Arc<dyn AudioOut>>,
        out: &SoundOut,
        stage: &Stage<'_>,
    ) -> Result<Option<Self>, String> {
        let Some(edge) = mix.reach().map(Edge::new) else { return Ok(None) };
        let repaint = stage.window.clone();
        let player = Player::new(PlayerInput::<NoVideo, _> {
            video: None,
            sound: Some(mix.sound()),
            out: device,
            wall: Arc::clone(&out.wall),
            clock: stage.clock,
            extent: Some(edge.told()),
            settings: PlayerSettings::default(),
            repaint: Some(Arc::new(move || repaint.repaint())),
        })
        .map_err(|e| e.to_string())?;
        Ok(Some(Self {
            player,
            edge,
            mix,
            is_changed: false,
            waits: out.waits(),
            heard_at: None,
        }))
    }

    pub(super) fn plays(&self) -> bool {
        self.player.speed().is_some()
    }

    /// Whether `cursor` stands within the lanes' span, its end left out: nothing plays from there.
    pub(super) fn holds(&self, cursor: Option<Tick>) -> bool {
        cursor.is_some_and(|c| self.edge.extent().span.contains(c))
    }

    /// Moves `view` on by the player, up to where the lanes reach now.
    pub(super) fn drive(&mut self, view: &mut ViewState) -> Result<(), String> {
        let forward = view.transport().playing().filter(|speed| !speed.is_reverse());
        // the player gives whole speeds alone, and the timeline asks it for no other
        let times = forward.and_then(Speed::whole).map(i8::unsigned_abs);
        let course = times.zip(view.cursor()).map(|(times, at)| Course { at, times, latency: self.player.latency() });
        self.edge.look(course);
        self.hear_changes()?;
        self.player.drive(view).map_err(|e| e.to_string())?;
        // backward the player gives no sound
        self.heard_at = view.cursor().filter(|_| forward.is_some() && self.plays());
        Ok(())
    }

    /// Lets the player open the mix anew where it changed: what it read ahead holds the tracks as they were. That plays on
    /// until the changed mix is read and takes over, so there is no gap; one that comes too late says so ([How::Late]).
    fn hear_changes(&mut self) -> Result<(), String> {
        if !core::mem::take(&mut self.is_changed) {
            return Ok(());
        }
        // at rest and backward no sound plays, and the next play reads the mix as it is then
        self.player.renew_sound();
        if self.waits && !self.player.wait_renewed(RENEWED_WITHIN) {
            return Err(format!("the changed sound was not read in {} s", RENEWED_WITHIN.as_secs()));
        }
        Ok(())
    }

    /// Leaves the tracks of `out` silent and lets the others sound from the next [Self::drive] on, also where it plays.
    pub(super) fn leave_out(&mut self, out: &BTreeSet<TrackId>) {
        self.is_changed |= self.mix.leave_out(out);
    }

    /// Takes `lanes`, all of the project's now, for a play at `cursor`: a take that began meanwhile joins, a lane that
    /// is gone falls silent, and the others play on without a break, all from the next [Self::drive] on. Gives
    /// them back where they start elsewhere than before: that takes a new player.
    pub(super) fn renew(&mut self, lanes: Vec<LaneSound>, cursor: Tick) -> Option<Vec<LaneSound>> {
        let heard = TimelineMix::heard_from(lanes, cursor, AT_NEWEST);
        let start = heard.iter().map(|lane| lane.span().start()).min();
        if start != Some(self.edge.extent().span.start()) {
            return Some(heard);
        }
        if self.mix.renew(heard) {
            // also the start of a take that began within what the player had read ahead
            self.is_changed = true;
            if let Some(reach) = self.mix.reach() {
                self.edge.renew(reach);
            }
        }
        None
    }

    /// Where the lanes end for a play that goes on at `cursor`, `reverse` or not, once it played out: the player pauses
    /// at the last tick before their end. Forward, a take that still records does not play out.
    pub(super) fn played_out(&self, cursor: Tick, reverse: bool) -> Option<Tick> {
        let extent = self.edge.extent();
        let (start, end) = (extent.span.start(), extent.span.end());
        if reverse {
            (cursor <= start).then_some(start)
        } else {
            (!extent.live && cursor.0.saturating_add(1) >= end.0).then_some(end)
        }
    }

    /// The tracks heard at the playhead.
    pub(super) fn sounding(&self) -> BTreeSet<TrackId> {
        self.heard_at.map(|at| self.mix.sounding(at)).unwrap_or_default()
    }

    /// The tracks that should be heard now and are not, each with why.
    pub(super) fn troubles(&self) -> BTreeMap<TrackId, Trouble> {
        self.heard_at.map(|_| self.mix.troubles()).unwrap_or_default()
    }

    /// How the tracks at the playhead are heard.
    pub(super) fn how(&self) -> How {
        match self.heard_at {
            Some(_) if self.player.renewal() == Some(RenewalState::Late) => How::Late,
            Some(at) if self.mix.is_limited(at, LIMITED_SHOWN) => How::Limited,
            _ => How::Plain,
        }
    }
}

#[cfg(test)]
mod tests;
