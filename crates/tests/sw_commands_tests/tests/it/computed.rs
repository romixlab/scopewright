//! Tracks computed of a series or of two through the gate (TL-283): known results of made signals with their units, a
//! second track of another rate, a gap, two quantities that are not added, a recording that grows, a saved project and a
//! result computed again after its second track was.

use crate::Bench;
use crate::analyses::{analysed, assert_matches_the_menu};
use crate::bursts::ended;
use crate::made::finish;
use crate::made::samples::{empty, more, read, read_in};
use crate::project::at;
use crate::session::refused;
use crate::split::a_round;
use sw_analyses_api::{Analyses as _, AnalysisOfferOwned, Operator, OperatorInfoOwned};
use sw_api::Scopewright as _;
use sw_api_types::{TrackId, TrackRef};
use sw_session_api::{JobStateOwned, Jobs as _, Project as _, Session as _, SessionError};
use wire_weaver::call::CallError;

/// A millisecond, in ns.
const MS: i64 = 1_000_000;

/// The session's operators.
async fn operators(bench: &Bench) -> Vec<OperatorInfoOwned> {
    analysed(&bench.served.session(), &Bench::person()).await.operators
}

/// The session's one operator on the track `output`.
async fn on(bench: &Bench, output: TrackId) -> OperatorInfoOwned {
    let found = operators(bench).await.into_iter().find(|part| part.output.track == output);
    found.expect("listed")
}

/// Checks that `track` holds `want`, each sample's time in ms and its value, as `f64` rounds them.
#[track_caller]
fn assert_holds(got: &[(i64, f64)], want: &[(i64, f64)]) {
    let times = |of: &[(i64, f64)], unit: i64| of.iter().map(|(at, _)| at * unit).collect::<Vec<i64>>();
    assert_eq!(times(got, 1), times(want, MS), "{got:?}");
    let is_near = got.iter().zip(want).all(|((_, a), (_, b))| (a - b).abs() < 1e-9);
    assert!(is_near, "{got:?}, not {want:?}");
}

/// A voltage and a current of one run that still records: three samples of each, one each ms.
async fn rails(bench: &Bench) -> [TrackRef; 2] {
    let made = empty(bench, &[("volts", "V", "1 ms", 1), ("amps", "A", "1 ms", 1)]).await;
    more(bench, made[0], &[2.0, 4.0, 6.0], None).await;
    more(bench, made[1], &[1.0, 0.0, -3.0], None).await;
    [made[0], made[1]]
}

/// The entry `id` of the menu of the lane of `track`.
async fn offer(bench: &Bench, track: TrackId, id: &str) -> AnalysisOfferOwned {
    assert_matches_the_menu(bench, &Bench::person(), track).await;
    let offers = bench.served.session().analyses().offers(&Bench::person(), track).await.expect("the menu");
    offers.iter().find(|offer| offer.id.as_str() == id).expect("offered").clone()
}

/// The id of the entry that makes a track of a lane and `second`.
fn with(operator: &str, second: TrackRef) -> String {
    format!("operators.{operator}/{:016x}", second.track.0)
}

#[tokio::test(start_paused = true)]
async fn volts_and_amperes_give_watts_and_ohms_and_a_gap_where_no_current_flows() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let [volts, amps] = rails(&bench).await;
    let power = session.analyses().product(&cx, volts, amps.track).await.expect("made");
    let load = session.analyses().ratio(&cx, volts, amps.track).await.expect("made");
    a_round().await;

    let (watts, unit) = read_in(&bench, power, 0).await;
    assert_holds(&watts, &[(0, 2.0), (1, 0.0), (2, -18.0)]);
    assert_eq!(unit, "W");
    let (ohms, unit) = read_in(&bench, load, 0).await;
    assert_holds(&ohms, &[(0, 2.0), (2, -2.0)]);
    assert_eq!(unit, "Ω");

    let made = on(&bench, power.track).await;
    assert_eq!((made.input, made.second), (volts, Some(amps)), "it names both");
    assert_eq!(made.settings.label.as_ref().map(|label| label.as_str()), Some("volts × amps"));
    let again = session.analyses().product(&cx, volts, amps.track).await.expect("found");
    assert_eq!((again, operators(&bench).await.len()), (power, 2), "nothing is made twice");
}

