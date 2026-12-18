//! How the items of each type the app knows are told as text (AI-20): the [Describe](sw_capture::Describe) of each
//! area's own item types, the same for the timeline and for `capture.items`.

use std::sync::Arc;
use sw_capture::Describers;

/// The describers of the acts of the Who track, the transactions of a bus's I2C track, the chunks a UART received and
/// the bursts of a bursts track.
pub(crate) fn describers() -> Describers {
    let mut all = Describers::default();
    all.register(Arc::new(sw_session::ActDescriber));
    all.register(Arc::new(sw_i2c::CallDescriber));
    all.register(Arc::new(sw_uart::ChunkDescriber));
    all.register(Arc::new(sw_jobs::BurstDescriber));
    all
}
