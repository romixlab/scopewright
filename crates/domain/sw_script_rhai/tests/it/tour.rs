//! The tour of the demo that comes with the app: its scripts call only what they may without a question, and move the view as
//! the loop of the start page does, at every frame of it, after a jump and at twice the speed.
//!
//! The scripts run on a [FakeHost] that tells them where the playhead is, so what they do depends on no clock. The loop is the
//! real one, stepped frame by frame.

use crate::entry_examples::{calls_of, field, map, text};
use std::path::Path;
use std::sync::{Arc, LazyLock};
use sw_api_types::SessionTime;
use sw_demo::{CAN_LABEL, Camera, Director, GPIO_LABEL, HEAT_MAP_LABEL, PWM_LABELS, TOUR, TourPart, TourStretch};
use sw_script::shipped::{SHIPPED, Shipped, TOUR_ALSO, TOUR_CAN, TOUR_MARK, TOUR_PWM, TOUR_SOUND, TOUR_WORD, TOUR_XY};
use sw_script::unasked::UNASKED;
use sw_script::{Args, Call, FakeHost, FaultKind, HostError, Language as _, Op, Steps, Value, fake_table};
use sw_script_api::ScriptUse;
use sw_script_rhai::Rhai;
use ww_quantity::parse_quantity;
use ww_si::{Micros, Nanos};
use ww_snapshots::Resolver;

/// The snapshots a build of this workspace sees, from its `Cargo.lock` only.
static SNAPSHOTS: LazyLock<Resolver> = LazyLock::new(|| Resolver::offline(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")));
/// A frame at 60 frames a second.
pub(crate) const FRAME: Micros<u32> = Micros::new(16_667);
/// Where the first scene of the demo begins on the timeline: not at 0, as on a clock that ran before.
const BASE: i64 = 100_000_000_000;
/// How far the view of a script may be from that of the loop: the rounding of a time to whole nanoseconds.
const ROUNDING: i64 = 2;
/// What the loop shows while a scene is recorded: 3 s, with the newest time at 80 % of them.
const FOLLOWS: (i64, i64) = (2_400_000_000, 600_000_000);
/// The room the timeline puts on each side of a range it is asked to show, as a share of it.
const ROOM: f64 = 0.05;
/// How long the glide to the whole recording takes.
const GLIDE: &str = "300 ms";

/// One frame of the loop.
pub(crate) struct Frame {
    /// Into the loop, in nanoseconds.
    pub(crate) at: i64,
    camera: Camera,
    /// The span the loop marks, from the start of the scene.
    mark: Option<(i64, i64)>,
    pub(crate) lanes: usize,
}

/// Every frame of the loop until its rest.
pub(crate) static LOOP: LazyLock<Vec<Frame>> = LazyLock::new(|| {
    let mut director = Director::new(Some(&SNAPSHOTS));
    let end = TOUR.iter().map(|part| part.to).max().expect("the tour has parts");
    let mut frames = Vec::new();
    loop {
        director.advance(FRAME).expect("the demo writes its scene");
        if director.at() >= end {
            return frames;
        }
        frames.push(Frame {
            at: nanos(director.at()),
            camera: director.camera(),
            mark: director.mark().map(|span| (span.start().0, span.end().0)),
            lanes: director.lanes().len(),
        });
    }
});

pub(crate) fn nanos(at: Micros<u32>) -> i64 {
    i64::from(at.get()) * 1_000
}

fn time(at: i64) -> Value {
    Value::Time(SessionTime::new(Nanos::new(at)))
}

pub(crate) fn quantity(of: &str) -> Value {
    Value::quantity(parse_quantity(of, None).expect("a quantity"))
}

pub(crate) fn stretch(part: TourPart) -> TourStretch {
    TOUR.into_iter().find(|stretch| stretch.part == part).expect("a part of the tour")
}

/// The frames of the loop within `part`.
fn frames_of(part: TourPart) -> Vec<&'static Frame> {
    let TourStretch { from, to, .. } = stretch(part);
    LOOP.iter().filter(|frame| (nanos(from)..nanos(to)).contains(&frame.at)).collect()
}

/// What `scripts.entries.here` answers over `part` with the playhead at `at` of the loop.
fn here(part: TourPart, at: i64, is_playing: bool) -> Value {
    let TourStretch { from, to, .. } = stretch(part);
    let range = map([("start", time(BASE + nanos(from))), ("end", time(BASE + nanos(to)))]);
    map([
        ("place", map([("Stretch", range)])),
        ("playhead", time(BASE + at)),
        ("is_playing", Value::Flag(is_playing)),
    ])
}

/// A page of the tracks of the demo under the names the app gives them, each with its name as its id.
fn tracks() -> Value {
    let mut names: Vec<String> = [GPIO_LABEL, "Sound", "Sound spectrogram"]
        .into_iter()
        .chain(PWM_LABELS)
        .map(str::to_owned)
        .collect();
    names.push(CAN_LABEL.to_owned());
    names.extend(sw_demo::can_filters().into_iter().filter_map(|settings| settings.label));
    names.push(HEAT_MAP_LABEL.to_owned());
    let track = |name: &String| {
        let id = map([("run", text(name)), ("track", text("1"))]);
        map([("name", text(name)), ("track", id)])
    };
    map([("tracks", Value::List(names.iter().map(track).collect())), ("next", Value::Unit)])
}

/// What `script` over `part` calls at each of the places `heads` of the playhead, in order.
fn calls_at(script: Shipped, part: TourPart, heads: &[(i64, bool)]) -> Vec<Vec<Call>> {
    let host = Arc::new(FakeHost::default());
    host.answer("capture.tracks", Ok(tracks()));
    host.answer("scripts.entries.here", Ok(here(part, nanos(stretch(part).from), true)));
    for (at, is_playing) in heads {
        host.answer("scripts.entries.here", Ok(here(part, *at, *is_playing)));
    }
    host.answer("scripts.entries.here", Err(HostError::Stopped));
    let fault = crate::run(script.text, &host).expect_err("it goes on until play stops it");
    assert_eq!(fault.kind, FaultKind::Stopped, "{}: {}", script.name, fault.message);
    let calls = host.calls();
    let by_place = calls.split(|call| call.path == "scripts.entries.here").map(<[Call]>::to_vec);
    // what it calls before it asks at all, and before the first place
    let told: Vec<_> = by_place.skip(2).take(heads.len()).collect();
    assert_eq!(told.len(), heads.len(), "{}", script.name);
    told
}

pub(crate) fn args(call: &Call) -> &[Value] {
    match &call.op {
        Op::Call(Args::Positional(args)) => args,
        other => panic!("a call with its arguments in order: {other:?}"),
    }
}

/// The start and end of the range `value`.
fn range(value: &Value) -> (i64, i64) {
    let at = |name| match field(value, name) {
        Value::Time(at) => at.raw(),
        other => panic!("a time: {other:?}"),
    };
    (at("start"), at("end"))
}

/// The range a script asks for so that the timeline shows the last 3 s around `at`, as the loop does.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "nanoseconds of the loop, below 2^53"
)]
fn follows(at: i64) -> (i64, i64) {
    let length = (FOLLOWS.0 + FOLLOWS.1) as f64;
    let room = (length * ROOM / (1.0 + 2.0 * ROOM)).round() as i64;
    (at - FOLLOWS.0 + room, at + FOLLOWS.1 - room)
}

