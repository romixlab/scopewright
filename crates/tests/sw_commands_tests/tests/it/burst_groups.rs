//! The groups of the bursts of a bursts track through the gate (TL-388): made bursts of two kinds with one peak, known
//! decay times and a noise under them, one burst alone, none at all, and the result found again in a saved project.

use crate::Bench;
use crate::analyses::{analysed, assert_matches_the_menu};
use crate::project::at;
use crate::session::refused;
use std::f64::consts::TAU;
use sw_analyses_api::{
    Analyses as _, AnalysisKind, BurstGroupsInfo, BurstGroupsSettings, BurstsAlike, BurstsSettings, GroupCount, ResultLane,
};
use sw_api::Scopewright as _;
use sw_api_types::TrackRef;
use sw_capture::eventfull_store::{Store, describe};
use sw_items::burst_group::GroupedBurst;
use sw_session_api::{FilePathOwned, JobStateOwned, PROJECT_PATH_MAX, Project as _, Session as _, SessionError, Tapes as _};
use sw_sound_testkit::Clip;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::DeserializeShrinkWrap as _;

/// Samples a second of a clip.
const RATE: u32 = 48_000;
/// Samples before the first burst: 600 ms, more than the background's window.
const LEAD: usize = 28_800;
/// Samples from the start of a burst to that of the next: 300 ms.
const APART: usize = 14_400;
/// Full scale of 16 bits.
const FULL: f64 = 32_768.0;

/// A burst made: a tone that starts at its peak's height and falls.
#[derive(Clone, Copy)]
struct Made {
    /// Its height, a share of full scale.
    height: f64,
    /// The time in which it falls to 1/e; `None` for a tone that stays for 50 ms.
    tau: Option<f64>,
    /// The frequency it rings at, in hertz.
    ring: f64,
}

/// A burst of the first kind: it falls in 5 ms.
const fn short(height: f64) -> Made {
    Made { height, tau: Some(0.005), ring: 2_000.0 }
}

/// A burst of the second kind: as high, but it falls in 20 ms.
const fn long(height: f64) -> Made {
    Made { height, tau: Some(0.020), ring: 800.0 }
}

impl Made {
    /// Its level `seconds` after it starts.
    fn level(self, seconds: f64) -> f64 {
        let envelope = match self.tau {
            Some(tau) => (-seconds / tau).exp(),
            None if seconds < 0.050 => 1.0,
            None => 0.0,
        };
        self.height * envelope * (TAU * self.ring * seconds).sin()
    }
}

/// The samples of `bursts`, one every 300 ms over a noise of 3 steps of 16 bits, the same at each call.
fn samples(bursts: &[Made]) -> Vec<i64> {
    let mut chance = 1_u32;
    let clip = 0..LEAD + APART * (bursts.len() + 1);
    clip.map(|sample| {
        chance = chance.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = i64::from(chance >> 16) % 7 - 3;
        let after = sample.checked_sub(LEAD);
        let burst = after.and_then(|after| bursts.get(after / APART));
        let level = burst.map_or(0.0, |burst| burst.level((sample - LEAD) as f64 % APART as f64 / f64::from(RATE)));
        (level * FULL).round() as i64 + noise
    })
    .collect()
}

/// A sound of `bursts` opened in the bench's session, and the bursts found in it by their level: the bursts track.
async fn bursts_of(bench: &Bench, bursts: &[Made]) -> TrackRef {
    let session = bench.served.session();
    let file = bench.root.path().join("rings.wav");
    Clip { rate: RATE, bytes: 2 }.wav(&file, &samples(bursts)).expect("the clip written");
    let path = MaxLen::<String, PROJECT_PATH_MAX>::new(file.to_str().expect("text").to_owned()).expect("short");
    let opened = session
        .tapes()
        .open_sound(&Bench::person(), FilePathOwned(path), None, false)
        .await
        .expect("opened");
    let run = bench.read(opened).await.run;
    let described = bench.commands.captures().store().described(run).expect("described");
    let def = described.tracks.values().find(|def| def.label == sw_sound::LABEL).expect("a sound track");
    let input = TrackRef { run, track: describe::track_def_id(def) };
    let settings = BurstsSettings { ratio: None, ..BurstsSettings::DEFAULT };
    let job = session.analyses().start(&Bench::person(), input, None, settings.into()).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let found = analysed(&session, &Bench::person()).await.bursts.first().copied().expect("the bursts");
    assert_eq!(usize::try_from(found.found.get()).expect("few"), bursts.len(), "each burst is found once");
    found.output
}

