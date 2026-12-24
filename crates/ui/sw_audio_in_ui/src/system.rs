//! The system's microphone privacy setting, for sound inputs the system blocks. Native builds open it; a browser cannot.

use exact_units::Millis;
use std::sync::mpsc::TryRecvError;

/// How often an opening is looked at until its starter ends.
pub(crate) const OPENING_TICK: Millis<u32> = Millis::new(100);

/// The microphone privacy setting on Windows: whether desktop programs may use the microphone.
#[cfg(not(target_arch = "wasm32"))]
const PRIVACY: &str = "ms-settings:privacy-microphone";

/// What opening a page came to once its starter ended: done, or why the settings app did not start.
pub(crate) type Opening = std::sync::mpsc::Receiver<Result<(), String>>;

/// Opens [PRIVACY] in the system's settings app from a thread named after the work, so no frame waits for the starter;
/// what it came to arrives on the [`Opening`].
///
/// # Errors
///
/// The thread did not start.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open() -> Result<Opening, std::io::Error> {
    let (sender, opening) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("sw-settings-page".to_owned()).spawn(move || {
        // explorer ends with 1 even when the page opened, so only a starter that did not start is a failure.
        let started = std::process::Command::new("explorer").arg(PRIVACY).status();
        drop(sender.send(started.map(drop).map_err(|why| why.to_string())));
    })?;
    Ok(opening)
}

/// A browser opens no settings page.
///
/// # Errors
///
/// Always.
#[cfg(target_arch = "wasm32")]
pub(crate) fn open() -> Result<Opening, std::io::Error> {
    Err(std::io::Error::other("a browser cannot open the system's settings"))
}

/// The system's settings page opened outside a card's own part, such as from an empty list of inputs.
#[derive(Default)]
pub struct SettingsPage {
    opening: Option<Opening>,
    /// Why the last one did not open, until it is told.
    failed: Option<String>,
}

impl SettingsPage {
    /// Opens the microphone privacy setting of this PC.
    pub fn open_privacy(&mut self) {
        match open() {
            Ok(opening) => self.opening = Some(opening),
            Err(why) => self.failed = Some(why.to_string()),
        }
    }

    /// Takes what the opening came to; why it failed, once.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<String> {
        if let Some(opening) = &self.opening {
            match opening.try_recv() {
                Ok(came) => self.failed = came.err(),
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(OPENING_TICK.into());
                    return None;
                }
                Err(TryRecvError::Disconnected) => self.failed = Some("its thread ended without a word".to_owned()),
            }
            self.opening = None;
        }
        self.failed.take().map(|why| format!("The microphone privacy setting did not open: {why}"))
    }
}