#[tokio::test(start_paused = true)]
async fn a_slower_track_is_read_between_its_samples_and_gives_gaps_where_it_has_none() {
    let bench = Bench::new();
    let made = empty(&bench, &[("fast", "V", "1 ms", 1), ("slow", "V", "2 ms", 1)]).await;
    let (fast, slow) = (made[0], made[1]);
    more(&bench, fast, &[0.0; 14], None).await;
    more(&bench, slow, &[1.0, 3.0], None).await;
    more(&bench, slow, &[7.0, 9.0], Some(10 * MS)).await;
    finish(&bench, fast).await.expect("finished");
    let sum = bench.served.session().analyses().sum(&Bench::person(), fast, slow.track).await.expect("made");
    let job = on(&bench, sum.track).await.job.expect("a job");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let held = read(&bench, sum, 0).await;
    let between: Vec<_> = held.iter().filter(|(at, _)| (4 * MS..10 * MS).contains(at)).collect();
    assert!(between.is_empty(), "a gap, no zeros: {between:?}");
    let sure: Vec<(i64, f64)> = held.iter().copied().filter(|(at, _)| ![3 * MS, 13 * MS].contains(at)).collect();
    assert_holds(&sure, &[(0, 1.0), (1, 2.0), (2, 3.0), (10, 7.0), (11, 8.0), (12, 9.0)]);
}

#[tokio::test(start_paused = true)]
async fn an_integral_starts_at_zero_and_anew_after_a_gap_and_its_head_says_so() {
    let bench = Bench::new();
    let current = empty(&bench, &[("amps", "A", "1 ms", 1)]).await[0];
    more(&bench, current, &[2.0, 2.0, 4.0], None).await;
    more(&bench, current, &[10.0, 10.0], Some(8 * MS)).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    let charge = session.analyses().integral(&cx, current).await.expect("made");
    let slope = session.analyses().derivative(&cx, current).await.expect("made");
    a_round().await;

    let (coulombs, unit) = read_in(&bench, charge, 0).await;
    assert_holds(&coulombs, &[(0, 0.0), (1, 0.002), (2, 0.005), (8, 0.0), (9, 0.01)]);
    assert_eq!(unit, "C");
    let (slopes, unit) = read_in(&bench, slope, 0).await;
    assert_holds(&slopes, &[(1, 0.0), (2, 2_000.0), (9, 0.0)]);
    assert_eq!(unit, "A/s");

    let known = crate::analyses::known(&bench, &cx).await;
    let heads = format!("{:?}", sw_jobs::heads::of(&known, None));
    assert!(heads.contains("at 0 anew after a gap"), "{heads}");
}

#[tokio::test(start_paused = true)]
async fn a_track_is_scaled_and_made_positive_and_a_factor_that_is_no_number_is_refused() {
    let bench = Bench::new();
    let [_, amps] = rails(&bench).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    let scaled = session.analyses().scale(&cx, amps, 2.0, 0.5).await.expect("made");
    let positive = session.analyses().absolute(&cx, amps).await.expect("made");
    a_round().await;
    let (values, unit) = read_in(&bench, scaled, 0).await;
    assert_holds(&values, &[(0, 2.5), (1, 0.5), (2, -5.5)]);
    assert_eq!(unit, "A");
    assert_holds(&read(&bench, positive, 0).await, &[(0, 1.0), (1, 0.0), (2, 3.0)]);

    let endless = session.analyses().scale(&cx, amps, f64::NAN, 0.0).await;
    assert!(
        matches!(&endless, Err(CallError::Common(why)) if why.to_string().contains("numbers")),
        "{endless:?}"
    );
    assert_eq!(operators(&bench).await.len(), 2, "nothing begun");
}

#[tokio::test(start_paused = true)]
async fn two_quantities_are_not_added_and_the_menu_says_why() {
    let bench = Bench::new();
    let [volts, amps] = rails(&bench).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    let sum = session.analyses().sum(&cx, volts, amps.track).await;
    assert!(matches!(&sum, Err(CallError::Common(why)) if why.to_string().contains("a voltage")), "{sum:?}");
    let itself = session.analyses().sum(&cx, volts, volts.track).await;
    assert!(matches!(&itself, Err(CallError::Common(_))), "{itself:?}");
    assert_eq!(operators(&bench).await, [], "nothing begun");

    let adds = offer(&bench, volts.track, &with("sum", amps)).await;
    assert_eq!(adds.label.as_str(), "amps");
    assert!(
        adds.off.as_ref().is_some_and(|why| why.contains("a voltage") && why.contains("a current")),
        "{adds:?}"
    );
    let multiplies = offer(&bench, volts.track, &with("product", amps)).await;
    assert_eq!(multiplies.off, None);
    assert!(multiplies.hover.contains("in W"), "the unit before it is made: {multiplies:?}");

    session.analyses().product(&cx, volts, amps.track).await.expect("made");
    let there = offer(&bench, volts.track, &with("product", amps)).await;
    assert!(there.off.is_some_and(|why| why.contains("already")), "it is there");
}