/// Checks that `script` moves the view over `part` as the loop does when the playhead goes to each of `frames` in turn.
#[track_caller]
fn check_follows_the_loop(script: Shipped, part: TourPart, frames: &[&Frame]) {
    let start = nanos(stretch(part).from);
    let heads: Vec<_> = frames.iter().map(|frame| (frame.at, true)).collect();
    let mut was_whole = false;
    for (frame, calls) in frames.iter().zip(calls_at(script, part, &heads)) {
        was_whole = check_moves((script.name, &calls), frame, (BASE, start), was_whole);
    }
}

/// Checks that `calls`, which the script `name` makes at `frame` of the loop, move the view as the loop does there; whether it
/// shows a whole recording then, `was_whole` whether it did at the frame before. The loop begins at `base`, and the scene shown
/// `start` later.
#[track_caller]
pub(crate) fn check_moves((name, calls): (&str, &[Call]), frame: &Frame, (base, start): (i64, i64), was_whole: bool) -> bool {
    let glides: Vec<_> = calls.iter().filter(|call| call.path == "view.glide").map(args).collect();
    let (expected, during, is_whole) = match frame.camera {
        Camera::Follow => (follows(frame.at - start), "0 ms", false),
        Camera::Show(span) => ((span.start().0, span.end().0), "0 ms", false),
        Camera::Fit(span) => ((span.start().0, span.end().0), GLIDE, true),
    };
    let at = format!("{name} at {} ms of the loop", frame.at / 1_000_000);
    if is_whole && was_whole {
        assert!(glides.is_empty(), "{at}: it glides on");
        return true;
    }
    let [glide] = glides.as_slice() else {
        panic!("{at}: one move, not {glides:?}")
    };
    let (from, to) = range(&glide[0]);
    let (from, to) = (from - base - start, to - base - start);
    let is_near = (from - expected.0).abs() <= ROUNDING && (to - expected.1).abs() <= ROUNDING;
    assert!(is_near, "{at}: {from} to {to}, not {expected:?}");
    assert_eq!(glide[1], quantity(during), "{at}");
    is_whole
}

