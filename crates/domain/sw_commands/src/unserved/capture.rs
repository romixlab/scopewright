//! `capture`, every command refused as not served yet.

use super::Unserved;
use sw_api_types::eventfull_core;
use wire_weaver::CallContext;
use wire_weaver::call::Error;

impl sw_capture_api::Capture for Unserved {
    async fn record(
        &self,
        _cx: &CallContext,
        _spec: sw_capture_api::RecordSpecOwned,
    ) -> Result<eventfull_core::RunId, wire_weaver::call::CallError<sw_capture_api::CaptureError>> {
        Err(Error::unimplemented("capture.record").into())
    }

    async fn stop(
        &self,
        _cx: &CallContext,
    ) -> Result<sw_capture_api::StoppedTapeOwned, wire_weaver::call::CallError<sw_capture_api::CaptureError>> {
        Err(Error::unimplemented("capture.stop").into())
    }

    async fn state(
        &self,
        _cx: &CallContext,
    ) -> Result<sw_capture_api::CaptureState, wire_weaver::call::CallError<sw_capture_api::CaptureError>> {
        Err(Error::unimplemented("capture.state").into())
    }

    async fn tracks(
        &self,
        _cx: &CallContext,
        _filter: sw_capture_api::TrackFilterOwned,
        _after: Option<sw_api_types::TrackRef>,
        _limit: u16,
    ) -> Result<sw_capture_api::TrackPageOwned, wire_weaver::call::CallError<sw_capture_api::CaptureError>> {
        Err(Error::unimplemented("capture.tracks").into())
    }

    async fn summary(
        &self,
        _cx: &CallContext,
        _track: sw_api_types::TrackRef,
        _range: Option<sw_api_types::TimeRange>,
    ) -> Result<sw_capture_api::TrackSummaryOwned, wire_weaver::call::CallError<sw_capture_api::CaptureError>> {
        Err(Error::unimplemented("capture.summary").into())
    }

    async fn items(
        &self,
        _cx: &CallContext,
        _query: sw_capture_api::ItemQueryOwned,
    ) -> Result<sw_capture_api::ItemPageOwned, wire_weaver::call::CallError<sw_capture_api::CaptureError>> {
        Err(Error::unimplemented("capture.items").into())
    }

    async fn item(
        &self,
        _cx: &CallContext,
        _item: eventfull_core::ItemRef,
    ) -> Result<sw_capture_api::ItemDetailOwned, wire_weaver::call::CallError<sw_capture_api::CaptureError>> {
        Err(Error::unimplemented("capture.item").into())
    }

    async fn value_at(
        &self,
        _cx: &CallContext,
        _track: sw_api_types::TrackRef,
        _at: sw_api_types::SessionTime,
    ) -> Result<Option<sw_capture_api::ItemViewOwned>, wire_weaver::call::CallError<sw_capture_api::CaptureError>> {
        Err(Error::unimplemented("capture.value_at").into())
    }

    async fn measure(
        &self,
        _cx: &CallContext,
        _track: sw_api_types::TrackRef,
        _range: sw_api_types::TimeRange,
        _measure: sw_capture_api::Measure,
    ) -> Result<sw_capture_api::MeasurementOwned, wire_weaver::call::CallError<sw_capture_api::CaptureError>> {
        Err(Error::unimplemented("capture.measure").into())
    }

    async fn live(
        &self,
        _cx: &CallContext,
        _tracks: wire_weaver::shrink_wrap::MaxLen<Vec<sw_api_types::TrackRef>, 16>,
        _every: ww_si::Millis<u32>,
    ) -> Result<Result<((), wire_weaver::call::ItemStream<sw_capture_api::TrackTick>), sw_capture_api::CaptureError>, Error> {
        Err(Error::unimplemented("capture.live").into())
    }
}
