//! The tour of the demo as scripts (SCR-13), with the setting `start.script_tour` on: a script over each part of it on the
//! timeline, which plays without a question and is nobody's edit. With the setting off the demo is as it was.

use crate::Bench;
use crate::entries_stretch::Stays;
use crate::rate::SNAPSHOTS;
use crate::scripts::person;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api_types::SessionTime;
use sw_layouts_api::Layouts as _;
use sw_script::shipped::{SHIPPED, TOUR_WORD};
use sw_script_api::entries::Entries as _;
use sw_script_api::{EntryPlace, ScriptEntryInfoOwned, ScriptEntryStateOwned, ScriptId, Scripts as _};
use sw_session_api::{History as _, Session as _, Tapes as _};
use sw_settings::project_keys::Base;
use sw_settings::{ScriptsSettings, Settings};
use sw_view_api::{PlayCourse, PlayTold, View as _};
use ww_si::Nanos;

/// How long a test waits for a run, which has a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);
/// How long the test plays on before each jump: more starts within a second than the track allows switch its entries off.
const PLAYS_ON: Duration = Duration::from_secs(1);
/// Most steps the person's undo takes back in a demo just opened: its analyses.
const UNDO_MAX: usize = 50;

/// A bench with the demo open, its tour as scripts or not.
async fn demo(script_tour: bool) -> Bench {
    let bench = Bench::new();
    let mut settings = Settings::default();
    settings.start.script_tour = script_tour;
    bench.commands.use_settings(Base::new(settings, &[]));
    bench.commands.set_snapshots(&SNAPSHOTS);
    bench.commands.set_widget_kinds([sw_jobs::xy::XY_VIEW.to_owned()]);
    bench.commands.use_scripts(Arc::new(Stays::default()), ScriptsSettings::default());
    bench.served.session().demo(&Bench::person()).await.expect("the demo opens");
    bench
}

fn entries(bench: &Bench) -> Vec<ScriptEntryInfoOwned> {
    bench.commands.script_entries().entries.into_inner()
}

/// Where each scene's run starts, in milliseconds after the first.
async fn scenes(bench: &Bench) -> Vec<i64> {
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("readable");
    let starts: Vec<i64> = tapes.iter().map(|tape| tape.runs[0].start.raw()).collect();
    starts.iter().map(|start| (start - starts[0]) / 1_000_000).collect()
}

async fn has_xy(bench: &Bench) -> bool {
    let widgets = bench.served.layouts().widgets(&Bench::person()).await.expect("readable");
    widgets.iter().any(|widget| widget.kind.as_str() == sw_jobs::xy::XY_VIEW)
}

/// Where the tour begins on the timeline.
fn start(bench: &Bench) -> SessionTime {
    match entries(bench).first().expect("the tour is there").place {
        Some(EntryPlace::Stretch(range)) => range.start,
        other => panic!("over a stretch: {other:?}"),
    }
}

/// The person's window tells that it plays from `at` milliseconds into the tour, `speed` times as fast.
async fn plays(bench: &Bench, at: i64, speed: i8) {
    let course = PlayCourse {
        at: SessionTime::new(Nanos::new(start(bench).raw() + at * 1_000_000)),
        when: bench.commands.now(),
        speed,
        looped: None,
        until: None,
        asked_by: None,
    };
    let told = bench.served.view().set_play(&Bench::person(), PlayTold::Playing(course)).await;
    told.expect("the window tells it");
}

/// The names of the scripts that run now.
fn running(bench: &Bench) -> Vec<String> {
    let runs = |entry: &ScriptEntryInfoOwned| matches!(entry.state, ScriptEntryStateOwned::Running(_));
    let named = entries(bench).into_iter().filter(runs).filter_map(|entry| entry.name);
    named.map(|name| name.as_str().to_owned()).collect()
}

