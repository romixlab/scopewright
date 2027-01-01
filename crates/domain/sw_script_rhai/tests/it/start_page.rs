//! A script that plays by itself on the start page (SCR-13): what it reaches there, what is refused as it runs, how much
//! it may take, and what the person keeps as their own page.

use crate::gate::{Bench, agent, person};
use futures_lite::future::block_on;
use std::sync::{Arc, Mutex};
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::Analyses as _;
use sw_api::sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_session_api::Session as _;
use sw_api::sw_view_api::View as _;
use sw_api_types::WidgetRefOwned;
use sw_commands::{STAGE_TILES_MAX, STAGE_TRACKS_MAX, StageShown, StageState, StageStop, StartKeeper, StartStage};
use sw_script::shipped::START_PAGE;
use sw_script_api::ScriptRunStateOwned;
use sw_script_api::{FindingOwned, Scripts as _, ScriptsError, Severity, Start as _, StartChoiceOwned, StartPageOwned, StartPlays};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// A track of its own with an XY view beside it, and then nothing more.
const SCENE: &str = r#"
let pace = #{ start: now(), period: q("1 kHz"), channels: 1 };
let made = capture.create_tracks(#{ tracks: [
    #{ name: "x", kind: "Series", unit: "V", sampled: pace },
    #{ name: "y", kind: "Series", unit: "V", sampled: pace },
] });
for track in made { capture.append_samples(track, [0.0, 1.0, 0.0], ()); }
let side = |track| #{ run: track.run, track: track.track, channel: 0 };
let beside = layouts.open_widget("xy-view", #{ Pair: #{ x: side.call(made[0]), y: side.call(made[1]) } }, "Beside", 1, q("40 %"));
layouts.tiles.arrange([#{ Enlarge: beside.tile }]);
sleep(q("1 h"));
"#;

/// Plays `text` on `bench`.
fn play(bench: &Bench, text: &str) -> StartStage {
    bench.commands.play_start_page(text.to_owned(), || {})
}

/// The stage once its script plays.
#[track_caller]
fn shown(bench: &Bench, stage: &StartStage) -> StageShown {
    bench.until(|| match stage.state() {
        StageState::Plays(shown) => Some(shown),
        StageState::Checks => None,
        StageState::Stopped(stop) => panic!("it plays: {stop:?}"),
    })
}

/// The first widget the script opened on the stage, once it did.
#[track_caller]
fn widget_of(bench: &Bench, stage: &StartStage, on: &StageShown) -> WidgetRefOwned {
    bench.until(|| {
        if let StageState::Stopped(stop) = stage.state() {
            panic!("it plays on: {stop:?}");
        }
        let root = on.desk.root()?;
        root.tiles().into_iter().find_map(|tile| on.desk.widget(tile))
    })
}

/// Why `text` stopped.
#[track_caller]
fn stopped(bench: &Bench, text: &str) -> StageStop {
    let stage = play(bench, text);
    bench.until(|| {
        // on screen, as in a window: one nobody sees is held
        stage.drawn();
        match stage.state() {
            StageState::Stopped(stop) => Some(stop),
            StageState::Checks | StageState::Plays(_) => None,
        }
    })
}

fn track_count(commands: &sw_commands::Commands) -> usize {
    let all = TrackFilterOwned { tape: None, source: None, name: None };
    let page = block_on(commands.clone().served().capture().tracks(&person(), all, None, 50)).expect("the tracks");
    page.tracks.iter().filter(|track| ["x", "y"].contains(&track.name.as_str())).count()
}

#[test]
fn a_scene_plays_on_a_session_of_its_own_and_nothing_of_it_reaches_the_persons() {
    let bench = Bench::new();
    let stage = play(&bench, SCENE);
    let on = shown(&bench, &stage);
    let xy = widget_of(&bench, &stage, &on);
    assert_eq!(xy.kind.as_str(), "xy-view");
    assert_eq!(track_count(&on.commands), 2, "both tracks are on the stage");
    assert_eq!(track_count(&bench.commands), 0, "the person's project has none of them");
    let widgets = block_on(bench.served.layouts().widgets(&person())).expect("the widgets");
    assert!(widgets.is_empty(), "no tile opened in the person's window: {widgets:?}");
    assert!(
        bench.commands.running_scripts(None).is_empty(),
        "it takes none of the places of the person's scripts"
    );
}

#[test]
fn the_page_to_begin_ones_own_from_passes_and_plays() {
    let bench = Bench::new();
    // as the app makes the script of it
    let text = format!("{}\n{}", sw_script::head::first_line(), sw_script::unasked::SAMPLE);
    let text = MaxLen::new(text).expect("short");
    let found = block_on(bench.served.scripts().start().check(&person(), text)).expect("it is checked");
    assert!(found.is_empty(), "the check has nothing to say of it: {found:?}");
    let stage = play(&bench, sw_script::unasked::SAMPLE);
    let on = shown(&bench, &stage);
    let samples = bench.until(|| {
        let all = TrackFilterOwned { tape: None, source: None, name: None };
        let page = block_on(on.commands.clone().served().capture().tracks(&person(), all, None, 50)).expect("the tracks");
        page.tracks.iter().find(|track| track.name.as_str() == "sine").map(|track| track.name.to_string())
    });
    assert_eq!(samples, "sine");
    let beside = widget_of(&bench, &stage, &on);
    assert_eq!(beside.kind.as_str(), "xy-view");
    assert!(matches!(stage.state(), StageState::Plays(_)));
}

#[test]
fn the_shipped_page_plays_on_the_stage_and_moves_its_view() {
    let bench = Bench::new();
    let stage = play(&bench, START_PAGE.text);
    let on = shown(&bench, &stage);
    let shows = bench.until(|| {
        stage.drawn();
        if let StageState::Stopped(stop) = stage.state() {
            panic!("it plays on: {stop:?}");
        }
        let view = block_on(on.commands.clone().served().view().get(&person())).expect("the view");
        (!view.visible.tracks.is_empty()).then(|| view.visible.tracks.len())
    });
    assert_eq!(shows, 1, "the lane of the word");
}

/// Moves the view over a track of its own, again and again.
const MOVES: &str = r#"
let start = now();
let pace = #{ start: start, period: q("1 kHz"), channels: 1 };
let line = capture.create_block_tracks(#{ tape: "Line", tracks: [#{ name: "line", holds: #{ Numbers: pace } }] });
loop {
    view.show(#{ start: now() - q("1 s"), end: now() }, line);
    sleep(q("20 ms"));
}
"#;

#[test]
fn a_page_moves_the_view_of_its_stage_also_after_the_person_did() {
    let bench = Bench::new();
    let stage = play(&bench, MOVES);
    let on = shown(&bench, &stage);
    let served = on.commands.clone().served();
    let moves = || {
        stage.drawn();
        if let StageState::Stopped(stop) = stage.state() {
            panic!("it plays on: {stop:?}");
        }
        let view = block_on(served.view().get(&person())).expect("the view");
        (view.visible.tracks.len() == 1).then_some(view.visible.range)
    };
    let first = bench.until(moves);
    bench.until(|| moves().filter(|range| *range != first));
    // as a scroll on the stage does
    block_on(served.view().take_over(&person())).expect("the person moves it");
    let there = bench.until(moves);
    bench.until(|| moves().filter(|range| *range != there));
}

/// A track of CAN frames and a filter over their identifiers, which need the app's API snapshots.
const FILTERS: &str = r#"
let bus = capture.create_block_tracks(#{ tape: "Bus", tracks: [#{ name: "bus", holds: #{ CanFrames: q("500 kBd") } }] })[0];
let filter = #{ field: "frame.id.Standard", above: 255.5, below: 271.5 };
session.analyses.start(bus, (), #{ Filter: #{ filter: filter, label: "first" } });
sleep(q("1 h"));
"#;

#[test]
fn a_page_filters_frames_by_their_identifiers() {
    let bench = Bench::new();
    bench.commands.set_snapshots(&crate::demo_data::SNAPSHOTS);
    let stage = play(&bench, FILTERS);
    let on = shown(&bench, &stage);
    bench.until(|| {
        stage.drawn();
        if let StageState::Stopped(stop) = stage.state() {
            panic!("it plays on: {stop:?}");
        }
        let served = on.commands.clone().served();
        let made = block_on(served.session().analyses().list(&person())).expect("the analyses");
        (made.len() == 1).then_some(())
    });
}

#[test]
fn a_paused_page_is_held_and_goes_on() {
    let bench = Bench::new();
    let stage = play(&bench, "loop { view.get(); sleep(q(\"20 ms\")); }");
    let on = shown(&bench, &stage);
    let served = on.commands.clone().served();
    let state = || {
        let runs = block_on(served.scripts().runs(&person())).expect("the runs");
        runs.first().map(|run| run.state.clone())
    };
    bench.until(|| state());
    stage.pause(true);
    bench.until(|| matches!(state(), Some(ScriptRunStateOwned::Paused)).then_some(()));
    stage.drawn();
    assert!(stage.is_paused(), "a page on screen stays paused");
    stage.pause(false);
    bench.until(|| (!matches!(state(), Some(ScriptRunStateOwned::Paused))).then_some(()));
}

#[test]
fn closing_the_page_ends_its_script_and_its_session() {
    let bench = Bench::new();
    let stage = play(&bench, SCENE);
    let on = shown(&bench, &stage);
    assert_eq!(on.commands.running_scripts(None).len(), 1);
    drop(stage);
    bench.until(|| on.commands.running_scripts(None).is_empty().then_some(()));
}

#[test]
fn a_command_that_is_not_listed_keeps_the_page_from_starting() {
    let bench = Bench::new();
    let before = bench.vbus_mode();
    let stop = stopped(&bench, "let a = 1;\npw0.plug.vbus_mode = \"ForceOff\";");
    assert_eq!(stop.at.map(|at| at.line), Some(2), "{stop:?}");
    assert_eq!(bench.vbus_mode(), before, "the dongle was not touched");
    let stop = stopped(&bench, "scripts.list();");
    assert!(stop.message.contains("is refused on a start page: it reaches other scripts"), "{stop:?}");
}

#[test]
fn a_name_made_as_the_script_runs_is_refused_then() {
    let bench = Bench::new();
    let stop = stopped(&bench, "\nlet f = Fn(\"un\" + \"do\");\nf.call(session.history);");
    assert!(stop.message.contains("`session.history.undo` is refused on a start page"), "{stop:?}");
}

#[test]
fn a_script_that_never_waits_is_stopped() {
    let bench = Bench::on_a_fast_clock();
    let stop = stopped(&bench, "let n = 0;\nloop { n += 1; }");
    assert!(!stop.message.is_empty(), "it says why: {stop:?}");
}

#[test]
fn a_page_has_room_for_so_many_tiles_and_tracks() {
    let bench = Bench::new();
    let stop = stopped(&bench, "loop { layouts.open_widget(\"timeline\", (), (), (), ()); }");
    assert!(stop.message.contains(&format!("at most {STAGE_TILES_MAX} tiles")), "{stop:?}");
    let stop = stopped(
        &bench,
        "let one = #{ name: \"a\", kind: \"Points\", unit: \"V\" };\nloop { capture.create_tracks(#{ tracks: [one, one, one, one] }); }",
    );
    assert!(stop.message.contains(&format!("at most {STAGE_TRACKS_MAX} tracks")), "{stop:?}");
}

#[test]
fn an_error_of_the_script_names_its_line() {
    let bench = Bench::new();
    let stop = stopped(&bench, "let a = [];\n\nprint(a[3]);");
    assert_eq!(stop.at.map(|at| at.line), Some(3), "{stop:?}");
}

/// Keeps the page in memory.
struct Kept(Mutex<StartPageOwned>);

impl Kept {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(StartPageOwned { plays: StartPlays::Shipped, own: None })))
    }
}

impl StartKeeper for Kept {
    fn page(&self) -> Result<StartPageOwned, Error> {
        Ok(self.0.lock().expect("no panic").clone())
    }

    fn keep(&self, page: StartChoiceOwned) -> Result<(), Error> {
        let mut kept = self.0.lock().expect("no panic");
        match page {
            StartChoiceOwned::Shipped => kept.plays = StartPlays::Shipped,
            StartChoiceOwned::Plain => kept.plays = StartPlays::Plain,
            StartChoiceOwned::Own(text) => *kept = StartPageOwned { plays: StartPlays::Own, own: Some(text) },
            StartChoiceOwned::Unknown(_) => return Err(Error::unavailable("unknown")),
        }
        Ok(())
    }
}

fn text(text: &str) -> MaxLen<String, { sw_script_api::SCRIPT_TEXT_MAX }> {
    MaxLen::new(text.to_owned()).expect("a short text")
}

#[test]
fn the_check_tells_what_is_refused_and_why() {
    let bench = Bench::new();
    let found = block_on(bench.served.scripts().start().check(&person(), text("view.get();\nsession.recent();"))).expect("it checks");
    let refused: Vec<&FindingOwned> = found.iter().filter(|finding| finding.severity == Severity::Error).collect();
    assert_eq!(refused.len(), 1, "{found:?}");
    assert_eq!(refused[0].error.at.map(|at| at.line), Some(2));
    assert!(refused[0].error.message.ends_with("it reaches another project"), "{refused:?}");
}

#[test]
fn the_person_alone_sets_the_page_and_only_one_that_passes() {
    let bench = Bench::new();
    bench.commands.use_start_keeper(Kept::new());
    let scripts = bench.served.scripts();
    let start = scripts.start();
    let own = || StartChoiceOwned::Own(text("view.get();"));
    let refused = block_on(start.set(&agent(), own())).expect_err("an agent sets no start page");
    assert!(matches!(refused, CallError::Denied(_)), "{refused:?}");
    let faulty = block_on(start.set(&person(), StartChoiceOwned::Own(text("scripts.list();")))).expect_err("it would be refused");
    assert!(matches!(faulty, CallError::Api(ScriptsError::Faulty { .. })), "{faulty:?}");
    assert_eq!(block_on(start.get(&person())).expect("readable").plays, StartPlays::Shipped, "nothing changed");
    block_on(start.set(&person(), own())).expect("it passes");
    block_on(start.set(&person(), StartChoiceOwned::Plain)).expect("there is a plain page");
    let kept = block_on(start.get(&person())).expect("readable");
    assert_eq!(kept.plays, StartPlays::Plain);
    assert_eq!(kept.own.as_ref().map(|own| own.as_ref()), Some("view.get();"), "the own text stays");
}

#[test]
fn a_text_tried_out_is_handed_to_the_window_once() {
    let bench = Bench::new();
    let scripts = bench.served.scripts();
    assert_eq!(bench.commands.start_tried(), None);
    block_on(scripts.start().try_out(&person(), text("view.get();"))).expect("it passes");
    let first = bench.commands.start_tried().expect("it is there");
    assert_eq!(first.text, "view.get();");
    block_on(scripts.start().try_out(&person(), text("view.get();"))).expect("it passes");
    assert_ne!(
        bench.commands.start_tried().map(|tried| tried.number),
        Some(first.number),
        "the same text again is another try"
    );
}

#[test]
fn an_app_that_keeps_no_settings_says_so() {
    let bench = Bench::new();
    let error = block_on(bench.served.scripts().start().get(&person())).expect_err("it has no keeper");
    assert!(format!("{error:?}").contains("keeps no start page"), "{error:?}");
}
