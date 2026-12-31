//! The tour of the demo as scripts (SCR-13), with the setting `start.script_tour` on: a script over each part of it on the
//! timeline, which plays without a question and is nobody's edit. With the setting off the demo is as it was.

use crate::Bench;
use crate::entries_stretch::Stays;
use crate::rate::SNAPSHOTS;
use crate::scripts::person;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TimeRange};
use sw_decode_api::DecoderKind;
use sw_layouts_api::Layouts as _;
use sw_script::shipped::{DEMO_DATA, SHIPPED, TOUR_WORD};
use sw_script::{Checked, Fault, Go, Host, Language, Limits, MadeTrack, Samples, Table, Value};
use sw_script_api::entries::Entries as _;
use sw_script_api::{EntryPlace, ScriptEntryChangeOwned, ScriptEntryInfoOwned, ScriptEntryStateOwned, ScriptId, ScriptUse, Scripts as _};
use sw_script_rhai::Rhai;
use sw_session_api::{History as _, JobStateOwned, Jobs as _, Session as _, Tapes as _};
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

/// The tests' language, whose scripts run until they are stopped; the one that makes the demo's data runs as it does in the app.
struct Tour(Stays);

impl Language for Tour {
    fn check(&self, text: &str, used_as: ScriptUse, table: &Table) -> Checked {
        self.0.check(text, used_as, table)
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, limits: &Limits) -> Result<(), Fault> {
        // each run of it names the scene it makes in a line of its own; the line that says what it does stays
        let is_data = text.lines().nth(1) == DEMO_DATA.text.lines().nth(1);
        let language: &dyn Language = if is_data { &Rhai } else { &self.0 };
        language.run(text, host, limits)
    }

    fn analyse(
        &self,
        text: &str,
        input: &Arc<dyn Samples>,
        settings: &Value,
        limits: &Limits,
        go: Arc<dyn Fn() -> Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault> {
        self.0.analyse(text, input, settings, limits, go)
    }

    fn decoder(&self, name: &str, text: &str, limits: &Limits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        self.0.decoder(name, text, limits, go)
    }
}

/// A bench with the demo open, its tour as scripts or not.
async fn demo(script_tour: bool) -> Bench {
    let bench = closed(script_tour, Arc::new(Tour(Stays::default())));
    // the script that makes the data has a thread of its own: the test's clock would run ahead of it to its time limit
    tokio::time::resume();
    bench.served.session().demo(&Bench::person(), None).await.expect("the demo opens");
    tokio::time::pause();
    bench
}

/// A bench that has the demo's tour as scripts of `language` or not, before the demo opens.
fn closed(script_tour: bool, language: Arc<dyn Language>) -> Bench {
    let bench = Bench::new();
    let mut settings = Settings::default();
    settings.start.script_tour = script_tour;
    bench.commands.use_settings(Base::new(settings, &[]));
    bench.commands.set_snapshots(&SNAPSHOTS);
    bench.commands.set_widget_kinds([sw_jobs::xy::XY_VIEW.to_owned()]);
    bench.commands.use_scripts(language, ScriptsSettings::default());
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

/// Each script's name and text, and each entry's script and stretch.
async fn tour_of(bench: &Bench) -> (Vec<(String, String)>, Vec<(ScriptId, Option<EntryPlace>)>) {
    let mut scripts = Vec::new();
    for script in person(bench).list().await {
        let text = person(bench).get(script.script).await.text;
        scripts.push((script.name.as_str().to_owned(), text.as_str().to_owned()));
    }
    scripts.sort();
    let mut places: Vec<_> = entries(bench).into_iter().map(|entry| (entry.script, entry.place)).collect();
    places.sort_by_key(|(script, _)| script.0);
    (scripts, places)
}

/// What a person changed, renamed, moved and took out comes back; a script of their own stays, and undo takes a step back.
#[tokio::test(start_paused = true)]
async fn a_reset_brings_the_shipped_scripts_and_their_places_back() {
    let bench = demo(true).await;
    let cx = Bench::person();
    let came = tour_of(&bench).await;
    let (first, last) = {
        let entries = entries(&bench);
        (
            entries.first().expect("the tour is there").clone(),
            entries.last().expect("the tour is there").clone(),
        )
    };
    person(&bench).edit(first.script, "changed").await;
    let own = person(&bench).program("the person's own").await;
    let scripts = bench.served.scripts();
    scripts.rename(&cx, last.script, crate::scripts::text("another name")).await.expect("renamed");
    let to = SessionTime::new(Nanos::new(start(&bench).raw() + 1_000_000));
    let change = ScriptEntryChangeOwned::Move(EntryPlace::Stretch(TimeRange { start: start(&bench), end: to }));
    scripts.entries().change(&cx, first.entry, first.version, change).await.expect("moved");
    let taken = ww_api::prelude::MaxLen::new(vec![last.entry]).expect("one");
    scripts.entries().remove(&cx, taken).await.expect("taken out");

    bench.served.session().reset_demo(&cx).await.expect("it is the demo");
    person(&bench).get(own).await;
    person(&bench).remove(own).await.expect("the person's own is there still");
    assert_eq!(tour_of(&bench).await, came);
    assert!(
        scripts.entries().check(&cx).await.expect("read").is_agreed,
        "as it came, it plays without a question"
    );

    bench.served.session().history().undo(&cx).await.expect("the person's own is back");
    bench.served.session().history().undo(&cx).await.expect("a step of the reset");
    assert_ne!(tour_of(&bench).await.1, came.1, "the entry put back last is gone again");
}

#[tokio::test(start_paused = true)]
async fn a_project_that_is_no_demo_with_a_tour_is_not_reset() {
    let bench = Bench::new();
    let session = bench.served.session();
    let refused = session.reset_demo(&Bench::person()).await.expect_err("an empty project").to_string();
    assert!(refused.contains("start.script_tour"), "{refused}");
    assert!(bench.commands.tour_demos().is_empty());
    let bench = demo(false).await;
    assert!(bench.served.session().reset_demo(&Bench::person()).await.is_err(), "its tour is no script");
    let bench = demo(true).await;
    assert_eq!(bench.commands.tour_demos(), [bench.commands.focused()]);
}

/// The work is a job of the project the person is on; cancelled, that project is in front still and no demo is open.
#[tokio::test(start_paused = true)]
async fn making_the_data_is_a_job_that_a_person_can_cancel() {
    // nothing ends its scripts but a stop
    let bench = closed(true, Arc::new(Stays::default()));
    let cx = Bench::person();
    let left = bench.commands.focused();
    let session = bench.served.session();
    tokio::time::resume();
    let cancels = async {
        let from = Instant::now();
        loop {
            let jobs = session.jobs().list(&cx).await.expect("readable");
            if let Some(job) = jobs.iter().find(|job| job.path.as_str() == "session.demo") {
                session.jobs().cancel(&cx, job.id).await.expect("the person's own");
                return job.id;
            }
            assert!(from.elapsed() < WAIT_MAX, "the job is listed");
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    let (opened, job) = tokio::join!(session.demo(&cx, None), cancels);
    tokio::time::pause();
    opened.expect_err("it was cancelled");
    assert_eq!(session.jobs().one(&cx, job).await.expect("kept").state, JobStateOwned::Cancelled);
    assert_eq!(bench.commands.focused(), left);
    assert_eq!(session.list(&cx).await.expect("readable").len(), 1, "the demo that was begun is gone");
}
