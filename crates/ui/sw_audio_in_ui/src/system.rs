//! The system's settings pages a notice points to: the sound settings for a gain, a mute or a turned-off endpoint, the
//! microphone privacy setting for a denied or unreadable consent. Native builds open them; a browser cannot.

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

/// Why this build cannot open a settings page; `None` where it can.
pub(crate) fn cannot_open() -> Option<&'static str> {
    if cfg!(target_arch = "wasm32") {
        Some("A browser cannot open the system's settings: open them on the PC the card is plugged into")
    } else if cfg!(target_os = "windows") {
        None
    } else {
        Some("Only Windows has a settings page for this: open the system's sound settings by hand")
    }
}

/// Opens `page` in the system's settings app, which runs on its own; a thread waits for its starter to end.
///
/// # Errors
///
/// The starter did not start.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open(page: Page) -> Result<(), std::io::Error> {
    let mut starter = std::process::Command::new("explorer").arg(page.uri()).spawn()?;
    std::thread::spawn(move || starter.wait());
    Ok(())
}

/// A browser opens no settings page.
///
/// # Errors
///
/// Always: [`cannot_open`] says why.
#[cfg(target_arch = "wasm32")]
pub(crate) fn open(_page: Page) -> Result<(), std::io::Error> {
    Err(std::io::Error::other(cannot_open().unwrap_or_default()))
}
