//! The end of a test's drawing on a software GPU.

use core::fmt;
use egui_wgpu::RenderState;
use egui_wgpu::wgpu::PollType;

/// Waits, when it goes, until its GPU has drawn all it was given.
///
/// A software GPU draws on threads of its own. The context of a window holds its GPU, so a harness that goes does not end them,
/// and a test that returns while one still compiles a shader has the process take down the compiler under it: it ends with a
/// segmentation fault after it passed.
pub struct GpuRest(RenderState);

impl GpuRest {
    /// Waits for the GPU of `state`.
    #[must_use]
    pub const fn of(state: RenderState) -> Self {
        Self(state)
    }

    /// The GPU.
    #[must_use]
    pub const fn state(&self) -> &RenderState {
        &self.0
    }
}

impl Drop for GpuRest {
    fn drop(&mut self) {
        // a device that is lost draws nothing more, which is all this waits for
        let _rested = self.0.device.poll(PollType::wait_indefinitely());
    }
}

impl fmt::Debug for GpuRest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GpuRest").finish_non_exhaustive()
    }
}
