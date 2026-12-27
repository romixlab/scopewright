//! Playback of opened sound files (FILE-2): Space with the cursor on a lane of files' sound plays the lane through
//! eventfull's player, which owns the view's time while it plays: from the cursor, silence over a gap between two
//! files, on into the next (FILE-7). At the lane's end, and backward at its start, the view's own clock takes over at
//! the same tick. The player stays while the cursor stands within the lane; a cursor put elsewhere
//! lets it go, and the view replays the session on its own again. The sound device opens on a
//! thread of its own, as it may take seconds, once a lane is ahead; the cursor waits for it.
//!
//! A take that still records plays too: play waits at its newest sample and goes on a short way behind it ([edge],
//! TL-376), and the recording never waits for it. The tracks of a recording whose channels have a track each play
//! together (FILE-19).

mod edge;

use edge::{AT_NEWEST, Course, Edge};
use eventfull_audio_out::{CpalOut, OutputSettings};
use eventfull_player::{AudioOut, NoVideo, Player, PlayerInput, PlayerSettings};
use eventfull_time::ClockKey;
use eventfull_view::{PlayClock, PlaySource, Speed, SystemPlayClock, ViewState};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use sw_api_types::TrackId;
use sw_capture::{Captures, Tick, TickSpan, Ticks};
use sw_session_host::{Tasks as _, Threads};
use sw_sound::{LaneSound, Mix, SoundError};

/// How often play looks again whether a take of sound records, on the session's time.
const LOOK_AGAIN: Ticks = Ticks(500_000_000);

/// Where the panel's sound goes, and the wall clock its player runs on while no sound plays.
pub(crate) struct SoundOut {
    /// The device a test or the host gave; none for the system's default, opened at each player's start until one
    /// opens.
    given: Option<Arc<dyn AudioOut>>,
    /// The default device, once opened.
    opened: Option<Arc<dyn AudioOut>>,
    /// The default device being opened on its thread.
    opening: Option<Receiver<Result<CpalOut, String>>>,
    wall: Arc<dyn PlayClock>,
    /// Why the last player plays without sound.
    fault: Option<String>,
}

impl Default for SoundOut {
    fn default() -> Self {
        Self {
            given: None,
            opened: None,
            opening: None,
            wall: Arc::new(SystemPlayClock::default()),
            fault: None,
        }
    }
}

impl SoundOut {
    /// Sound to `device`, the wall clock `wall`.
    pub(crate) fn new(device: Arc<dyn AudioOut>, wall: Arc<dyn PlayClock>) -> Self {
        Self {
            given: Some(device),
            opened: None,
            opening: None,
            wall,
            fault: None,
        }
    }

    /// Why the last player plays without sound: the sound device did not open.
    pub(crate) fn fault(&self) -> Option<&str> {
        self.fault.as_deref()
    }

    /// The device to play on: the one given, else the default once open. The default starts opening on a thread
    /// at the first call, and again after it failed; `ctx` repaints when it is done.
    fn device(&mut self, ctx: &egui::Context) -> Device {
        if let Some(device) = self.given.as_ref().or(self.opened.as_ref()) {
            return Device::Ready(Some(Arc::clone(device)));
        }
        let Some(opening) = &self.opening else {
            return match open_default(ctx) {
                Ok(opening) => {
                    self.opening = Some(opening);
                    Device::Opening
                }
                Err(e) => {
                    self.fault = Some(format!("no sound device: its opener did not start: {e}"));
                    Device::Ready(None)
                }
            };
        };
        let opened = match opening.try_recv() {
            Err(TryRecvError::Empty) => return Device::Opening,
            Ok(opened) => opened,
            Err(TryRecvError::Disconnected) => Err("its thread ended".to_owned()),
        };
        self.opening = None;
        match opened {
            Ok(device) => {
                self.fault = None;
                let device: Arc<dyn AudioOut> = Arc::new(device);
                self.opened = Some(Arc::clone(&device));
                Device::Ready(Some(device))
            }
            Err(e) => {
                self.fault = Some(format!("no sound device: {e}"));
                Device::Ready(None)
            }
        }
    }
}

/// Where a player's sound would go.
enum Device {
    /// To this device; none plays without sound.
    Ready(Option<Arc<dyn AudioOut>>),
    /// The default device is still opening.
    Opening,
}

