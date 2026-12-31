//! `session.spi.watch`: what the monitor of a bus sees, as transfers on the bus's lane (SPI-2).

use sw_api_types::SourceRefOwned;
use sw_recording::RecordHost;
use sw_session_api::{JobId, SessionError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_spi::SpiMonitorConfig;

/// Watches the bus `source` as `config` says, for the caller of `cx`: the job, once the monitor is open.
///
/// # Errors
///
/// Always in this version: it does not watch a bus.
pub async fn watch<H: RecordHost>(
    _process: &H,
    _cx: &CallContext,
    _source: SourceRefOwned,
    _config: SpiMonitorConfig,
) -> Result<JobId, CallError<SessionError>> {
    // TODO(SPI-2): the counted stream of the monitor, each frame an `sw_items::SpiTransfer`
    Err(Error::unimplemented("this version does not watch an SPI bus").into())
}
