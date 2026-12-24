//! The device the app opens as it starts, such as the one a browser page is about (PLAT-6): asked for once, and what
//! became of it told to whoever asked.

use sw_panels::{Api, Started};

/// Hears whether the device's view is open, or why not.
pub(crate) type Told = Box<dyn Fn(Result<(), &str>)>;

/// The connection of the app's first device while it is made.
#[derive(Default)]
pub(crate) struct Reaching {
    started: Started<()>,
    told: Option<Told>,
}

impl Reaching {
    /// Connects the first device of `api` and opens its view.
    ///
    /// # Errors
    ///
    /// When as many are being connected as may.
    pub(crate) fn open_first(&mut self, api: &Api, told: Told) -> Result<(), ve_basics::calls::Full> {
        self.started.start(|| sw_devices_ui::open_first(api))?;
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
}