/// The scripts that move the view, each with its part.
const CAMERAS: [(Shipped, TourPart); 4] = [
    (TOUR_WORD, TourPart::Word),
    (TOUR_SOUND, TourPart::Sound),
    (TOUR_PWM, TourPart::Pwm),
    (TOUR_CAN, TourPart::Can),
];

#[test]
fn the_shipped_scripts_check_clean_and_call_only_what_is_listed() {
    let table = fake_table();
    for script in SHIPPED {
        let checked = Rhai.check(script.text, ScriptUse::Program, &table);
        assert!(checked.findings.is_empty(), "{}: {:?}", script.name, checked.findings);
        assert!(!checked.calls.is_empty(), "{} calls something", script.name);
        for call in &checked.calls {
            let path = call.path.as_deref().unwrap_or_else(|| panic!("{} names each command: {:?}", script.name, call.at));
            assert!(UNASKED.contains(&path) || TOUR_ALSO.contains(&path), "{} calls `{path}`", script.name);
        }
    }
}

#[test]
fn the_view_is_that_of_the_loop_at_every_frame() {
    for (script, part) in CAMERAS {
        check_follows_the_loop(script, part, &frames_of(part));
    }
}

#[test]
fn the_view_is_that_of_the_loop_at_twice_the_speed() {
    for (script, part) in CAMERAS {
        let frames: Vec<_> = frames_of(part).into_iter().step_by(2).collect();
        check_follows_the_loop(script, part, &frames);
    }
}

#[test]
fn the_view_is_that_of_the_loop_after_a_jump_back_and_forward() {
    for (script, part) in CAMERAS {
        let frames = frames_of(part);
        let place = |percent: usize| frames[(frames.len() - 1) * percent / 100];
        // into the glide to the whole recording too, from before it and from after it
        let whole = frames.iter().position(|frame| matches!(frame.camera, Camera::Fit(_)));
        let whole = whole.map_or_else(|| place(50), |at| frames[at + 3]);
        let order = [place(70), place(5), whole, place(95), whole, place(20), place(99), place(0)];
        check_follows_the_loop(script, part, &order);
    }
}

#[test]
fn the_view_stands_while_play_rests() {
    for (script, part) in CAMERAS {
        let at = frames_of(part)[40].at;
        let calls = calls_at(script, part, &[(at, true), (at, false), (at, false), (at, true)]);
        let moves: Vec<_> = calls.iter().map(|calls| calls.iter().filter(|call| call.path == "view.glide").count()).collect();
        assert_eq!(moves, [1, 0, 0, 1], "{}", script.name);
    }
}

#[test]
fn a_view_the_person_took_ends_no_script() {
    let host = Arc::new(FakeHost::default());
    host.answer("capture.tracks", Ok(tracks()));
    for _ in 0..3 {
        host.answer("scripts.entries.here", Ok(here(TourPart::Pwm, nanos(stretch(TourPart::Pwm).from), true)));
    }
    host.answer("scripts.entries.here", Err(HostError::Stopped));
    host.answer("view.show", Err(HostError::Failed("the person moved the view".to_owned())));
    let fault = crate::run(TOUR_PWM.text, &host).expect_err("it goes on until play stops it");
    assert_eq!(fault.kind, FaultKind::Stopped, "{}", fault.message);
    assert_eq!(calls_of(&host, "view.show").len(), 2, "it asks again");
}

#[test]
fn the_lanes_in_view_are_those_of_the_scene() {
    for (script, part) in CAMERAS {
        let frames = frames_of(part);
        let heads: Vec<_> = frames.iter().map(|frame| (frame.at, true)).collect();
        let mut shown = 0;
        let mut times = 0;
        for (frame, calls) in frames.iter().zip(calls_at(script, part, &heads)) {
            for show in calls.iter().filter(|call| call.path == "view.show").map(args) {
                let Value::List(lanes) = &show[1] else {
                    panic!("the lanes: {show:?}")
                };
                shown = lanes.len();
                times += 1;
            }
            // the project has the spectrogram from the start; the loop computes it once the sound is there
            let lanes = if part == TourPart::Sound { 2 } else { frame.lanes };
            assert_eq!(shown, lanes, "{} at {} ms of the loop", script.name, frame.at / 1_000_000);
        }
        assert_eq!(times, if part == TourPart::Can { 2 } else { 1 }, "{}: asked only when they change", script.name);
    }
}

