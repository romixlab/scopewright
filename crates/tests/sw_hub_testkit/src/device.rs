//! The device behind the test hub: its firmware summary and its indicators.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tests_common::TestProcessEvents;
use wire_weaver::prelude::*;
use ww_firmware_info::{BuildProfile, FirmwareSummary, GitInfo, Version};
use ww_indication::{Mode, Second};

// Named by the generated server.
use {exact_units as _, ww_si as _};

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
        omit = ["indication.brightness", "indication.NAMES", "firmware.BUILD_RECORD"],
        introspect = "no_docs",
    );
}

impl TestProcessEvents for Server {
    type Medium = ();

    fn process_request_bytes<'a>(
        &mut self,
        bytes: &[u8],
        scratch: &'a mut [u8],
        out: &mut impl BlockingEventOut,
        medium: (),
    ) -> Result<&'a [u8], ShrinkWrapError> {
        self.process_request_bytes(bytes, scratch, out, medium)
    }
}
