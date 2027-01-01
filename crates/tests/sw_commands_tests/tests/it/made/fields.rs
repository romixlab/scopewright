//! The fields of made items under the names `capture.items` shows (SCR-1, TL-263, TL-264): a filter, the filter of a
//! rate and a heat map take them, `capture.fields` lists them, and a refusal says which there are.

use super::{append, finish, item, one, volts};
use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::ended;
use sw_analyses_api::{
    Analyses as _, AnalysisSettingsOwned, FieldFilterOwned, FilterSettingsOwned, HeatMapSettingsOwned, RateSettingsOwned, ResultLane,
};
use sw_api::Scopewright as _;
use sw_api_types::TrackRef;
use sw_capture_api::{Capture as _, CaptureError, FieldInfoOwned, TrackKind};
use sw_session_api::{JobId, JobStateOwned, Session as _, SessionError};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// Nanoseconds in 100 ms.
const STEP: u64 = 100_000_000;

/// Ten points, 1 V to 10 V, 100 ms apart.
async fn ten(bench: &Bench) -> TrackRef {
    let made = one(bench, TrackKind::Points).await;
    let points = (0..10_u32).map(|nth| item(i64::from(nth) * 100_000_000, volts(f64::from(nth + 1)))).collect();
    append(bench, made, points).await.expect("in order");
    made
}

fn over(field: &str, above: f64) -> FieldFilterOwned {
    FieldFilterOwned {
        field: MaxLen::new(field.to_owned()).expect("short"),
        above: Some(above),
        below: None,
    }
}

/// A heat map of `field` in ten bins of 1 V.
fn heat(field: &str) -> AnalysisSettingsOwned {
    let settings = HeatMapSettingsOwned {
        window: Nanos::new(STEP),
        step: Nanos::new(STEP),
        field: MaxLen::new(field.to_owned()).expect("short"),
        origin: 1,
        width: 1,
        bins: Count::new(10),
        pow10: 0,
        label: None,
        low_end_on_top: false,
    };
    settings.into()
}

async fn start(bench: &Bench, input: TrackRef, settings: AnalysisSettingsOwned) -> Result<JobId, CallError<SessionError>> {
    bench.served.session().analyses().start(&Bench::agent(), input, Some(ResultLane(0)), settings).await
}

#[tokio::test(start_paused = true)]
async fn a_filter_a_rate_and_a_heat_map_read_the_field_the_items_show() {
    let bench = Bench::new();
    let made = ten(&bench).await;
    finish(&bench, made).await.expect("its maker finishes it");
    let every = Nanos::new(STEP);
    let rate = RateSettingsOwned {
        filter: Some(over("value", 5.5)),
        ..RateSettingsOwned::every(every, every)
    };
    let filter = FilterSettingsOwned { filter: over("value", 5.5), label: None };
    for settings in [filter.into(), rate.into(), heat("value")] {
        let job = start(&bench, made, settings).await.expect("the field is there");
        assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    }
    let listed = analysed(&bench.served.session(), &Bench::person()).await;
    assert_eq!(listed.filters[0].events.get(), 5, "6 V to 10 V pass");
    let counted = bench
        .served
        .capture()
        .summary(&Bench::agent(), listed.rates[0].output, None)
        .await
        .expect("it reads");
    assert!(counted.items.get() > 0, "the rate has windows");
    assert_eq!(listed.heat_maps.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_field_that_is_not_there_is_refused_naming_those_that_are() {
    let bench = Bench::new();
    let made = ten(&bench).await;
    let filter = |field: &str| FilterSettingsOwned { filter: over(field, 1.0), label: None }.into();
    for (settings, name) in [
        (filter("volts"), "volts"),
        (heat("volts"), "volts"),
        (heat(""), ""),
        (filter(""), ""),
    ] {
        let refused = start(&bench, made, settings).await;
        let words = format!("no field `{name}`: value");
        assert!(matches!(&refused, Err(CallError::Common(why)) if why.to_string().contains(&words)), "{refused:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_fields_of_a_track_are_listed_with_their_units() {
    let bench = Bench::new();
    let capture = bench.served.capture();
    let empty = one(&bench, TrackKind::Points).await;
    assert!(capture.fields(&Bench::agent(), empty).await.expect("events").is_empty(), "no item named one yet");
    let made = ten(&bench).await;
    let value = FieldInfoOwned {
        name: MaxLen::new("value".to_owned()).expect("short"),
        unit: MaxLen::new("V".to_owned()).expect("short"),
        is_flag: false,
    };
    assert_eq!(*capture.fields(&Bench::agent(), made).await.expect("events"), [value], "while the run is open");
    let [series, _] = super::samples::tones(&bench).await;
    let refused = capture.fields(&Bench::agent(), series).await;
    assert!(
        matches!(refused, Err(CallError::Api(CaptureError::NotEvents))),
        "samples have no fields: {refused:?}"
    );
}
