//! The system's settings pages a notice points to: the sound settings for a gain, a mute or a turned-off endpoint, the
//! microphone privacy setting for a denied or unreadable consent. Native builds open them; a browser cannot.

use exact_units::Millis;
use std::sync::mpsc::TryRecvError;

/// How often an opening is looked at until its starter ends.
pub(crate) const OPENING_TICK: Millis<u32> = Millis::new(100);

/// A settings page of the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// The sound settings: devices, their levels and mute.
    Sound,
    /// The microphone privacy setting: whether desktop programs may use the microphone.
    Privacy,
}

impl Page {
    /// The page's address on Windows.
    pub fn uri(self) -> &'static str {
        match self {
            Self::Sound => "ms-settings:sound",
            Self::Privacy => "ms-settings:privacy-microphone",
        }
    }

    /// What the button that opens it says.
    pub fn button(self) -> &'static str {
        match self {
            Self::Sound => "Open sound settings",
            Self::Privacy => "Open privacy settings",
        }
    }
}

/// What opening a page came to once its starter ended: done, or why the settings app did not start.
pub(crate) type Opening = std::sync::mpsc::Receiver<Result<(), String>>;

/// Why the panel cannot open a settings page of a card, `None` where it can. The page opens on this PC, so only for a
/// card the session's own process serves (`here`, as [`sw_audio_in::Card::here`] says), and only on Windows.
pub(crate) fn cannot_open(here: Option<bool>) -> Option<&'static str> {
    if cfg!(target_arch = "wasm32") {
        Some("A browser cannot open the system's settings: open them on the PC the card is plugged into")
    } else if here == Some(false) {
        Some("Another program or PC serves this card: open the settings on the PC it is plugged into")
    } else if here.is_none() {
        Some("Where this card is served is not known: open the settings on the PC it is plugged into")
    } else if cfg!(target_os = "windows") {
        None
    } else {
        Some("Only Windows has a settings page for this: open the system's sound settings by hand")
    }
}

/// Opens `page` in the system's settings app from a thread named after the work, so no frame waits for the starter;
/// what it came to arrives on the [`Opening`].
///
/// # Errors
///
/// The thread did not start.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open(page: Page) -> Result<Opening, std::io::Error> {
    let (sender, opening) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("sw-settings-page".to_owned()).spawn(move || {
        // explorer ends with 1 even when the page opened, so only a starter that did not start is a failure.
        let started = std::process::Command::new("explorer").arg(page.uri()).status();
        drop(sender.send(started.map(drop).map_err(|why| why.to_string())));
    })?;
    Ok(opening)
}

/// A browser opens no settings page.
///
/// # Errors
///
/// Always: [`cannot_open`] says why.
#[cfg(target_arch = "wasm32")]
pub(crate) fn open(_page: Page) -> Result<Opening, std::io::Error> {
    Err(std::io::Error::other(cannot_open(None).unwrap_or_default()))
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
        match open(Page::Privacy) {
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

#[cfg(test)]
mod tests {
    use super::cannot_open;

    #[test]
    fn a_card_another_program_or_pc_serves_opens_no_page_here() {
        assert!(cannot_open(Some(false)).is_some_and(|why| why.contains("Another program or PC")));
        assert!(cannot_open(None).is_some_and(|why| why.contains("not known")));
    }

    #[test]
    fn a_card_of_this_process_opens_its_page_on_windows_only() {
        assert_eq!(cannot_open(Some(true)).is_none(), cfg!(target_os = "windows"));
    }
}
