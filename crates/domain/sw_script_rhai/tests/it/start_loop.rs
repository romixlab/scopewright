//! The shipped start page as a script (SCR-13) against the loop written in Rust (PLAT-56): the same data track by track, the same
//! analyses, and the same view and lanes at every frame of a round.
//!
//! The script runs through the app's own commands, but on a time of its own that each of its waits moves on by a frame, so what
//! it does depends on no clock. The calls that move the view and open tiles are kept and answered here: the session of a person
//! refuses them to a script.

use crate::demo_data::{Demo, NUMBERS_OFF_MAX, check_same, process};
use crate::entry_examples::{map, text};
use crate::gate::person;
use crate::tour::{FRAME, LOOP, args, check_moves, nanos, quantity, stretch};
use futures_lite::future::block_on;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Analyses as _, AnalysisInfoOwned, Session as _, SpectrogramSettings};
use sw_api_types::SessionSpan;
use sw_demo::TourPart;
use sw_script::shipped::START_PAGE;
use sw_script::unasked::UNASKED;
use sw_script::{AtLast, Call, Language as _, Pacing, Stepped, Value, fake_table};
use sw_script_api::{NewScriptOwned, ScriptRunOn, ScriptRunSpec, ScriptRunStateOwned, ScriptUse, Scripts as _};
use sw_script_rhai::Rhai;
use ww_api::prelude::MaxLen;

/// How long a round is.
const ROUND: SessionSpan = SessionSpan::new(60_000_000_000);
/// Against a hang only: it takes some seconds.
const WAIT_MAX: Duration = Duration::from_secs(120);

/// What the page did up to a moment.
struct Played {
    demo: Demo,
    /// Its calls by when it made them, in nanoseconds from its start.
    calls: BTreeMap<i64, Vec<Call>>,
}

impl Played {
    /// The page once it played for `last`.
    fn to(last: SessionSpan) -> Self {
        let pacing = Pacing {
            frame: SessionSpan::new(nanos(FRAME)),
            last,
            then: AtLast::Stops,
        };
        let opened = map([("widget", text("the view")), ("tile", Value::Integer(2))]);
        let answers = [
            ("view.show", Value::Unit),
            ("view.glide", Value::Unit),
            ("layouts.open_widget", opened),
            ("layouts.close_widget", Value::Unit),
        ];
        let language = Arc::new(Stepped::new(Arc::new(Rhai), pacing, answers));
        let commands = process(Some(language.clone()));
        let state = ended(&commands);
        assert_eq!(state, ScriptRunStateOwned::Stopped, "it goes on until it is stopped");
        let mut calls = BTreeMap::<i64, Vec<Call>>::new();
        for (at, call) in language.calls() {
            calls.entry(at.get()).or_default().push(call);
        }
        Self {
            demo: Demo::of(&commands, commands.focused()),
            calls,
        }
    }

    /// When it called `path`, in order.
    fn times_of(&self, path: &str) -> Vec<i64> {
        let calls = self.calls.iter().flat_map(|(at, calls)| calls.iter().map(|call| (*at, call)));
        calls.filter(|(_, call)| call.path == path).map(|(at, _)| at).collect()
    }
}

