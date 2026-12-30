//! The record of a result's run: which producer made it, of what and with which settings.

use eventfull_core::{ClockSpan, InputReadOwned, ProducerOwned, RunRecordOwned, TrackIdentityOwned, TrackReadOwned};
use sw_api_types::RunId;
use ww_tape::{TrackDefOwned, TypeRefOwned, TypedItemOwned};

/// The settings' type of this crate, whose definition no file holds.
pub(crate) fn this_crate() -> TypeRefOwned {
    let version = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    ];
    TypeRefOwned {
        bundle: Vec::new(),
        krate: eventfull_follow::crate_version(env!("CARGO_PKG_NAME"), version),
        path: "Settings".to_owned(),
        wire: None,
    }
}

/// The record of a run of `producer` that read track `input` of run `run`, shown over `range`, with `settings` in
/// shrink_wrap bytes; `None` for an input whose dimensions name no track.
pub(crate) fn result_record(
    producer: &str,
    (run, input, range): (RunId, &TrackDefOwned, Option<ClockSpan>),
    settings: Vec<u8>,
) -> Option<RunRecordOwned> {
    let ty = this_crate();
    let dimensions = input.dimensions.iter().map(|d| (d.name.clone(), d.value.clone()));
    let identity = TrackIdentityOwned::new(input.key.0, dimensions)?;
    Some(RunRecordOwned {
        producer: ProducerOwned {
            id: producer.to_owned(),
            version: ty.krate.clone(),
            git_sha: String::new(),
        },
        settings: Some(TypedItemOwned { ty, value: settings }),
        inputs: vec![InputReadOwned {
            run,
            tracks: vec![TrackReadOwned { identity, range }],
            last_close: None,
        }],
        covers: None,
        application: None,
        aliases: Vec::new(),
        covers_parts: Vec::new(),
    })
}
