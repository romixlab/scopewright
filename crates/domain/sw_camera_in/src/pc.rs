//! The cameras of a PC, as a port: a test brings made-up ones.

use eventfull_camera_in::{Ask, CameraInput, CameraStream, ControlSettingOwned, ListedOwned, ProbeOwned, RefusalOwned};

/// What a recording of cameras needs of a PC.
///
/// [Self::cameras] opens none. Every other call may, so nothing but [crate::Leave] leads there.
pub trait Pc: Send + Sync + 'static {
    /// Why no camera can be used here; `None` where they can.
    fn off(&self) -> Option<&'static str>;

    /// The cameras plugged in now. It opens none.
    ///
    /// # Errors
    ///
    /// The system does not tell.
    fn cameras(&self) -> Result<Vec<ListedOwned>, RefusalOwned>;

    /// What the camera `id` offers. It opens the camera for a moment.
    ///
    /// # Errors
    ///
    /// Why it cannot be opened.
    fn probe(&self, id: &str) -> Result<ProbeOwned, RefusalOwned>;

    /// Opens the camera `id` for frames as `ask` says.
    ///
    /// # Errors
    ///
    /// Why it cannot be opened so.
    fn open(&self, id: &str, ask: Ask) -> Result<Box<dyn CameraStream + Send>, RefusalOwned>;

    /// Sets the control `control` of the camera `id`. It opens the camera for a moment.
    ///
    /// # Errors
    ///
    /// Why it cannot be set so.
    fn set_control(&self, id: &str, control: u32, setting: &ControlSettingOwned) -> Result<(), RefusalOwned>;
}

/// A PC whose cameras come from one backend.
pub struct Backend<I>(pub I);

impl<I> Pc for Backend<I>
where
    I: CameraInput + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    fn off(&self) -> Option<&'static str> {
        None
    }

    fn cameras(&self) -> Result<Vec<ListedOwned>, RefusalOwned> {
        self.0.cameras()
    }

    fn probe(&self, id: &str) -> Result<ProbeOwned, RefusalOwned> {
        self.0.probe(id)
    }

    fn open(&self, id: &str, ask: Ask) -> Result<Box<dyn CameraStream + Send>, RefusalOwned> {
        self.0.open(id, ask).map(|stream| Box::new(stream) as Box<dyn CameraStream + Send>)
    }

    fn set_control(&self, id: &str, control: u32, setting: &ControlSettingOwned) -> Result<(), RefusalOwned> {
        self.0.set_control(id, control, setting).map(drop)
    }
}

/// A PC on which no camera can be used.
pub struct Without(pub &'static str);

impl Without {
    fn refusal(&self) -> RefusalOwned {
        RefusalOwned::Unsupported { what: self.0.to_owned() }
    }
}

impl Pc for Without {
    fn off(&self) -> Option<&'static str> {
        Some(self.0)
    }

    fn cameras(&self) -> Result<Vec<ListedOwned>, RefusalOwned> {
        Ok(Vec::new())
    }

    fn probe(&self, _id: &str) -> Result<ProbeOwned, RefusalOwned> {
        Err(self.refusal())
    }

    fn open(&self, _id: &str, _ask: Ask) -> Result<Box<dyn CameraStream + Send>, RefusalOwned> {
        Err(self.refusal())
    }

    fn set_control(&self, _id: &str, _control: u32, _setting: &ControlSettingOwned) -> Result<(), RefusalOwned> {
        Err(self.refusal())
    }
}

/// The cameras of this PC.
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub(crate) fn this_pc() -> impl Pc {
    Backend(eventfull_camera_v4l2::V4l2Input::new())
}

/// The web shows no camera.
#[cfg(target_arch = "wasm32")]
pub(crate) fn this_pc() -> impl Pc {
    Without("The web version records no camera. The Scopewright app on Linux does.")
}

/// No backend reads the cameras of this system.
#[cfg(not(any(target_arch = "wasm32", all(target_os = "linux", target_pointer_width = "64"))))]
pub(crate) fn this_pc() -> impl Pc {
    Without("Cameras are recorded on 64-bit Linux only, not on this system.")
}