/// Opens the system's default sound device on a thread of the session's [Threads]; the answer comes on the
/// receiver, and `ctx` repaints.
///
/// # Errors
///
/// When the thread does not start.
fn open_default(ctx: &egui::Context) -> std::io::Result<Receiver<Result<CpalOut, String>>> {
    let (answer, opened) = sync_channel(1);
    let repaint = ctx.clone();
    let open = async move {
        let device = CpalOut::open_default(OutputSettings::default()).map_err(|e| e.to_string());
        // The panel may be gone; then nobody waits.
        answer.send(device).ok();
        repaint.request_repaint();
    };
    Threads.spawn("sound-open", Box::pin(open))?;
    Ok(opened)
}

/// A lane's sound with its player.
pub(crate) struct Playing {
    player: Player,
    edge: Edge,
    /// Which of the lane's tracks are heard.
    mix: Mix,
    /// The lane's first track.
    track: TrackId,
}

impl Playing {
    fn new(sound: LaneSound, device: Option<Arc<dyn AudioOut>>, wall: &Arc<dyn PlayClock>, stage: &Stage<'_>) -> Result<Self, String> {
        let (edge, mix, track) = (Edge::new(sound.reach().clone()), sound.mix(), sound.track());
        let repaint = stage.window.clone();
        let player = Player::new(PlayerInput::<NoVideo, _> {
            video: None,
            sound: Some(sound),
            out: device,
            wall: Arc::clone(wall),
            clock: stage.clock,
            extent: Some(edge.told()),
            settings: PlayerSettings::default(),
            repaint: Some(Arc::new(move || repaint.repaint())),
        })
        .map_err(|e| e.to_string())?;
        Ok(Self { player, edge, mix, track })
    }

    fn plays(&self) -> bool {
        self.player.speed().is_some()
    }

    /// Whether `cursor` stands within the lane, its end left out: nothing of it plays from there.
    fn holds(&self, cursor: Option<Tick>) -> bool {
        cursor.is_some_and(|c| self.edge.extent().span.contains(c))
    }

    /// Moves `view` on by the player, up to where the lane reaches now.
    fn drive(&mut self, view: &mut ViewState) -> Result<(), String> {
        let forward = view.transport().playing().filter(|speed| !speed.is_reverse());
        let course = forward
            .zip(view.cursor())
            .map(|(speed, at)| Course { at, times: speed.magnitude(), latency: self.player.latency() });
        self.edge.look(course);
        self.player.drive(view).map_err(|e| e.to_string())
    }

    /// Leaves the tracks of `out` silent and lets the others sound, at once also where it plays.
    fn leave_out(&mut self, out: &BTreeSet<TrackId>) {
        if self.mix.leave_out(out) && self.plays() {
            // drops what was read ahead with the tracks as they were
            let at = self.player.position();
            self.player.seek(at);
        }
    }

    /// Where the lane ends for a play that goes on at `cursor`, `reverse` or not, once it played out: the player pauses
    /// at the last tick before its end. Forward, a lane whose take still records does not play out.
    fn played_out(&self, cursor: Tick, reverse: bool) -> Option<Tick> {
        let extent = self.edge.extent();
        let (start, end) = (extent.span.start(), extent.span.end());
        if reverse {
            (cursor <= start).then_some(start)
        } else {
            (!extent.live && cursor.0.saturating_add(1) >= end.0).then_some(end)
        }
    }
}

/// What a frame of playback works with.
pub(crate) struct Stage<'a> {
    pub captures: &'a Captures,
    pub clock: ClockKey,
    /// The window the timeline is in, which a player wakes also after the timeline moved.
    pub window: &'a sw_panels::Home,
    pub ctx: &'a egui::Context,
    /// The run shown: play pauses at its end.
    pub run: Option<TickSpan>,
    /// The session's time.
    pub now: Tick,
    /// Whether the session records.
    pub records: bool,
}

/// The panel's playback: where sound goes and the player of the lane played last.
#[derive(Default)]
pub(crate) struct Playback {
    pub out: SoundOut,
    playing: Option<Playing>,
    /// The view was asked to play at the last frame: a lane is looked for only when play starts.
    asked: bool,
    /// The lane's sound to play once the sound device has opened.
    waiting: Option<LaneSound>,
    /// The next lane's sound ahead of a cursor that plays where no lane stands.
    ahead: Option<LaneSound>,
    /// The tracks left silent.
    left_out: BTreeSet<TrackId>,
    /// When play last looked whether a take of sound records, and whether one did.
    looked: Option<(Tick, bool)>,
}

impl Playback {
    /// Whether a lane's player plays.
    pub(crate) fn plays(&self) -> bool {
        self.playing.as_ref().is_some_and(Playing::plays)
    }

    /// The first track of the lane that sounds; `None` while none does or it is silenced.
    pub(crate) fn heard(&self) -> Option<TrackId> {
        let playing = self.playing.as_ref().filter(|playing| playing.plays())?;
        (!self.left_out.contains(&playing.track)).then_some(playing.track)
    }