#[tokio::test(start_paused = true)]
async fn a_track_of_one_channel_goes_with_each_of_two_and_three_do_not_go_with_two() {
    let bench = Bench::new();
    let asked = [("pair", "V", "1 ms", 2), ("gain", "", "1 ms", 1), ("three", "V", "1 ms", 3)];
    let made = empty(&bench, &asked).await;
    more(&bench, made[0], &[1.0, -1.0, 2.0, -2.0], None).await;
    more(&bench, made[1], &[10.0, 100.0], None).await;
    more(&bench, made[2], &[0.0; 6], None).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    let product = session.analyses().product(&cx, made[0], made[1].track).await.expect("made");
    a_round().await;
    let (left, unit) = read_in(&bench, product, 0).await;
    assert_holds(&left, &[(0, 10.0), (1, 200.0)]);
    assert_eq!(unit, "V", "times a plain number");
    assert_holds(&read(&bench, product, 1).await, &[(0, -10.0), (1, -200.0)]);

    let uneven = session.analyses().sum(&cx, made[0], made[2].track).await;
    assert!(
        matches!(&uneven, Err(CallError::Common(why)) if why.to_string().contains("3 channels")),
        "{uneven:?}"
    );
    let events = crate::rate::bursts(&bench).await;
    assert_eq!(refused(session.analyses().absolute(&cx, events).await), Some(SessionError::NotSeries));
}

#[tokio::test(start_paused = true)]
async fn a_product_grows_with_the_recording_as_far_as_both_tracks_reach() {
    let bench = Bench::new();
    let [volts, amps] = rails(&bench).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    let power = session.analyses().product(&cx, volts, amps.track).await.expect("made");
    a_round().await;
    assert_eq!(read(&bench, power, 0).await.len(), 3);

    more(&bench, volts, &[8.0, 10.0], None).await;
    a_round().await;
    assert_eq!(read(&bench, power, 0).await.len(), 3, "the current is not there yet");
    more(&bench, amps, &[1.0, 2.0], None).await;
    a_round().await;
    assert_holds(&read(&bench, power, 0).await, &[(0, 2.0), (1, 0.0), (2, -18.0), (3, 8.0), (4, 20.0)]);
    let job = on(&bench, power.track).await.job.expect("a job");
    assert_eq!(session.jobs().one(&cx, job).await.expect("listed").state, JobStateOwned::Running);

    finish(&bench, volts).await.expect("finished");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done, "it ends with the recording");
    assert_eq!(on(&bench, power.track).await.samples.get(), 5);
}

#[tokio::test(start_paused = true)]
async fn a_saved_project_opens_with_its_computed_tracks() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("power.wwt");
    let cx = Bench::person();
    let (volts, amps, power) = {
        let bench = Bench::on_files();
        let [volts, amps] = rails(&bench).await;
        finish(&bench, volts).await.expect("finished");
        let session = bench.served.session();
        let power = session.analyses().product(&cx, volts, amps.track).await.expect("made");
        let job = on(&bench, power.track).await.job.expect("a job");
        assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        (volts, amps, power)
    };

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let part = on(&bench, power.track).await;
    assert_eq!((part.job, part.samples.get()), (None, 3), "read, not made again");
    assert_eq!((part.settings.operator, part.second), (Operator::Product(amps.track), Some(amps)));
    let again = session.analyses().product(&cx, volts, amps.track).await.expect("found");
    assert_eq!(again, power, "found in the opened project");
}

/// The current's absolute value was cancelled halfway, so the product that reads it beside the voltage is short too.
/// Asked for again, both are made, the absolute value first.
#[tokio::test(start_paused = true)]
async fn a_result_is_computed_again_after_the_second_track_it_reads() {
    let bench = Bench::new();
    let [volts, amps] = rails(&bench).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    let positive = session.analyses().absolute(&cx, amps).await.expect("made");
    a_round().await;
    let job = on(&bench, positive.track).await.job.expect("a job");
    session.jobs().cancel(&cx, job).await.expect("it runs");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Cancelled);
    more(&bench, volts, &[8.0], None).await;
    more(&bench, amps, &[-5.0], None).await;
    finish(&bench, volts).await.expect("finished");
    let power = session.analyses().product(&cx, volts, positive.track).await.expect("made");
    let job = on(&bench, power.track).await.job.expect("a job");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    assert_eq!(read(&bench, power, 0).await.len(), 3, "as far as the absolute value reaches");

    let job = session.analyses().recompute(&cx, power.track).await.expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let (positive_now, power_now) = (on(&bench, positive.track).await, on(&bench, power.track).await);
    assert_ne!(positive_now.output.run, positive.run, "what it reads is made again first");
    assert_ne!(power_now.output.run, power.run);
    assert_eq!(power_now.second, Some(positive_now.output), "it reads the new one");
    assert_holds(&read(&bench, power_now.output, 0).await, &[(0, 2.0), (1, 0.0), (2, 18.0), (3, 40.0)]);
}
