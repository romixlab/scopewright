//! Playback of opened sound files (FILE-2): Space with the cursor on a lane of files' sound plays the lane through
//! eventfull's player, which owns the view's time while it plays: from the cursor, silence over a gap between two
//! files, on into the next (FILE-7). The player stays while the cursor stands within the lane; a cursor put elsewhere
//! lets it go, and the view replays the session on its own again. The sound device opens on a
//! thread of its own, as it may take seconds; the cursor waits for it.

use eventfull_audio_out::{CpalOut, OutputSettings};
use eventfull_player::{AudioOut, Extent, NoVideo, Player, PlayerInput, PlayerSettings};
use eventfull_time::ClockKey;
use eventfull_view::{PlayClock, PlaySource, SystemPlayClock, ViewState};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use sw_capture::{Captures, Tick, TickSpan};
use sw_commands::{Tasks as _, Threads};
use sw_sound::{LaneSound, SoundError};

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
    span: TickSpan,
}

impl Playing {
    fn new(sound: LaneSound, device: Option<Arc<dyn AudioOut>>, wall: &Arc<dyn PlayClock>, stage: &Stage<'_>) -> Result<Self, String> {
        let span = sound.span();
        let repaint = stage.ctx.clone();
        let player = Player::new(PlayerInput::<NoVideo, _> {
            video: None,
            sound: Some(sound),
            out: device,
            wall: Arc::clone(wall),
            clock: stage.clock,
            extent: Some(Arc::new(move || Extent { span, live: false })),
            settings: PlayerSettings::default(),
            repaint: Some(Arc::new(move || repaint.request_repaint())),
        })
        .map_err(|e| e.to_string())?;
        Ok(Self { player, span })
    }

    fn plays(&self) -> bool {
        self.player.speed().is_some()
    }

    /// Whether `cursor` stands within the lane, its end included: play pauses there.
    fn holds(&self, cursor: Option<Tick>) -> bool {
        cursor.is_some_and(|c| self.span.contains(c) || c == self.span.end())
    }
}

/// What a frame of playback works with.
pub(crate) struct Stage<'a> {
    pub captures: &'a Captures,
    pub clock: ClockKey,
    pub ctx: &'a egui::Context,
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
}

impl Playback {
    /// Whether a lane's player plays.
    pub(crate) fn plays(&self) -> bool {
        self.playing.as_ref().is_some_and(Playing::plays)
    }

    /// Where the lane whose player owns the view's time starts.
    pub(crate) fn lane_start(&self) -> Option<Tick> {
        self.playing.as_ref().map(|playing| playing.span.start())
    }

    /// Why sound files play without sound: the sound device did not open.
    pub(crate) fn fault(&self) -> Option<&str> {
        self.out.fault()
    }

    /// Lets the player go: its store was put away.
    pub(crate) fn stop(&mut self) {
        self.playing = None;
        self.waiting = None;
        self.ahead = None;
        self.asked = false;
    }

    /// Drives the lane's player over `view` for this frame: lets it go when the cursor left the lane, set here or in
    /// a linked view, and starts one when the view was asked to play with the cursor on a lane of files' sound, or
    /// plays into one, once the sound device is open.
    pub(crate) fn drive(&mut self, view: &mut ViewState, stage: &Stage<'_>) -> Result<(), String> {
        // A cursor put in a linked view, such as another timeline, counts before the player reads it.
        view.sync();
        self.let_go(view);
        self.began(view, stage.captures).map_err(|e| e.to_string())?;
        self.enter(view, stage.captures).map_err(|e| e.to_string())?;
        self.start(view, stage)?;
        if let Some(p) = &mut self.playing {
            p.player.drive(view).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Lets the player go when the cursor of `view` left its lane.
    fn let_go(&mut self, view: &mut ViewState) {
        if self.playing.as_ref().is_some_and(|p| !p.holds(view.cursor())) {
            self.playing = None;
            let transport = view.transport_mut();
            transport.pause();
            transport.set_source(PlaySource::Own);
        }
    }

    /// Looks for a lane once as `view` is asked to play.
    fn began(&mut self, view: &ViewState, captures: &Captures) -> Result<(), SoundError> {
        let asked = view.transport().playing().is_some();
        // play without a cursor puts one in its first frame, and is looked at from there in the next
        let starts = view.cursor().filter(|_| asked && !self.asked);
        self.asked = asked && (self.asked || starts.is_some());
        match starts.filter(|_| self.playing.is_none()) {
            Some(cursor) => self.look(captures, cursor),
            None => Ok(()),
        }
    }

    /// Finds what plays from `cursor`: the lane there, else the next one ahead.
    fn look(&mut self, captures: &Captures, cursor: Tick) -> Result<(), SoundError> {
        self.waiting = LaneSound::at(captures, cursor)?;
        self.ahead = match self.waiting {
            Some(_) => None,
            None => LaneSound::after(captures, cursor)?,
        };
        Ok(())
    }

    /// Takes the lane ahead once the cursor of `view` plays into it; looks again where the cursor was put past it.
    fn enter(&mut self, view: &ViewState, captures: &Captures) -> Result<(), SoundError> {
        if !self.asked {
            self.ahead = None;
        }
        let Some((ahead, cursor)) = self.ahead.as_ref().zip(view.cursor()) else {
            return Ok(());
        };
        if ahead.span().contains(cursor) {
            self.waiting = self.ahead.take();
        } else if cursor >= ahead.span().end() {
            self.look(captures, cursor)?;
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
