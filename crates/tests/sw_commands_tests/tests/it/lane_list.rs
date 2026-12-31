//! Every lane the timeline shows is in `capture.tracks`, results of analyses included, under the lane's name (TL-7).

use crate::Bench;
use crate::spectrogram::{SMALL, sound, sound_named};
use std::collections::BTreeMap;
use sw_analyses_api::{Analyses as _, AnalysisSettingsOwned, BurstsSettings, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::Catalogue;
use sw_capture_api::{Capture as _, NAME_MAX, SoughtOwned, TrackFilterOwned, TrackInfoOwned, TrackKind};
use sw_session_api::{JobStateOwned, Session as _};
use ww_api::prelude::MaxLen;

async fn listed(bench: &Bench, name: Option<&str>) -> Vec<TrackInfoOwned> {
    let name = name.map(|name| MaxLen::new(name.to_owned()).expect("short"));
    let filter = TrackFilterOwned { tape: None, source: None, name };
    let page = bench.served.capture().tracks(&Bench::agent(), filter, None, 100).await.expect("listed");
    page.tracks.to_vec()
}

async fn analyse(bench: &Bench, input: TrackRef, settings: AnalysisSettingsOwned) {
    let session = bench.served.session();
    let begun = session.analyses().start(&Bench::person(), input, Some(ResultLane(0)), settings).await;
    assert_eq!(bench.ended(begun.expect("begun")).await, JobStateOwned::Done);
}

/// What the head of each lane of the timeline says, cut to what a name of the API holds.
fn heads(bench: &Bench) -> BTreeMap<TrackId, String> {
    let mut lanes = Catalogue::new();
    lanes.refresh(bench.commands.captures().store(), &[]).expect("the store reads");
    lanes.tracks().facts().map(|lane| (lane.id, lane.display.clone())).collect()
}

#[tokio::test(start_paused = true)]
async fn the_results_of_analyses_are_listed_under_the_names_of_their_lanes() {
    let bench = Bench::new();
    let input = sound(&bench).await;
    analyse(&bench, input, SMALL.into()).await;
    analyse(&bench, input, BurstsSettings::DEFAULT.into()).await;

    let all = listed(&bench, None).await;
    let told: Vec<_> = all.iter().map(|info| (info.name.as_str(), info.kind, info.computed_from.as_slice())).collect();
    let from = [input];
    assert_eq!(told.len(), 3, "{told:?}");
    assert!(told.contains(&("Sound", TrackKind::Series, &[])), "{told:?}");
    assert!(told.contains(&("Sound spectrogram", TrackKind::Grid, &from)), "kept in memory alone: {told:?}");
    assert!(told.contains(&("Sound bursts", TrackKind::Spans, &from)), "{told:?}");
    assert!(all.iter().all(|info| info.on_timeline), "{all:?}");
}

#[tokio::test(start_paused = true)]
async fn lanes_of_one_label_are_listed_with_what_tells_them_apart() {
    let bench = Bench::new();
    sound(&bench).await;
    assert_eq!(listed(&bench, None).await[0].name.as_str(), "Sound");
    sound_named(&bench, "hail.wav").await;

    let all = listed(&bench, None).await;
    let names: BTreeMap<TrackId, String> = all.iter().map(|info| (info.track.track, info.name.as_str().to_owned())).collect();
    assert_eq!(names, heads(&bench), "at most {NAME_MAX} bytes each");
    assert!(names.values().any(|name| name == "Sound (file=ice.wav)"), "{names:?}");
}

#[tokio::test(start_paused = true)]
async fn a_track_is_found_by_the_file_it_was_read_from() {
    let bench = Bench::new();
    let input = sound(&bench).await;
    let by_name = listed(&bench, Some("ICE")).await;
    assert_eq!(by_name.iter().map(|info| info.track).collect::<Vec<_>>(), [input]);
    let words = MaxLen::new("sound ice".to_owned()).expect("short");
    let found = bench.served.capture().find(&Bench::agent(), SoughtOwned::Named(words)).await.expect("found");
    assert_eq!(found.tracks.iter().map(|info| info.track).collect::<Vec<_>>(), [input]);
}