/// Runs the page as a script of the person's project; how it ended.
fn ended(commands: &sw_commands::Commands) -> ScriptRunStateOwned {
    let served = commands.clone().served();
    let cx = person();
    let run = block_on(async {
        let new = NewScriptOwned {
            name: MaxLen::new(START_PAGE.name.to_owned()).expect("a name"),
            used_as: ScriptUse::Program,
            text: MaxLen::new(START_PAGE.text.to_owned()).expect("a text"),
        };
        let script = served.scripts().create(&cx, new).await.expect("it is made");
        let report = served.scripts().check(&cx, script).await.expect("it is checked");
        let spec = ScriptRunSpec {
            script,
            revision: report.revision,
            on: ScriptRunOn::Session,
            seen: Some(report.list),
        };
        served.scripts().run(&cx, spec).await.expect("it starts")
    });
    let from = Instant::now();
    loop {
        let status = block_on(served.scripts().status(&cx, run)).expect("the run is kept");
        if status.ended.is_some() {
            return status.state;
        }
        assert!(from.elapsed() < WAIT_MAX, "it ends in time: {status:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_page_checks_clean_and_calls_only_what_a_start_page_may() {
    let checked = Rhai.check(START_PAGE.text, ScriptUse::Program, &fake_table());
    assert!(checked.findings.is_empty(), "{:?}", checked.findings);
    assert!(!checked.calls.is_empty());
    for call in &checked.calls {
        let path = call.path.as_deref().unwrap_or_else(|| panic!("it names each command: {:?}", call.at));
        assert!(UNASKED.contains(&path), "it calls `{path}`");
    }
}

#[test]
fn the_page_makes_each_track_and_analysis_of_the_loop() {
    let played = Played::to(ROUND);
    check_same(&played.demo, &Demo::open(false), NUMBERS_OFF_MAX);
    let made = block_on(played.demo.served.session().analyses().list(&person())).expect("the analyses");
    let (mut filters, mut heat_maps, mut spectrograms) = (Vec::new(), Vec::new(), Vec::new());
    for info in made.iter() {
        match info {
            AnalysisInfoOwned::Filter(info) => filters.push(&info.settings),
            AnalysisInfoOwned::HeatMap(info) => heat_maps.push(&info.settings),
            AnalysisInfoOwned::Spectrogram(info) => spectrograms.push(info.settings),
            other => panic!("the loop has none of this: {other:?}"),
        }
    }
    assert_eq!(spectrograms, [SpectrogramSettings::DEFAULT]);
    let ours: Vec<_> = filters
        .iter()
        .map(|settings| {
            let label = settings.label.as_ref().map(|label| label.as_str().to_owned());
            (settings.filter.field.as_str().to_owned(), settings.filter.above, settings.filter.below, label)
        })
        .collect();
    let theirs: Vec<_> = sw_demo::can_filters()
        .into_iter()
        .map(|settings| (settings.filter.field, settings.filter.above, settings.filter.below, settings.label))
        .collect();
    assert_eq!(ours, theirs, "top to bottom");
    let [ours] = heat_maps.as_slice() else {
        panic!("one heat map: {heat_maps:?}")
    };
    let theirs = sw_demo::can_heat_map();
    assert_eq!((ours.window, ours.step), (theirs.window, theirs.step));
    assert_eq!((ours.field.as_str(), ours.origin, ours.width), (theirs.field.as_str(), theirs.origin, theirs.width));
    assert_eq!((ours.bins.get(), ours.pow10), (theirs.bins, 0));
    assert_eq!(ours.label.as_ref().map(|label| label.as_str()), theirs.label.as_deref());
    assert_eq!(ours.low_end_on_top, theirs.low_end_on_top);
}

#[test]
fn the_view_the_lanes_and_the_xy_view_are_those_of_the_loop_at_every_frame() {
    let played = Played::to(ROUND);
    let scenes = [TourPart::Word, TourPart::Sound, TourPart::Pwm, TourPart::Can].map(|part| nanos(stretch(part).from));
    // the first turn is at the start, which is no frame of the loop
    let first = played.calls.get(&0).expect("it moves the view at once");
    let lanes_of = |calls: &[Call]| {
        calls.iter().find(|call| call.path == "view.show").map(|show| match &args(show)[1] {
            Value::List(lanes) => lanes.len(),
            other => panic!("the lanes: {other:?}"),
        })
    };
    let mut lanes = lanes_of(first).expect("the lane of the word");
    let mut was_whole = false;
    for frame in LOOP.iter() {
        let calls = played.calls.get(&frame.at).map(Vec::as_slice).unwrap_or_default();
        let start = scenes.into_iter().rev().find(|start| *start <= frame.at).expect("the first is at 0");
        was_whole = check_moves((START_PAGE.name, calls), frame, (played.demo.from, start), was_whole);
        lanes = lanes_of(calls).unwrap_or(lanes);
        assert_eq!(lanes, frame.lanes, "at {} ms of the loop", frame.at / 1_000_000);
    }
    assert_eq!(played.times_of("view.show").len(), 6, "asked only when the lanes change");
    let xy = stretch(TourPart::Xy);
    let at_first = |from: i64| LOOP.iter().map(|frame| frame.at).find(|at| *at >= from).expect("a frame");
    assert_eq!(played.times_of("layouts.open_widget"), [at_first(nanos(xy.from))]);
    assert_eq!(played.times_of("layouts.close_widget"), [at_first(nanos(xy.to))]);
    let open = played.calls[&at_first(nanos(xy.from))].iter().find(|call| call.path == "layouts.open_widget");
    assert_eq!(args(open.expect("it opens"))[4], quantity("45 %"));
    let rest = nanos(stretch(TourPart::Can).to);
    assert!(played.times_of("view.glide").iter().all(|at| *at < rest), "the view stands between two rounds");
}

/// All rounds of a pass have room in the stage's limits only when the later ones make nothing.
#[test]
fn a_later_round_moves_the_view_and_makes_nothing() {
    let played = Played::to(SessionSpan::new(2 * ROUND.get()));
    let later: Vec<&Call> = played.calls.range(ROUND.get() + nanos(FRAME)..).flat_map(|(_, calls)| calls).collect();
    let made: Vec<_> = later.iter().filter(|call| !call.path.starts_with("view.") && !call.path.starts_with("layouts.")).collect();
    assert!(made.is_empty(), "{made:?}");
    assert_eq!(played.times_of("view.show").len(), 12, "the lanes come round again");
    assert_eq!(played.times_of("layouts.open_widget").len(), 2, "so does the XY view");
}
