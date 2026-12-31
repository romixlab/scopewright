//! Made-up cameras in the place of a PC's, for tests: none of them opens a real one.

use crate::{Backend, Pc};
use eventfull_camera_in::{Ask, CameraStream, ControlSettingOwned, FakeInput, ListedOwned, ProbeOwned, RefusalOwned};
use std::sync::atomic::{AtomicU32, Ordering};
use ww_si::Count;
use ww_si::units::Item;

/// A PC with made-up cameras that counts each call that opens one, for a stream or for a moment.
pub struct Counted {
    cameras: Backend<FakeInput>,
    opens: AtomicU32,
}

impl Counted {
    /// A PC with `cameras`; a clone of them plugs and unplugs the same ones.
    pub fn new(cameras: FakeInput) -> Self {
        Self { cameras: Backend(cameras), opens: AtomicU32::new(0) }
    }

    /// How often a camera was opened.
    pub fn opens(&self) -> Count<Item, u32> {
        Count::new(self.opens.load(Ordering::SeqCst))
    }

    fn opened(&self) -> &Backend<FakeInput> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        &self.cameras
    }
}

impl Pc for Counted {
    fn off(&self) -> Option<&'static str> {
        None
    }

    fn cameras(&self) -> Result<Vec<ListedOwned>, RefusalOwned> {
        self.cameras.cameras()
    }

    fn probe(&self, id: &str) -> Result<ProbeOwned, RefusalOwned> {
        self.opened().probe(id)
    }

    fn open(&self, id: &str, ask: Ask) -> Result<Box<dyn CameraStream + Send>, RefusalOwned> {
        self.opened().open(id, ask)
    }

    fn set_control(&self, id: &str, control: u32, setting: &ControlSettingOwned) -> Result<(), RefusalOwned> {
        self.opened().set_control(id, control, setting)
    }
}