    /// Why sound files play without sound: the sound device did not open.
    pub(crate) fn fault(&self) -> Option<&str> {
        self.out.fault()
    }

    /// Leaves the sound of `tracks` out from the next frame on, and lets every other track sound.
    pub(crate) fn leave_out(&mut self, tracks: BTreeSet<TrackId>) {
        self.left_out = tracks;
    }

    /// Whether sound plays while a sound card's take records, which may hear it.
    pub(crate) fn heard_by_a_card(&self) -> bool {
        self.plays() && self.looked.is_some_and(|(_, records)| records)
    }

    /// Lets the player go: its store was put away.
    pub(crate) fn stop(&mut self) {
        self.playing = None;
        self.waiting = None;
        self.ahead = None;
        self.asked = false;
        self.looked = None;
    }

    /// Drives the lane's player over `view` for this frame: lets it go when the cursor left the lane, set here or in
    /// a linked view, and starts one when the view was asked to play with the cursor on a lane of files' sound, or
    /// plays into one, once the sound device is open.
    pub(crate) fn drive(&mut self, view: &mut ViewState, stage: &Stage<'_>) -> Result<(), String> {
        // A cursor put in a linked view, such as another timeline, counts before the player reads it.
        view.sync();
        self.let_go(view, stage.run);
        self.began(view, stage).map_err(|e| e.to_string())?;
        self.enter(view, stage).map_err(|e| e.to_string())?;
        self.look_again(view, stage).map_err(|e| e.to_string())?;
        self.start(view, stage)?;
        if let Some(playing) = &mut self.playing {
            playing.leave_out(&self.left_out);
        }
        self.play(view, stage)
    }

    /// Moves `view` on by the lane's player, and over the lane's end by the view's own clock.
    fn play(&mut self, view: &mut ViewState, stage: &Stage<'_>) -> Result<(), String> {
        let Some(p) = &mut self.playing else { return Ok(()) };
        let (before, until) = (*view.transport(), view.play_until());
        p.drive(view)?;
        let paused = before.playing().filter(|_| view.transport().playing().is_none());
        let Some((speed, at)) = paused.zip(view.cursor()) else {
            return Ok(());
        };
        let reverse = speed.is_reverse();
        let Some(end) = p.played_out(at, reverse) else { return Ok(()) };
        let track = p.track;
        self.playing = None;
        view.transport_mut().set_source(PlaySource::Own);
        view.drive(end).map_err(|e| e.to_string())?;
        // the recorded stretch or the run may end where the lane does
        // a stretch that recorded as play aimed for its end has none yet: it ended with the lane's take
        let stops = |stop: Tick| {
            if reverse {
                stop >= end
            } else {
                stop <= end || stop == Tick(i64::MAX)
            }
        };
        let run = stage.run.map(|run| if reverse { run.start() } else { run.end() });
        if until.is_some_and(stops) || run.is_none_or(stops) {
            return Ok(());
        }
        *view.transport_mut() = before;
        view.transport_mut().set_source(PlaySource::Own);
        self.look_past(stage, (track, end), reverse).map_err(|e| e.to_string())
    }

    /// Finds what plays after the lane of `track` that ended at `end`: the same lane again where another take went onto it
    /// while it played, else the next one, `reverse` or not.
    fn look_past(&mut self, stage: &Stage<'_>, (track, end): (TrackId, Tick), reverse: bool) -> Result<(), SoundError> {
        let further = if reverse { None } else { LaneSound::at(stage.captures, end)? };
        self.waiting = further.filter(|lane| lane.track() == track);
        if self.waiting.is_some() {
            return Ok(());
        }
        self.look_ahead(stage, end, reverse)
    }

    /// Looks now and then whether a take of sound records while `view` plays forward: where nothing plays or lies ahead,
    /// play finds one that began meanwhile.
    fn look_again(&mut self, view: &ViewState, stage: &Stage<'_>) -> Result<(), SoundError> {
        let forward = view.transport().playing().is_some_and(|speed| !speed.is_reverse());
        if !stage.records || !self.asked || !forward {
            self.looked = None;
            return Ok(());
        }
        let is_fresh = |(at, _): (Tick, bool)| (0..LOOK_AGAIN.0).contains(&stage.now.0.saturating_sub(at.0));
        if self.looked.is_some_and(is_fresh) {
            return Ok(());
        }
        let records = LaneSound::is_recorded(stage.captures)?;
        self.looked = Some((stage.now, records));
        let is_silent = self.playing.is_none() && self.waiting.is_none() && self.ahead.is_none();
        match view.cursor().filter(|_| records && is_silent) {
            Some(cursor) => self.look(stage, cursor, false),
            None => Ok(()),
        }
    }