/// Groups the bursts of `input` with `settings` on its first lane, to the end; the one result listed then.
async fn grouped(bench: &Bench, input: TrackRef, settings: BurstGroupsSettings) -> BurstGroupsInfo {
    let session = bench.served.session();
    let begun = session.analyses().start(&Bench::person(), input, Some(ResultLane(0)), settings.into()).await;
    assert_eq!(bench.ended(begun.expect("begun")).await, JobStateOwned::Done);
    let listed = analysed(&session, &Bench::person()).await.burst_groups;
    let [one] = listed.as_slice() else {
        panic!("one result: {listed:?}")
    };
    assert_eq!((one.input, one.settings), (input, settings));
    *one
}

/// The bursts on the result `output`, in order.
fn read(store: &Store, output: TrackRef) -> Vec<GroupedBurst> {
    let held = store.read_run(output.run).expect("the result's run reads");
    let chain = held.chain_of(output.track);
    let reads = chain.event_reads(output.track).expect("its events read");
    let items = reads.iter_items(0..reads.end_ordinal());
    items
        .map(|item| GroupedBurst::from_ww_bytes(&item.expect("the item reads").payload).expect("a grouped burst"))
        .collect()
}

/// The number of each burst's group, 0 for none.
fn numbers(bursts: &[GroupedBurst]) -> Vec<u8> {
    bursts.iter().map(|burst| burst.group.map_or(0, |group| group.get())).collect()
}

/// Asserts that `burst` falls in `tau` seconds and rings at `ring` hertz, and that its error is small and says so.
fn assert_falls(burst: &GroupedBurst, (tau, ring): (f32, f32)) {
    let decay = burst.decay.expect("a decay").get();
    assert!((decay - tau).abs() < tau * 0.05, "{tau} s: {burst:?}");
    let error = burst.decay_error.expect("its error").get();
    assert!(error > 0.0 && error < tau * 0.05, "{burst:?}");
    assert!(burst.quality.expect("a quality").get() > 0.95, "{burst:?}");
    let frequency = burst.frequency.expect("it rings").get();
    assert!((frequency - ring).abs() < ring * 0.03, "{ring} Hz: {burst:?}");
    assert_eq!(burst.no_decay, None);
}

#[tokio::test(start_paused = true)]
async fn two_kinds_of_one_peak_are_two_groups_and_a_steady_tone_is_in_none() {
    let bench = Bench::new();
    let steady = Made { height: 0.5, tau: None, ring: 1_000.0 };
    let made = [
        short(0.50),
        long(0.51),
        short(0.49),
        short(0.51),
        long(0.50),
        steady,
        long(0.49),
        short(0.50),
        short(0.49),
        long(0.50),
        short(0.51),
    ];
    let input = bursts_of(&bench, &made).await;
    let store = bench.commands.captures().store().clone();
    let first = grouped(&bench, input, BurstGroupsSettings::DEFAULT).await;
    assert_eq!(first.bursts.get(), 11, "a burst for each of the track");
    let bursts = read(&store, first.output);
    assert_eq!(numbers(&bursts), [1, 2, 1, 1, 2, 0, 2, 1, 1, 2, 1], "{bursts:?}");
    for (burst, number) in bursts.iter().zip(numbers(&bursts)) {
        match number {
            1 => assert_falls(burst, (0.005, 2_000.0)),
            2 => assert_falls(burst, (0.020, 800.0)),
            _ => assert!(burst.decay.is_none() && burst.no_decay.is_some(), "a tone has no decay: {burst:?}"),
        }
        assert_eq!(burst.distance.is_some(), number != 0, "{burst:?}");
        assert!((burst.spacing.expect("its spacing").get() - 0.3).abs() < 0.01, "{burst:?}");
    }

    let again = grouped(&bench, input, BurstGroupsSettings::DEFAULT).await;
    assert_eq!(read(&store, again.output), bursts, "the same bursts give the same groups");
    let one = BurstGroupsSettings {
        by: BurstsAlike::Shape,
        groups: GroupCount::try_new(1).ok(),
        ..BurstGroupsSettings::DEFAULT
    };
    let one = read(&store, grouped(&bench, input, one).await.output);
    assert!(numbers(&one).iter().all(|number| *number <= 1), "no more groups than asked for: {one:?}");
}

