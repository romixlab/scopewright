//! The device the app opens as it starts, such as the one a browser page is about (PLAT-6): asked for once, and what
//! became of it told to whoever asked.

use sw_panels::{Api, Started};
use ve_dash::{Message, MessageHandle};
use ve_theme::Tone;

/// Hears whether the device's view is open, or why not.
pub(crate) type Told = Box<dyn Fn(Result<(), &str>)>;

/// The connection of the app's device while it is made.
#[derive(Default)]
pub(crate) struct Reaching {
    started: Started<()>,
    told: Option<Told>,
    /// The hub's key of the device asked for last.
    key: String,
    /// The message that it did not open, until it is connected.
    warning: Option<MessageHandle>,
}

impl Reaching {
    /// Connects the device listed under `key` and opens its views.
    ///
    /// # Errors
    ///
    /// When as many are being connected as may.
    pub(crate) fn open(&mut self, (api, key): (&Api, String), told: Told) -> Result<(), ve_basics::calls::Full> {
        self.started.start(|| sw_devices_ui::open_device(api, key.clone()))?;
        self.key = key;
        self.told = Some(told);
        Ok(())
    }

    /// Why devices asked for since the last call did not open; never waits.
    pub(crate) fn failed(&mut self) -> Vec<String> {
        let mut failed = Vec::new();
        for opened in self.started.poll() {
            let error = opened.err().map(|error| error.to_string());
            if let Some(told) = self.told.take() {
                told(error.as_deref().map_or(Ok(()), Err));
            }
            failed.extend(error);
        }
        failed
    }

    /// Keeps `message`, which warns that the device did not open.
    pub(crate) fn warned(&mut self, message: MessageHandle) {
        self.warning = Some(message);
    }

    /// Ends the warning once the device, by its key, `is_connected`.
    pub(crate) fn end_warning(&mut self, is_connected: impl FnOnce(&str) -> bool) {
        if self.warning.is_some()
            && is_connected(&self.key)
            && let Some(message) = self.warning.take()
        {
            let text = "The page's device did not open at first. It is connected now";
            message.change(Message::new(Tone::Neutral, text));
        }
    }
}