/// A selection as `view.get` answers it.
fn selected(range: Value) -> Value {
    let selection = map([
        ("items", Value::List(Vec::new())),
        ("range", range),
        ("tracks", Value::List(Vec::new())),
    ]);
    map([("selection", selection)])
}

/// The ranges `view.select` was called with by the mark's script, when `view.get` answers `answers`.
fn marks(answers: Vec<Value>) -> Vec<Value> {
    let host = Arc::new(FakeHost::default());
    host.answer("scripts.entries.here", Ok(here(TourPart::Mark, nanos(stretch(TourPart::Mark).from), true)));
    for answer in answers {
        host.answer("view.get", Ok(answer));
    }
    // enough to reach the wait at its end, where play would stop it
    host.stop_after(Steps::new(10_000));
    let fault = crate::run(TOUR_MARK.text, &host).expect_err("it holds until it is stopped");
    assert_eq!(fault.kind, FaultKind::Stopped, "{}", fault.message);
    calls_of(&host, "view.select").iter().map(|args| field(&args[0], "range")).collect()
}

#[test]
fn the_mark_is_that_of_the_loop_and_goes_with_its_stretch() {
    let TourStretch { from, to, .. } = stretch(TourPart::Mark);
    for frame in LOOP.iter() {
        let is_inside = (nanos(from)..nanos(to)).contains(&frame.at);
        assert_eq!(frame.mark.is_some(), is_inside, "at {} ms of the loop", frame.at / 1_000_000);
    }
    let (start, end) = LOOP.iter().find_map(|frame| frame.mark).expect("the loop marks a column");
    let ours = map([("start", time(BASE + start)), ("end", time(BASE + end))]);
    let made = marks(vec![selected(Value::Unit), selected(ours)]);
    assert_eq!(made.len(), 2, "it marks and takes the mark back: {made:?}");
    // field by field: Rhai sorts the fields of a map by name
    assert_eq!(range(&made[0]), (BASE + start, BASE + end));
    assert_eq!(made[1], Value::Unit);
}

#[test]
fn what_the_person_selected_stays() {
    let theirs = map([("start", time(5)), ("end", time(9))]);
    assert!(marks(vec![selected(theirs.clone())]).is_empty(), "selected before the tour");
    let made = marks(vec![selected(Value::Unit), selected(theirs)]);
    assert_eq!(made.len(), 1, "selected while the mark was there: {made:?}");
}

/// The host of the XY view's script, the widgets `open` in the layout.
fn xy_host(open: Vec<Value>) -> Arc<FakeHost> {
    let host = Arc::new(FakeHost::default());
    host.answer("layouts.widgets", Ok(Value::List(open)));
    for _ in 0..2 {
        host.answer("capture.tracks", Ok(tracks()));
    }
    host.answer("layouts.open_widget", Ok(map([("widget", text("the view")), ("tile", Value::Unit)])));
    host.stop_after(Steps::new(20_000));
    let fault = crate::run(TOUR_XY.text, &host).expect_err("it holds until it is stopped");
    assert_eq!(fault.kind, FaultKind::Stopped, "{}", fault.message);
    host
}

#[test]
fn the_xy_view_opens_beside_the_timeline_and_closes_with_its_stretch() {
    let host = xy_host(Vec::new());
    let side = |name: &str| map([("channel", Value::Integer(0)), ("run", text(name)), ("track", text("1"))]);
    let pair = map([("Pair", map([("x", side(PWM_LABELS[1])), ("y", side(PWM_LABELS[3]))]))]);
    let opened = calls_of(&host, "layouts.open_widget");
    assert_eq!(opened, [[text("xy-view"), pair, text("Beside"), Value::Unit, quantity("45 %")]]);
    // the list of tiles has those of other projects too, and none of them tells the script which project is its own
    assert!(calls_of(&host, "layouts.tiles.get").is_empty(), "it names no tile");
    assert_eq!(calls_of(&host, "layouts.close_widget"), [[text("the view")]]);
}

#[test]
fn an_xy_view_of_the_persons_stays() {
    let host = xy_host(vec![map([("kind", text("xy-view"))])]);
    assert!(calls_of(&host, "layouts.open_widget").is_empty());
    assert!(calls_of(&host, "layouts.close_widget").is_empty());
}
