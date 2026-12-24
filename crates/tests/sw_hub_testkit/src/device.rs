//! The device behind the test hub: its firmware summary, its indicators, its clock and its streams.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tests_common::TestProcessEvents;
use wire_weaver::CallContext;
use wire_weaver::prelude::*;
use wire_weaver_client::ww_client_server::StreamSideband;
use ww_board_info::{BoardSummary, RevisionSource};
use ww_firmware_info::{BuildProfile, FirmwareSummary, GitInfo, Version};
use ww_indication::{Mode, Second};
use ww_si::Prefix;
use ww_si::ww_numeric::NumericValue;
use ww_timebase::{ClockInfo, DateTime, SyncConfig, SyncState, SyncStatus};

// Named by the generated server.
use {exact_units as _, ww_date_time as _, ww_si as _};

/// The commit the firmware was built from.
const COMMIT: [u8; 20] = [0xa1, 0xb2, 0xc3, 0xd4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// The device's side of its API.
pub(super) struct Server {
    pub(super) blinked: Arc<AtomicUsize>,
}

impl Server {
    fn set_indication_mode(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>, _value: Mode) -> SetResult<ww_error::CommonError<'_>> {
        SetResult::Set
    }

    fn get_indication_mode(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> GetResult<Mode, ww_error::CommonError<'_>> {
        GetResult::Value(Mode::AllOff)
    }

    fn indication_identify(
        &mut self,
        _cx: &mut Context<'_, impl BlockingEventOut>,
        _duration: Second,
    ) -> RpcResult<Result<(), ww_error::CommonError<'_>>> {
        self.blinked.fetch_add(1, Ordering::SeqCst);
        RpcResult::Ready(Ok(()))
    }
}

/// The clock, which stands at [crate::CLOCK], and has no sync line.
impl Server {
    fn clock_now(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<Second> {
        RpcResult::Ready(Second::from_parts(Prefix::Micro, NumericValue::U32(crate::CLOCK.raw())))
    }

    fn clock_info(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<ClockInfo<'_>> {
        RpcResult::Ready(ClockInfo {
            resolution: Second::from_parts(Prefix::Micro, NumericValue::U32(1)),
            source: MaxLen::new_unchecked("standing still"),
            sync_formats: MaxLen::new_unchecked(RefVec::Slice { slice: &[] }),
        })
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
    ) -> RpcResult<Result<(), ww_error::CommonError<'_>>> {
        RpcResult::Ready(Err(ww_error::CommonError::Unsupported))
    }

    fn clock_sync_config(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<SyncConfig> {
        RpcResult::Ready(SyncConfig::Off)
    }

    fn clock_sync_status(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<SyncStatus<'_>> {
        RpcResult::Ready(SyncStatus {
            state: SyncState::Free,
            offset: None,
            last_lock: None,
            source: None,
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
    ) -> RpcResult<Result<(), ww_error::CommonError<'_>>> {
        RpcResult::Ready(Err(ww_error::CommonError::Unsupported))
    }
}

/// The streams, which carry what the test sends and take nothing.
impl Server {
    fn level(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<()> {
        RpcResult::Ready(())
    }

    fn close_level(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) {}

    fn sideband_level(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>, _sideband: StreamSideband) -> Option<StreamSideband> {
        None
    }

    fn count(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<()> {
        RpcResult::Ready(())
    }

    fn close_count(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) {}

    fn sideband_count(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>, _sideband: StreamSideband) -> Option<StreamSideband> {
        None
    }
}

/// The drawer, which nobody moves.
impl Server {
    fn drawer_moved(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) -> RpcResult<()> {
        RpcResult::Ready(())
    }

    fn close_drawer_moved(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>) {}

    fn sideband_drawer_moved(&mut self, _cx: &mut Context<'_, impl BlockingEventOut>, _sideband: StreamSideband) -> Option<StreamSideband> {
        None
    }
}

impl api_impl::HubTestDeviceConsts for Server {
    const FIRMWARE_FIRMWARE: FirmwareSummary<'static> = FirmwareSummary {
        name: MaxLen::new_unchecked("hub_testkit_fw"),
        version: Version::full(1, 2, 3, Some("rc.1"), None),
        git: Some(GitInfo {
            commit: MaxLen::new_unchecked(RefVec::new_bytes(&COMMIT)),
            dirty: true,
        }),
        built: None,
        profile: BuildProfile::Release,
    };

    const BOARD_BOARD: BoardSummary<'static> = BoardSummary {
        name: MaxLen::new_unchecked("B900"),
        revision: MaxLen::new_unchecked("C"),
        revision_source: RevisionSource::Record,
        variant: MaxLen::new_unchecked(""),
        bom_variant: MaxLen::new_unchecked(""),
        serial: MaxLen::new_unchecked(""),
        build_date: None,
    };

    const FIRMWARE_BUILD_ID: MaxLen<RefVec<'static, u8>, 32> = MaxLen::new_unchecked(RefVec::new_bytes(&[]));
}

/// The generated server of [sw_hub_testkit_api::HubTestDevice].
pub(super) mod api_impl {
    // The generated code names this crate.
    use wire_weaver_client::ww_client_server;

    wire_weaver::ww_codegen!(
        sw_hub_testkit_api :: HubTestDevice for super::Server,
        server = true,
        no_alloc = true,
        use_async = false,
        method_model = "_=immediate",
        property_model = "_=get_set",
        omit = ["indication.brightness", "indication.NAMES", "firmware.BUILD_RECORD", "board.REWORKS", "board.set_reworks", "clock.host_sync"],
        introspect = "no_docs",
    );
}

impl TestProcessEvents for Server {
    type Medium = ();

    fn process_request_from<'a>(
        &mut self,
        origin: &CallContext,
        bytes: &[u8],
        scratch: &'a mut [u8],
        out: &mut impl BlockingEventOut,
        medium: (),
    ) -> Result<&'a [u8], ShrinkWrapError> {
        self.process_request_from(origin, bytes, scratch, out, medium)
    }
}
