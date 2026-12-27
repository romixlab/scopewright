//! Where the panel's sound goes: the system's sound device, opened on a thread of its own as it may take seconds.

use eventfull_audio_out::{CpalOut, OutputSettings};
use eventfull_player::AudioOut;
use eventfull_view::{PlayClock, SystemPlayClock};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use sw_session_host::{Tasks as _, Threads};

/// Where the panel's sound goes, and the wall clock its player runs on while no sound plays.
pub(crate) struct SoundOut {
    /// The device a test or the host gave; none for the system's default, opened at each player's start until one
    /// opens.
    given: Option<Arc<dyn AudioOut>>,
    /// The default device, once opened.
    opened: Option<Arc<dyn AudioOut>>,
    /// The default device being opened on its thread.
    opening: Option<Receiver<Result<CpalOut, String>>>,
    pub(super) wall: Arc<dyn PlayClock>,
    /// Whether play waits for every read: a test's, which moves the clock by hand.
    waits: bool,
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
            waits: false,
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
            waits: true,
            fault: None,
        }
    }

    /// Makes play wait for every read, as a clock moved by hand needs it.
    pub(crate) const fn wait_for_reads(&mut self) {
        self.waits = true;
    }

    /// Whether play waits for every read.
    pub(super) const fn waits(&self) -> bool {
        self.waits
    }

    /// Why the last player plays without sound: the sound device did not open.
    pub(super) fn fault(&self) -> Option<&str> {
        self.fault.as_deref()
    }

    /// The device to play on: the one given, else the default once open. The default starts opening on a thread
    /// at the first call, and again after it failed; `ctx` repaints when it is done.
    pub(super) fn device(&mut self, ctx: &egui::Context) -> Device {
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
pub(super) enum Device {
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
