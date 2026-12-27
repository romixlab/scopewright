//! Every lane of sound with its one player ([Playing]).

use super::Stage;
use super::edge::{AT_NEWEST, Course, Edge};
use eventfull_player::{AudioOut, NoVideo, Player, PlayerInput, PlayerSettings};
use eventfull_view::{PlayClock, ViewState};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_api_types::TrackId;
use sw_capture::{Tick, Ticks};
use sw_sound::{LaneSound, TimelineMix, Trouble};

/// How long the sign that the sound was turned down stays after it was.
const LIMITED_SHOWN: Ticks = Ticks(1_000_000_000);

/// The mix of the lanes with its player.
pub(super) struct Playing {
    player: Player,
    edge: Edge,
    mix: TimelineMix,
    /// The playhead as of the last frame, while it plays forward.
    heard_at: Option<Tick>,
}

impl Playing {
    /// A player of `mix` on `device`, silent without one; none for a mix without a lane.
    pub(super) fn new(
        mix: TimelineMix,
        device: Option<Arc<dyn AudioOut>>,
        wall: &Arc<dyn PlayClock>,
        stage: &Stage<'_>,
    ) -> Result<Option<Self>, String> {
        let Some(edge) = mix.reach().map(Edge::new) else { return Ok(None) };
        let repaint = stage.window.clone();
        let player = Player::new(PlayerInput::<NoVideo, _> {
            video: None,
            sound: Some(mix.sound()),
            out: device,
            wall: Arc::clone(wall),
            clock: stage.clock,
            extent: Some(edge.told()),
            settings: PlayerSettings::default(),
            repaint: Some(Arc::new(move || repaint.repaint())),
        })
        .map_err(|e| e.to_string())?;
        Ok(Some(Self { player, edge, mix, heard_at: None }))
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
        let course = forward
            .zip(view.cursor())
            .map(|(speed, at)| Course { at, times: speed.magnitude(), latency: self.player.latency() });
        self.edge.look(course);
        self.player.drive(view).map_err(|e| e.to_string())?;
        // backward the player gives no sound
        self.heard_at = view.cursor().filter(|_| forward.is_some() && self.plays());
        Ok(())
    }

    /// Leaves the tracks of `out` silent and lets the others sound, at once also where it plays.
    pub(super) fn leave_out(&mut self, out: &BTreeSet<TrackId>) {
        if self.mix.leave_out(out) && self.plays() {
            // drops what was read ahead with the tracks as they were
            let at = self.player.position();
            self.player.seek(at);
        }
    }

    /// Takes `lanes`, all of the project's now, for a play at `cursor`: a take that began meanwhile joins, a lane that
    /// is gone falls silent, and the others play on without a break. Gives them back where they start elsewhere than
    /// before: that takes a new player.
    pub(super) fn renew(&mut self, lanes: Vec<LaneSound>, cursor: Tick) -> Option<Vec<LaneSound>> {
        let heard = TimelineMix::heard_from(lanes, cursor, AT_NEWEST);
        let start = heard.iter().map(|lane| lane.span().start()).min();
        if start != Some(self.edge.extent().span.start()) {
            return Some(heard);
        }
        if self.mix.renew(heard)
            && let Some(reach) = self.mix.reach()
        {
            self.edge.renew(reach);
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

    /// Whether the sound at the playhead, or just before it, was turned down.
    pub(super) fn is_limited(&self) -> bool {
        self.heard_at.is_some_and(|at| self.mix.is_limited(at, LIMITED_SHOWN))
    }
}