    /// Lets the player go when the cursor of `view` left its lane: play goes on from there, and pauses where it was put
    /// past the end of `run`.
    fn let_go(&mut self, view: &mut ViewState, run: Option<TickSpan>) {
        if self.playing.as_ref().is_some_and(|p| !p.holds(view.cursor())) {
            self.playing = None;
            self.asked = false;
            view.transport_mut().set_source(PlaySource::Own);
            let past = |(run, at): (TickSpan, Tick)| at < run.start() || at >= run.end();
            if run.zip(view.cursor()).is_some_and(past) {
                view.transport_mut().pause();
            }
        }
    }

    /// Looks for a lane once as `view` is asked to play. A play from the end of the run starts at its start again.
    fn began(&mut self, view: &mut ViewState, stage: &Stage<'_>) -> Result<(), SoundError> {
        let speed = view.transport().playing();
        let (asked, reverse) = (speed.is_some(), speed.is_some_and(Speed::is_reverse));
        // play without a cursor puts one in its first frame, and is looked at from there in the next
        let starts = view.cursor().filter(|_| asked && !self.asked);
        self.asked = asked && (self.asked || starts.is_some());
        match starts.filter(|_| self.playing.is_none()) {
            Some(cursor) => {
                let again = stage.run.and_then(|run| match reverse {
                    false => (cursor >= run.end()).then_some(run.start()),
                    true => (cursor <= run.start()).then_some(run.end()),
                });
                if again.is_some() {
                    view.set_cursor(again);
                }
                self.look(stage, again.unwrap_or(cursor), reverse)
            }
            None => Ok(()),
        }
    }

    /// Finds what plays from `cursor`, `reverse` or not: the lane there, else the next one that way.
    fn look(&mut self, stage: &Stage<'_>, cursor: Tick, reverse: bool) -> Result<(), SoundError> {
        // backward from its first tick, nothing of a lane is left
        self.waiting = LaneSound::at(stage.captures, cursor)?.filter(|lane| !reverse || cursor > lane.span().start());
        if self.waiting.is_none() && !reverse && stage.records {
            // at the newest sample of a take, play waits for the next ones
            self.waiting = LaneSound::at_edge(stage.captures, cursor, AT_NEWEST)?;
        }
        if self.waiting.is_some() {
            self.ahead = None;
            return Ok(());
        }
        self.look_ahead(stage, cursor, reverse)
    }

    /// Finds the next lane from `cursor`, `reverse` or not. The sound device starts to open, so it is ready there.
    fn look_ahead(&mut self, stage: &Stage<'_>, cursor: Tick, reverse: bool) -> Result<(), SoundError> {
        self.ahead = if reverse {
            LaneSound::before(stage.captures, cursor)?
        } else {
            // the lane that starts at the very end of the one before it counts
            LaneSound::after(stage.captures, Tick(cursor.0.saturating_sub(1)))?
        };
        if self.ahead.is_some() {
            self.out.device(stage.ctx);
        }
        Ok(())
    }

    /// Takes the lane ahead once the cursor of `view` plays into it; looks again where the cursor was put past it.
    fn enter(&mut self, view: &ViewState, stage: &Stage<'_>) -> Result<(), SoundError> {
        if !self.asked {
            self.ahead = None;
        }
        let Some((ahead, cursor)) = self.ahead.as_ref().zip(view.cursor()) else {
            return Ok(());
        };
        let reverse = view.transport().playing().is_some_and(Speed::is_reverse);
        let past = if reverse {
            cursor <= ahead.span().start()
        } else {
            cursor >= ahead.span().end()
        };
        if past {
            self.look(stage, cursor, reverse)?;
        } else if ahead.span().contains(cursor) {
            self.waiting = self.ahead.take();
        }
        Ok(())
    }

    /// Starts the player of the sound waiting, once the device is open; the cursor holds still until then. A pause
    /// meanwhile drops the wait.
    fn start(&mut self, view: &mut ViewState, stage: &Stage<'_>) -> Result<(), String> {
        let Some(sound) = self.waiting.take() else { return Ok(()) };
        if !self.asked {
            view.transport_mut().set_source(PlaySource::Own);
            return Ok(());
        }
        match self.out.device(stage.ctx) {
            Device::Opening => {
                view.transport_mut().set_source(PlaySource::Host);
                self.waiting = Some(sound);
            }
            Device::Ready(device) => self.playing = Some(Playing::new(sound, device, &self.out.wall, stage)?),
        }
        Ok(())
    }
}
