//! A device on the network whose clock runs and takes a host's steer points.

use crate::network::{OverNetwork, free_port};
use std::net::SocketAddr;
use std::time::Instant;
use sw_hub_testkit_api::{STEERED_TEST_DEVICE_FULL_GID, STEERED_TEST_DEVICE_WIRE_VERSION};
use tests_common::TestDevice;
use tokio::sync::watch;
use wire_weaver::prelude::*;
use wire_weaver_client::ww_client_server::StreamSideband;
use ww_error::CommonError;
use ww_si::ww_numeric::NumericValue;
use ww_si::{Prefix, Second};
use ww_timebase::{ClockInfo, DateTime, SteerPoint, SyncConfig, SyncSource, SyncState, SyncStatus, UnixMicros};

// Named by the generated server.
use {exact_units as _, ww_date_time as _, ww_si as _};

/// A device with nothing but a clock, on an address of this PC with no hub before it.
pub struct SteeredNetworkDevice {
    at: SocketAddr,
    steered: watch::Receiver<bool>,
    /// Serves until dropped.
    _device: TestDevice,
}

impl SteeredNetworkDevice {
    /// Starts the device on a free port, in the running `LocalSet`.
    ///
    /// # Panics
    ///
    /// When no port could be had, or outside a `LocalSet`.
    #[must_use]
    pub fn start() -> Self {
        let listener = free_port();
        let at = listener.local_addr().expect("a bound listener");
        let (steers, steered) = watch::channel(false);
        let device = tests_common::start_device_async_ws_tcp(
            listener,
            OverNetwork::new(Clock { since: Instant::now(), steers }, None),
            STEERED_TEST_DEVICE_FULL_GID,
            STEERED_TEST_DEVICE_WIRE_VERSION,
            tests_common::api!(api_impl),
        );
        Self { at, steered, _device: device }
    }

    /// The address a client connects to.
    #[must_use]
    pub fn url(&self) -> String {
        format!("ws://{}/ww", self.at)
    }

    /// Waits until a host sent a steer point.
    ///
    /// # Panics
    ///
    /// When the device stopped before.
    pub async fn steered(&self) {
        self.steered.clone().wait_for(|steered| *steered).await.expect("the device serves");
    }
}

/// The device's side of its API.
struct Clock {
    /// Its start: a host fits a clock that runs, not one that stands still.
    since: Instant,
    steers: watch::Sender<bool>,
}

impl Clock {
    fn clock_now(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<Second> {
        // wraps as firmware's 32 bits of microseconds do
        let now = self.since.elapsed().as_micros() as u32;
        RpcResult::Ready(Second::from_parts(Prefix::Micro, NumericValue::U32(now)))
    }

    fn clock_info(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<ClockInfo<'_>> {
        Unimplemented.into()
    }

    fn clock_time_map(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<()> {
        RpcResult::Ready(())
    }

    fn close_clock_time_map(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) {}

    fn sideband_clock_time_map(
        &mut self,
        _cx: &mut Context<'_, impl BlockingEventOut>,
        _sideband: StreamSideband,
    ) -> Option<StreamSideband> {
        None
    }

    fn clock_configure_sync(
        &mut self,
        _cx: &mut Context<'_, impl BlockingEventOut>,
        _config: SyncConfig,
    ) -> RpcResult<Result<(), CommonError<'_>>> {
        Unimplemented.into()
    }

    fn clock_sync_config(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<SyncConfig> {
        RpcResult::Ready(SyncConfig::Off)
    }

    fn clock_sync_status(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<SyncStatus<'_>> {
        let is_steered = *self.steers.borrow();
        RpcResult::Ready(SyncStatus {
            state: if is_steered { SyncState::Locked } else { SyncState::Free },
            offset: None,
            last_lock: None,
            source: is_steered.then_some(SyncSource::Host),
            error: None,
            slew: None,
            steerer: None,
            noted: None,
        })
    }

    fn clock_set_time_of_day(
        &mut self,
        _cx: &mut Context<'_, impl BlockingEventOut>,
        _t: DateTime,
    ) -> RpcResult<Result<(), CommonError<'_>>> {
        Unimplemented.into()
    }

    fn clock_steer(
        &mut self,
        _cx: &mut Context<'_, impl BlockingEventOut>,
        _point: SteerPoint<'_>,
    ) -> RpcResult<Result<Option<SyncSource>, CommonError<'_>>> {
        self.steers.send_replace(true);
        RpcResult::Ready(Ok(Some(SyncSource::Host)))
    }

    fn clock_shared_now(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<Option<UnixMicros<u64>>> {
        RpcResult::Ready(None)
    }

    fn clock_set_sources(
        &mut self,
        _cx: &mut Context<'_, impl BlockingEventOut>,
        _sources: Option<MaxLen<RefVec<'_, SyncSource>, 8>>,
    ) -> RpcResult<Result<(), CommonError<'_>>> {
        Unimplemented.into()
    }

    fn clock_sources(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<Option<MaxLen<RefVec<'_, SyncSource>, 8>>> {
        RpcResult::Ready(None)
    }
}

/// The generated server of [sw_hub_testkit_api::SteeredTestDevice].
mod api_impl {
    // The generated code names this crate.
    use wire_weaver_client::ww_client_server;

    wire_weaver::ww_codegen!(
        sw_hub_testkit_api :: SteeredTestDevice for super::Clock,
        server = true,
        no_alloc = true,
        use_async = false,
        method_model = "_=immediate",
        property_model = "_=get_set",
        introspect = "no_docs",
    );
}

crate::serve_generated!(Clock);
