//! An events lane's menu offers Analyse ▸ Rate: the events are counted per window in the background and show as a
//! series lane. Its window is ticked in its own lane's menu and a change counts them again (TL-17). On a bursts lane
//! and on a UART's decoded `rx` lane alike.

use crate::bursts::with_bursts;
use crate::record::Bench;
use crate::spectrogram::{choose, open_menu};
use crate::{HELD_AT_NS, State, harness, settle};
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{
    Analyses as _, AnalysesByKind, JobId, JobInfoOwned, JobStateOwned, Jobs as _, RateInfoOwned, RateSettingsOwned, Session as _,
};
use sw_api_types::TrackRef;
use sw_capture_api::Capture as _;
use sw_commands::Commands;
use wire_weaver::CallContext;
use ww_si::{Nanos, Second};

/// Against a hang only: the clip's bursts are counted well under a second.
const WAIT: Duration = Duration::from_secs(60);

/// Steps the window, and with `turn` whatever runs the session's jobs, until the session's one rate is counted by a
/// job other than `before` and its lane is drawn; that rate.
fn counted(h: &mut Harness<'_, State>, commands: &Commands, before: Option<JobId>, turn: &dyn Fn()) -> RateInfoOwned {
    let served = commands.clone().served();
    let cx = CallContext::local();
    let started = Instant::now();
    while started.elapsed() < WAIT {
        h.step();
        turn();
        let (listed, jobs) = futures_lite::future::block_on(async {
            let session = served.session();
            (
                AnalysesByKind::of(session.analyses().list(&cx).await.expect("listed").into_inner()).rates,
                session.jobs().list(&cx).await.expect("listed"),
            )
        });
        let done = jobs.iter().all(|job| job.state != JobStateOwned::Running);
        if let Some(one) = listed.first().cloned().filter(|one| done && one.job.is_some() && one.job != before) {
            let job = jobs.iter().find(|job| Some(job.id) == one.job).expect("its job");
            assert_eq!(job.state, JobStateOwned::Done, "{job:?}");
            settle(h);
            return one;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the rate was not counted");
}

/// Whether the entry `label` of an open menu is ticked.
fn ticked(h: &Harness<'_, State>, label: &str) -> Option<Toggled> {
    h.get_by_label(label).accesskit_node().toggled()
}

#[test]
fn analyse_rate_counts_the_bursts_per_second_and_a_new_window_counts_again() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, _, bursts) = with_bursts(dir.path());
    let lane = bursts.output.track;

    open_menu(&mut h, lane);
    choose(&mut h, "Analyse ⏵");
    choose(&mut h, "Rate");
    let first = counted(&mut h, &commands, None, &|| ());
    assert_eq!(h.state().panel.error(), None);
    assert_eq!(first.input, bursts.output, "the bursts counted");
    assert_eq!(first.windows.get(), 7, "a window a second from the first click at 2 s to the last at 8 s");
    assert!(h.state().panel.lane_rect(first.output.track).is_some(), "the rate's lane is drawn");
    h.snapshot_options("rate_of_bursts", &sw_ui_testkit::snapshot_options());

    open_menu(&mut h, lane);
    choose(&mut h, "Analyse ⏵");
    assert!(
        !h.get_by_label("Rate").accesskit_node().is_disabled(),
        "an events track takes a rate again (TL-249)"
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    open_menu(&mut h, first.output.track);
    choose(&mut h, "Window ⏵");
    assert_eq!(ticked(&h, "1 s"), Some(Toggled::True), "the window that holds");
    assert_eq!(ticked(&h, "10 s"), Some(Toggled::False));
    choose(&mut h, "10 s");
    let second = counted(&mut h, &commands, first.job, &|| ());
    assert_eq!(
        (second.settings.window.get(), second.settings.step.get()),
        (10_000_000_000, 1_000_000_000),
        "a new window, the step kept"
    );
    assert!(h.state().panel.lane_rect(second.output.track).is_some(), "drawn again");

    open_menu(&mut h, second.output.track);
    choose(&mut h, "Remove rate");
    let served = commands.served();
    let left = AnalysesByKind::of(
        futures_lite::future::block_on(served.session().analyses().list(&CallContext::local()))
            .expect("listed")
            .into_inner(),
    )
    .rates;
    assert!(left.is_empty(), "removed");
}

#[test]
fn analyse_rate_counts_the_decoded_chunks_of_a_uart_recorded() {
    let bench = Bench::new();
    let tape = bench.record(&["uart[0].rx"]);
    let uart = &bench.device.uarts()[0];
    for (nth, at) in [1_000_000_u32, 1_200_000, 3_000_000].into_iter().enumerate() {
        let text = format!("line {nth}\r\n");
        bench.send(tape, i64::from(at) * 1_000, |_| uart.receive(Second::micro(at), text.as_bytes()));
    }
    let served = bench.commands.clone().served();
    bench
        .run(async { served.capture().stop(&CallContext::local(), None).await })
        .expect("a recording runs");
    let (tracks, _) = bench.tracks(tape);
    let rx = *tracks.first().expect("the rx track");

    let mut h = harness(bench.commands.clone());
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    settle(&mut h);
    open_menu(&mut h, rx);
    choose(&mut h, "Analyse ⏵");
    choose(&mut h, "Rate");
    let turn = || bench.run(tokio::task::yield_now());
    let rate = counted(&mut h, &bench.commands, None, &turn);
    assert_eq!(h.state().panel.error(), None);
    assert_eq!(rate.input.track, rx, "the chunks counted");
    assert_eq!(rate.windows.get(), 3, "the windows from 1 s to 3 s");
    assert!(h.state().panel.lane_rect(rate.output.track).is_some(), "the rate's lane is drawn");
    h.snapshot_options("rate_of_uart", &sw_ui_testkit::snapshot_options());
}

/// A rate begun while the UART records counts what comes after too, and ends at the stop, though the run stays open in
/// the store (TL-300).
#[test]
fn a_rate_of_a_uart_begun_live_ends_at_the_stop() {
    let bench = Bench::new();
    let tape = bench.record(&["uart[0].rx"]);
    let uart = &bench.device.uarts()[0];
    let receive = |at_us: u32| bench.send(tape, i64::from(at_us) * 1_000, |_| uart.receive(Second::micro(at_us), b"line\r\n"));
    receive(1_000_000);
    let (tracks, _) = bench.tracks(tape);
    let rx = TrackRef { run: tape, track: *tracks.first().expect("the rx track") };
    let served = bench.commands.clone().served();
    let settings = RateSettingsOwned {
        window: Nanos::new(1_000_000_000),
        step: Nanos::new(1_000_000_000),
        filter: None,
    };
    let job = bench
        .run(async { served.session().analyses().start(&CallContext::local(), rx, None, settings.into()).await })
        .expect("begun");
    let state = || {
        bench.run(async {
            tokio::task::yield_now().await;
            served.session().jobs().one(&CallContext::local(), job).await.expect("listed")
        })
    };
    let until = |wanted: &dyn Fn(&JobInfoOwned) -> bool| {
        let started = Instant::now();
        loop {
            let now = state();
            if wanted(&now) {
                return now;
            }
            assert!(started.elapsed() < WAIT, "{now:?}");
        }
    };
    let waits = until(&|job| job.phase.as_str() == "following live" || job.state != JobStateOwned::Running);
    assert_eq!(waits.state, JobStateOwned::Running, "it records on: {waits:?}");
    receive(3_000_000);
    bench
        .run(async { served.capture().stop(&CallContext::local(), None).await })
        .expect("a recording runs");
    let ended = until(&|job| job.state != JobStateOwned::Running);
    assert_eq!(ended.state, JobStateOwned::Done);
    assert!(bench.commands.captures().store().is_written(tape), "the run is open until a save");
    let listed = bench.run(async { served.session().analyses().list(&CallContext::local()).await.expect("listed") });
    let rates = AnalysesByKind::of(listed.into_inner()).rates;
    assert_eq!(rates.first().map(|rate| rate.windows.get()), Some(3), "the windows from 1 s to 3 s");
}