#[tokio::test(start_paused = true)]
async fn one_burst_has_a_decay_and_no_group() {
    let bench = Bench::new();
    let input = bursts_of(&bench, &[long(0.5)]).await;
    let found = grouped(&bench, input, BurstGroupsSettings::DEFAULT).await;
    let bursts = read(bench.commands.captures().store(), found.output);
    let [one] = bursts.as_slice() else {
        panic!("one burst: {bursts:?}")
    };
    assert_falls(one, (0.020, 800.0));
    assert_eq!((one.group, one.distance, one.spacing), (None, None, None));
}

#[tokio::test(start_paused = true)]
async fn a_track_without_a_burst_has_none_in_groups() {
    let bench = Bench::new();
    let input = bursts_of(&bench, &[]).await;
    let found = grouped(&bench, input, BurstGroupsSettings::DEFAULT).await;
    assert_eq!(found.bursts.get(), 0);
    assert_eq!(read(bench.commands.captures().store(), found.output), []);
}

#[tokio::test(start_paused = true)]
async fn a_lane_of_bursts_offers_them_and_settings_or_tracks_that_do_not_fit_are_refused() {
    let bench = Bench::new();
    let cx = Bench::person();
    let input = bursts_of(&bench, &[short(0.5), short(0.5), short(0.5)]).await;
    assert_matches_the_menu(&bench, &cx, input.track).await;
    let session = bench.served.session();
    let sound = analysed(&session, &cx).await.bursts.first().expect("the bursts").input;
    let offers = session.analyses().offers(&cx, input.track).await.expect("read");
    let offer = offers
        .iter()
        .find(|offer| offer.id.as_str() == sw_jobs::burst_groups::BURST_GROUPS)
        .expect("offered");
    assert_eq!(offer.off, None, "its lane holds bursts");

    let found = grouped(&bench, input, BurstGroupsSettings::DEFAULT).await;
    assert_matches_the_menu(&bench, &cx, found.output.track).await;
    let nothing = sw_analyses_api::BurstSizes {
        length: false,
        peak: false,
        energy: false,
        ..BurstGroupsSettings::DEFAULT.sizes
    };
    let nothing = BurstGroupsSettings { sizes: nothing, ..BurstGroupsSettings::DEFAULT };
    let default = BurstGroupsSettings::DEFAULT;
    for (on, settings, why) in [
        (sound, default, "a sound holds no bursts"),
        (found.output, default, "bursts in groups are not grouped again"),
        (input, nothing, "nothing is compared"),
    ] {
        assert!(session.analyses().start(&cx, on, None, settings.into()).await.is_err(), "{why}");
    }

    let dropped = session.analyses().drop(&cx, input, AnalysisKind::BurstGroups, ResultLane(0)).await;
    dropped.expect("dropped");
    assert!(analysed(&session, &cx).await.burst_groups.is_empty(), "none left");
    let again = session.analyses().drop(&cx, input, AnalysisKind::BurstGroups, ResultLane(0)).await;
    assert_eq!(refused(again), Some(SessionError::NotFound));
}

#[tokio::test(start_paused = true)]
async fn a_saved_project_opens_with_its_groups() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("rings.wwt");
    let cx = Bench::person();
    let settings = BurstGroupsSettings { second: true, ..BurstGroupsSettings::DEFAULT };
    let (input, bursts) = {
        let bench = Bench::on_files();
        let input = bursts_of(&bench, &[short(0.5), long(0.5), short(0.49), long(0.49)]).await;
        let found = grouped(&bench, input, settings).await;
        let bursts = read(bench.commands.captures().store(), found.output);
        bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
        (input, bursts)
    };

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let listed = analysed(&session, &cx).await.burst_groups;
    let found = listed.first().copied().expect("the saved result");
    assert_eq!(
        (found.input, found.settings, found.job, found.bursts.get()),
        (input, settings, None, 4),
        "{found:?}"
    );
    assert_eq!(read(bench.commands.captures().store(), found.output), bursts);
}
