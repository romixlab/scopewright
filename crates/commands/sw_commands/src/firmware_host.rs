//! What the updates of the devices need of the app (DEV-4).

use crate::commands::Commands;
use crate::process::Process;
use std::sync::Arc;
use sw_api::ScopewrightDyn;
use sw_dfu::Desk;
use sw_recording::firmware::FirmwareHost;

impl FirmwareHost for Commands {
    type Process = Process;

    fn process(&self) -> &Arc<Process> {
        &self.process
    }

    fn desk(&self) -> &Arc<Desk> {
        &self.process.firmware
    }

    fn served(&self) -> Arc<dyn ScopewrightDyn> {
        Arc::new(self.clone().served())
    }
}
