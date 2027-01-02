//! The app without a window that arranges tiles for a test's session.

use crate::commands::Commands;
use std::sync::Arc;
use sw_tiling::FakeTiler;
use sw_tiling::Teller;
use sw_tiling::TilesTold;

impl Commands {
    /// Lets an app that shows `told` arrange the tiles from now on.
    pub fn use_fake_tiler(&self, told: TilesTold) -> Arc<FakeTiler> {
        let process = Arc::downgrade(&self.process);
        let tell = move |told| {
            if let Some(process) = process.upgrade() {
                sw_layout_commands::tiling::tell(&*process, Teller(1), Some(told));
            }
        };
        let app = FakeTiler::new(told, Box::new(tell));
        self.use_tiler(app.clone());
        app.change(|_| {});
        app
    }
}
