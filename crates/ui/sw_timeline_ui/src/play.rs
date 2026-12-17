//! Playback of opened sound files (FILE-2): Space with the cursor on a file's sound plays it through eventfull's
//! player, which owns the view's time while it plays. The player stays while the cursor stands within the file; a
//! cursor put elsewhere lets it go, and the view replays the session on its own again. The sound device opens on a
//! thread of its own, as it may take seconds; the cursor waits for it.

use eventfull_audio_out::{CpalOut, OutputSettings};
use eventfull_player::{AudioOut, Extent, NoVideo, Player, PlayerInput, PlayerSettings};
use eventfull_time::ClockKey;
use eventfull_view::{PlayClock, PlaySource, SystemPlayClock, ViewState};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use sw_capture::eventfull_store::Store;
use sw_capture::{Tick, TickSpan};
use sw_commands::{Tasks as _, Threads};
use sw_sound::{Reshape, TrackSound};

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

/// A file's sound with its player.
pub(crate) struct Playing {
    player: Player,
    span: TickSpan,
}

impl Playing {
    fn new(sound: TrackSound, device: Option<Arc<dyn AudioOut>>, wall: &Arc<dyn PlayClock>, stage: &Stage<'_>) -> Result<Self, String> {
        let span = sound.span();
        let repaint = stage.ctx.clone();
        let player = Player::new(PlayerInput::<NoVideo, _> {
            video: None,
            sound: Some(Reshape::new(sound)),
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

    /// Whether `cursor` stands within the file, its end included: play pauses there.
    fn holds(&self, cursor: Option<Tick>) -> bool {
        cursor.is_some_and(|c| self.span.contains(c) || c == self.span.end())
    }
}

/// What a frame of playback works with.
pub(crate) struct Stage<'a> {
    pub store: &'a Arc<Store>,
    pub clock: ClockKey,
    pub ctx: &'a egui::Context,
}

/// The panel's playback: where sound goes and the player of the file played last.
#[derive(Default)]
pub(crate) struct Playback {
    pub out: SoundOut,
    playing: Option<Playing>,
    /// The view was asked to play at the last frame: a file is looked for only when play starts.
    asked: bool,
    /// The file's sound to play once the sound device has opened.
    waiting: Option<TrackSound>,
}

impl Playback {
    /// Whether a file's player plays.
    pub(crate) fn plays(&self) -> bool {
        self.playing.as_ref().is_some_and(Playing::plays)
    }

    /// Whether a file's player owns the view's time.
    pub(crate) fn holds(&self) -> bool {
        self.playing.is_some()
    }

    /// Why sound files play without sound: the sound device did not open.
    pub(crate) fn fault(&self) -> Option<&str> {
        self.out.fault()
    }

    /// Lets the player go: its store was put away.
    pub(crate) fn stop(&mut self) {
        self.playing = None;
        self.waiting = None;
        self.asked = false;
    }

    /// Drives the file's player over `view` for this frame: lets it go when the cursor left the file, starts one
    /// when the view was asked to play with the cursor on a file's sound, once the sound device is open.
    pub(crate) fn drive(&mut self, view: &mut ViewState, stage: &Stage<'_>) -> Result<(), String> {
        if self.playing.as_ref().is_some_and(|p| !p.holds(view.cursor())) {
            self.playing = None;
            let transport = view.transport_mut();
            transport.pause();
            transport.set_source(PlaySource::Own);
        }
        let asked = view.transport().playing().is_some();
        let starts = asked && !self.asked;
        self.asked = asked;
        if self.playing.is_none()
            && starts
            && let Some(cursor) = view.cursor()
        {
            self.waiting = TrackSound::at(stage.store, cursor).map_err(|e| e.to_string())?;
        }
        self.start(view, stage)?;
        if let Some(p) = &mut self.playing {
            p.player.drive(view).map_err(|e| e.to_string())?;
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
