//! Values built in Rust match the model: their bytes read as the model's type, go to JSON and back, and read again
//! as the same Rust value.

use crate::model::{bundle, named};
use std::fmt::Debug;
use sw_api::sw_api_types::ww_si::units::{Event, Item};
use sw_api::sw_api_types::ww_si::{Count, Nanos, Seq};
use sw_api::sw_api_types::{
    AnswerOwned, GrantEnd, LimitError, LookupError, OutcomeOwned, RoleOwned, SessionId, SessionTime, SourceRefOwned, TargetOwned,
    TimeRange, TrackRef,
};
use sw_api::sw_capture_api::{CaptureError, CaptureState, Measure, RecordOntoOwned};
use sw_api::sw_session_api::{Change, ChangeKind, Revision};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use ww_json::Codec;
use ww_self::ValueOwned;

fn at(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

fn run() -> sw_api::sw_api_types::RunId {
    sw_api::sw_api_types::RunId { record: [7; 16], nonce: 42 }
}

fn tape_run() -> sw_api::sw_api_types::TapeRun {
    sw_api::sw_api_types::TapeRun { tape: sw_api::sw_api_types::TapeId(1), run: run() }
}

/// Rust bytes, read through the model as `path`, to JSON and back, give the same bytes and the same Rust value.
fn check<T>(path: &str, value: &T)
where
    T: SerializeShrinkWrapOwned + DeserializeShrinkWrapOwned + PartialEq + Debug,
{
    let bundle = bundle();
    let codec = Codec::new(bundle);
    let ty = named(bundle, path);
    let bytes = value.to_ww_bytes_owned().expect("the value serializes");
    let dynamic = ValueOwned::des_shrink_wrap_dyn(&bytes, &ty, bundle).unwrap_or_else(|e| panic!("{path}: {e:#}"));
    let json = codec.to_json(&dynamic, &ty).unwrap_or_else(|e| panic!("{path}: {e}"));
    let back = codec.from_json(&json, &ty).unwrap_or_else(|e| panic!("{path}: {e} in {json}"));
    let again = back.ser_shrink_wrap_dyn(&ty, bundle).unwrap_or_else(|e| panic!("{path}: {e:#}"));
    assert_eq!(bytes, again, "{path}: {json}");
    assert_eq!(&T::from_ww_bytes_owned(&again).expect("the bytes read back"), value, "{path}: {json}");
}

#[test]
fn targets() {
    let range = TimeRange::new(at(1_000), at(2_500)).expect("the end follows the start");
    check("sw_api_types::Target", &TargetOwned::Range(range));
    check("sw_api_types::Target", &TargetOwned::Time(at(-3)));
    check("sw_api_types::Target", &TargetOwned::Track(TrackRef { run: run(), track: eventfull_track(9) }));
    let role = RoleOwned(MaxLen::new("pw0".to_owned()).expect("short"));
    let path = MaxLen::new("plug.vbus".to_owned()).expect("short");
    check("sw_api_types::Target", &TargetOwned::Source(SourceRefOwned { role, path }));
}

fn eventfull_track(id: u64) -> sw_api::sw_api_types::TrackId {
    sw_api::sw_api_types::TrackId(id)
}

#[test]
fn errors() {
    check("sw_api_types::LimitError", &LimitError::TooMany { max: 200 });
    check("sw_api_types::LimitError", &LimitError::RangeTooWide { max: Nanos::new(5_000_000_000) });
    check("sw_api_types::LookupError", &LookupError::UnknownRole);
    check("sw_capture_api::CaptureError", &CaptureError::Limit { limit: LimitError::TooMany { max: 16 } });
    check("sw_capture_api::CaptureError", &CaptureError::NotMeasurable);
}

#[test]
fn actors() {
    let why = MaxLen::new("not on the bench".to_owned()).expect("short");
    check("sw_api_types::Answer", &AnswerOwned::Refuse { why });
    check("sw_api_types::Answer", &AnswerOwned::Grant { ends: GrantEnd::Calls(3) });
    let error = MaxLen::new("timeout".to_owned()).expect("short");
    check("sw_api_types::Outcome", &OutcomeOwned::Failed { error });
}

#[test]
fn capture_and_changes() {
    check("sw_capture_api::CaptureState", &CaptureState::Recording { at: tape_run(), since: at(12) });
    let name = Some(MaxLen::new("sdr".to_owned()).expect("short"));
    check("sw_capture_api::RecordOnto", &RecordOntoOwned::Own { name });
    check("sw_capture_api::Measure", &Measure::Integral);
    let rev = Revision { session: SessionId(3), seq: Seq::<Event, u64>::new(77) };
    let what = ChangeKind::Items {
        track: TrackRef { run: run(), track: eventfull_track(1) },
        range: TimeRange::new(at(0), at(10)).expect("the end follows the start"),
        added: Count::<Item, u32>::new(5),
    };
    check("sw_session_api::Change", &Change { rev, what });
}
