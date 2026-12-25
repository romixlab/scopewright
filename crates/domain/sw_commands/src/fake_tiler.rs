//! The app without a window that arranges tiles for a test's session.

use crate::{Commands, FakeTiler, Teller, TilesTold};
use std::sync::Arc;

impl Commands {
    /// Lets an app that shows `told` arrange the tiles from now on.
    pub fn use_fake_tiler(&self, told: TilesTold) -> Arc<FakeTiler> {
        let process = Arc::downgrade(&self.process);
        let tell = move |told| {
            if let Some(process) = process.upgrade() {
                sw_session_host::lock::locked(&process.tiling).tell(Teller(1), Some(told));
            }
        };
        let app = FakeTiler::new(told, Box::new(tell));
        self.use_tiler(app.clone());
        app.change(|_| {});
        app
    }
}