/// Waits until the scripts that run are those of `names`.
async fn runs(bench: &Bench, names: &[&str]) {
    let from = Instant::now();
    while running(bench) != names {
        assert!(from.elapsed() < WAIT_MAX, "{names:?}, not {:?}", entries(bench));
        // a run has a thread of its own, and the clock of the test stands but for this
        std::thread::sleep(Duration::from_millis(1));
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_demo_has_its_tour_on_the_timeline_when_the_setting_says_so() {
    let bench = demo(true).await;
    assert_eq!(scenes(&bench).await, [0, 17_000, 29_000, 42_000], "the scenes lie as in the loop");
    let from = start(&bench).raw();
    let told: Vec<_> = entries(&bench)
        .iter()
        .map(|entry| {
            let Some(EntryPlace::Stretch(range)) = entry.place else {
                panic!("over a stretch: {entry:?}")
            };
            let ms = |at: SessionTime| (at.raw() - from) / 1_000_000;
            assert!(entry.is_on, "{entry:?}");
            (
                entry.name.as_ref().expect("its script is there").as_str().to_owned(),
                ms(range.start),
                ms(range.end),
            )
        })
        .collect();
    let expected = [
        ("tour word", 0, 17_000),
        ("tour mark", 7_500, 11_400),
        ("tour sound", 17_000, 29_000),
        ("tour PWM", 29_000, 42_000),
        ("tour XY view", 29_000, 42_000),
        ("tour CAN", 42_000, 57_000),
    ];
    assert_eq!(told, expected.map(|(name, from, to)| (name.to_owned(), from, to)));
    assert!(!has_xy(&bench).await, "the view opens in its stretch");
    for script in person(&bench).list().await {
        let text = person(&bench).get(script.script).await.text;
        let came = SHIPPED.iter().find(|shipped| shipped.name == script.name.as_str()).expect("one of the app's");
        assert_eq!(text.as_str(), came.text, "{}", came.name);
    }
}

#[tokio::test(start_paused = true)]
async fn the_demo_is_as_it_was_while_the_setting_is_off() {
    let bench = demo(false).await;
    assert!(entries(&bench).is_empty());
    assert!(person(&bench).list().await.is_empty());
    assert!(has_xy(&bench).await);
    let gaps_and_lengths: i64 = scenes(&bench).await[3];
    assert!(gaps_and_lengths < 29_000, "the scenes lie a second apart: {gaps_and_lengths}");
}

#[tokio::test(start_paused = true)]
async fn the_tour_plays_without_a_question_after_jumps_and_at_twice_the_speed() {
    let bench = demo(true).await;
    let cx = Bench::person();
    assert!(
        bench.served.scripts().entries().check(&cx).await.expect("read").is_agreed,
        "no card before the first play"
    );
    for speed in [1, 2] {
        for (at, names) in [
            (8_000, ["tour word", "tour mark"].as_slice()),
            (43_000, ["tour CAN"].as_slice()),
            (30_000, ["tour PWM", "tour XY view"].as_slice()),
            (18_000, ["tour sound"].as_slice()),
        ] {
            plays(&bench, at, speed).await;
            runs(&bench, names).await;
            tokio::time::sleep(PLAYS_ON).await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_tour_script_with_a_letter_changed_asks_and_the_others_do_not() {
    let bench = demo(true).await;
    let word = entries(&bench).first().expect("the tour is there").script;
    let changed = TOUR_WORD.text.replacen("dive = 9.0", "dive = 8.0", 1);
    assert_ne!(changed, TOUR_WORD.text);
    person(&bench).edit(word, &changed).await;
    let cx = Bench::person();
    assert!(!bench.served.scripts().entries().check(&cx).await.expect("read").is_agreed);
    plays(&bench, 8_000, 1).await;
    runs(&bench, &["tour mark"]).await;
    // as it came again, it plays again
    person(&bench).edit(word, TOUR_WORD.text).await;
    assert!(bench.served.scripts().entries().check(&cx).await.expect("read").is_agreed);
}

#[tokio::test(start_paused = true)]
async fn the_persons_undo_does_not_meet_the_tour() {
    let bench = demo(true).await;
    let cx = Bench::person();
    let mut undone = 0;
    while bench.served.session().history().undo(&cx).await.is_ok() {
        undone += 1;
        assert!(undone < UNDO_MAX, "there is an end to it");
    }
    assert_eq!(entries(&bench).len(), sw_demo::TOUR.len());
    let scripts: Vec<ScriptId> = person(&bench).list().await.iter().map(|script| script.script).collect();
    assert_eq!(scripts.len(), SHIPPED.len());
}
