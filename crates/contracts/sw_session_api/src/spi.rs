//! `session.spi`: the SPI buses of the devices, watched (SPI-2).
//!
//! A bus is named as `session.sources` names what its device serves: `spi[0]`. A transfer is sent with the device's own
//! `devices.<role>.<bus>.transfer`, as an I2C call is. Nothing here changes how a bus is configured.

use crate::{JobId, SessionError};
use sw_api_types::SourceRef;
use ww_api::prelude::*;
use ww_spi::SpiMonitorConfig;

/// Most buses listed.
pub const SPI_BUSES_MAX: usize = 32;

/// The SPI buses of the devices the caller's session has.
#[ww_trait(local = "Spi")]
pub trait SpiApi {
    /// The buses, by the role of their device and their path in its API.
    #[effect(read)]
    fn buses() -> Result<MaxLen<RefVec<'i, SourceRef<'i>>, SPI_BUSES_MAX>, SessionError>;

    /// Records every transfer that the device sees on `bus`, read as `config` says, until `session.jobs.cancel` stops it.
    /// This version answers that it is not supported.
    #[effect(edit, job)]
    fn watch(bus: SourceRef<'i>, config: SpiMonitorConfig) -> Result<JobId, SessionError>;
}

#[cfg(feature = "local")]
pub use crate::local::{Spi, SpiDyn};
