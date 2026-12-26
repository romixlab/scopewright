//! The look of a track through the gate (SCR-12), in a language of the test's own: `say WORD` labels each item with the word,
//! any other text fails on line 3.

use crate::project::at;
use crate::{Bench, WALL_ZERO};
use eventfull_show_api::{ShownBatchOwned, ShownItemOwned, SummaryOwned};
use eventfull_view::Texts;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, TrackId, TrackRef};
use sw_capture::{EventsTrack, Tick, TrackHints};
use sw_commands::Listening;
use sw_decode_api::DecoderKind;
use sw_script::{Checked, Fault, FaultKind, Go, Host, Language, Limits, Look, MadeTrack, Samples, Table, Value};
use sw_script_api::{
    NewScriptOwned, ScriptId, ScriptRevision, ScriptRunOn, ScriptRunSpec, ScriptUse, Scripts as _, TextChangeOwned, TextPlace,
};
use sw_session_api::{History as _, LookStateOwned, Looks as _, Project as _, Session as _, SessionError, TrackLookInfoOwned};
use sw_settings::ScriptsSettings;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

/// Longest a test waits for an answer that has to come: only a broken test gets there.
const PATIENCE: Duration = Duration::from_secs(30);

type GoOn = Arc<dyn Fn() -> Go + Send + Sync>;

struct Says(String);

fn fault(message: &str) -> Fault {
    let at = Some(TextPlace { line: 3, column: 1 });
    Fault { kind: FaultKind::Script, at, message: message.to_owned() }
}

impl Look for Says {
    fn show(&mut self, items: Vec<Value>) -> Result<ShownBatchOwned, Fault> {
        let word = self.0.strip_prefix("say ").ok_or_else(|| fault("not a word it knows"))?;
        Ok(ShownBatchOwned { items: vec![ShownItemOwned::of(word); items.len()] })
    }

    fn summary(&mut self, _first: Vec<Value>, _count: Count<Item, u64>) -> Result<SummaryOwned, Fault> {
        Ok(SummaryOwned::default())
    }
}

/// The test's language of looks.
struct Words;

impl Language for Words {
    fn check(&self, _text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
        Checked::default()
    }

    fn run(&self, _text: &str, _host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        Ok(())
    }

    fn analyse(
        &self,
        _text: &str,
        _input: &Arc<dyn Samples>,
        _settings: &Value,
        _limits: &Limits,
        _go: GoOn,
    ) -> Result<Vec<MadeTrack>, Fault> {
        Ok(Vec::new())
    }

    fn decoder(&self, _name: &str, _text: &str, _limits: &Limits, _go: GoOn) -> Result<DecoderKind, Fault> {
        Err(fault("the tests have no decoder"))
    }

    fn look(&self, text: &str, _limits: &Limits, _go: GoOn) -> Result<Box<dyn Look>, Fault> {
        Ok(Box::new(Says(text.to_owned())))
    }
}

/// A bench whose scripts are texts of [Words], told of each answer.
struct Lab {
    bench: Bench,
    cx: CallContext,
    woken: Receiver<()>,
    _listening: Listening,
}

impl Lab {
    fn on(bench: Bench) -> Self {
        bench.commands.use_scripts(Arc::new(Words), ScriptsSettings::default());
        let (wake, woken) = channel();
        let wake = Mutex::new(wake);
        let listening = bench.commands.on_looks(Arc::new(move || {
            // the test may be over when the last one comes
            wake.lock().expect("no test panicked").send(()).ok();
        }));
        Self { bench, cx: Bench::person(), woken, _listening: listening }
    }

    async fn script(&self, used_as: ScriptUse, text: &str) -> ScriptId {
        let new = NewScriptOwned { name: short("gps"), used_as, text: short(text) };
        self.bench.served.scripts().create(&self.cx, new).await.expect("it is made")
    }

    async fn choose(&self, track: TrackId, script: ScriptId) -> Result<(), CallError<SessionError>> {
        self.bench.served.session().looks().choose(&self.cx, track, script).await
    }

    async fn all(&self) -> Vec<TrackLookInfoOwned> {
        self.bench.served.session().looks().list(&self.cx).await.expect("listed").into_inner()
    }

    /// The session's one look.
    async fn one(&self) -> TrackLookInfoOwned {
        let mut all = self.all().await;
        assert_eq!(all.len(), 1, "one look: {all:?}");
        all.remove(0)
    }

    /// What the lane of `at` shows of an item without fields, once its look answered.
    fn label(&self, at: TrackRef) -> String {
        let described = self.bench.commands.captures().store().described(at.run).expect("described");
        let decoders = self.bench.commands.lane_decoders();
        let def = described.track_by_id(at.track).expect("its track");
        let decoder = decoders.for_described_def(def, &described);
        let label = || {
            let mut texts = Texts::default();
            let start = texts.list_start();
            decoder.labels(&[], 0, &mut texts);
            texts.list(texts.list_since(start)).next().unwrap_or_default().to_owned()
        };
        label();
        while decoders.is_asking() {
            self.woken.recv_timeout(PATIENCE).expect("an answer");
        }
        label()
    }
}

fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("a short text")
}

fn refused<T>(reply: Result<T, CallError<SessionError>>) -> Option<SessionError> {
    match reply {
        Err(CallError::Api(error)) => Some(error),
        _ => None,
    }
}

/// A lane of one text, its run closed.
fn events(bench: &Bench) -> TrackRef {
    let captures = bench.commands.captures();
    let mut capture = captures.begin(1).expect("a run");
    let shape = EventsTrack {
        label: "fixes",
        dimensions: &[],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: "Text",
        item_wire: sw_items::WIRE,
        spans: false,
    };
    let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    writer.push(Tick(0), Tick(0), 0, &[]).expect("written");
    captures.show(capture.id()).expect("on its track");
    let at = TrackRef { run: capture.id(), track };
    drop(writer);
    capture.close().expect("closed");
    at
}

#[tokio::test(start_paused = true)]
async fn a_chosen_look_shows_the_lane_and_one_undo_takes_the_choice_back() {
    let lab = Lab::on(Bench::new());
    let lane = events(&lab.bench);
    let plain = lab.label(lane);
    let script = lab.script(ScriptUse::Look, "say fix").await;
    let before = lab.bench.commands.looks_revision();
    lab.choose(lane.track, script).await.expect("chosen");
    assert_ne!(lab.bench.commands.looks_revision(), before, "a timeline takes it");
    assert_eq!(lab.label(lane), "fix");
    let one = lab.one().await;
    assert_eq!((one.track, one.script, one.state), (lane.track, script, LookStateOwned::Shows));
    assert_eq!(one.name.as_ref().map(|name| name.as_str()), Some("gps"));
    let (offered, chosen) = lab.bench.commands.looks_for(lane.track);
    assert_eq!((offered.len(), chosen), (1, Some(script)), "its menu ticks it");

    lab.bench.served.session().history().undo(&lab.cx).await.expect("taken back");
    assert!(lab.all().await.is_empty(), "no look");
    assert_eq!(lab.label(lane), plain);
    lab.bench.served.session().history().redo(&lab.cx).await.expect("chosen again");
    assert_eq!(lab.label(lane), "fix");

    lab.bench.served.session().looks().clear(&lab.cx, lane.track).await.expect("cleared");
    assert_eq!(lab.label(lane), plain);
    let again = lab.bench.served.session().looks().clear(&lab.cx, lane.track).await;
    let lookup = LookupError::UnknownEntry;
    assert_eq!(refused(again), Some(SessionError::Lookup { lookup }), "nothing to clear");
}

#[tokio::test(start_paused = true)]
async fn a_choice_that_cannot_show_the_lane_is_refused() {
    let lab = Lab::on(Bench::new());
    let lane = events(&lab.bench);
    let look = lab.script(ScriptUse::Look, "say fix").await;
    let program = {
        let new = NewScriptOwned {
            name: short("sweep"),
            used_as: ScriptUse::Program,
            text: short("say fix"),
        };
        lab.bench.served.scripts().create(&lab.cx, new).await.expect("it is made")
    };
    assert_eq!(refused(lab.choose(lane.track, ScriptId(999)).await), Some(SessionError::UnknownScript));
    assert_eq!(refused(lab.choose(lane.track, program).await), Some(SessionError::NotALook));
    let lookup = LookupError::UnknownTrack;
    assert_eq!(refused(lab.choose(TrackId(1), look).await), Some(SessionError::Lookup { lookup }));
    let samples = crate::bursts::clicks(&lab.bench).await;
    assert_eq!(refused(lab.choose(samples.track, look).await), Some(SessionError::NoItems));
    assert!(lab.all().await.is_empty(), "none was chosen");
}

#[tokio::test(start_paused = true)]
async fn a_look_that_fails_says_its_line_until_its_text_changes() {
    let lab = Lab::on(Bench::new());
    let lane = events(&lab.bench);
    let plain = lab.label(lane);
    let script = lab.script(ScriptUse::Look, "nonsense").await;
    lab.choose(lane.track, script).await.expect("chosen");
    assert_eq!(lab.label(lane), plain, "the plain fields");
    let LookStateOwned::Failed { why } = lab.one().await.state else {
        panic!("it failed")
    };
    assert!(why.starts_with("line 3"), "{why:?}");

    let scripts = lab.bench.served.scripts();
    let base = scripts.get(&lab.cx, script).await.expect("it is there").info.revision;
    let before = lab.bench.commands.looks_revision();
    scripts
        .edit(&lab.cx, script, base, TextChangeOwned::Whole(short("say fix")))
        .await
        .expect("changed");
    assert_ne!(lab.bench.commands.looks_revision(), before, "a timeline takes the new text");
    assert_eq!(lab.label(lane), "fix");
    assert_eq!(lab.one().await.state, LookStateOwned::Shows);
}

#[tokio::test(start_paused = true)]
async fn a_look_of_another_person_waits_for_the_persons_first_run() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let file = kept.path().join("theirs.wwt");
    let theirs = Lab::on(Bench::on_files_at([9; 16], WALL_ZERO));
    let lane = events(&theirs.bench);
    let script = theirs.script(ScriptUse::Look, "say fix").await;
    theirs.choose(lane.track, script).await.expect("chosen");
    theirs.bench.served.session().project().save_as(&theirs.cx, at(&file)).await.expect("saved");

    let lab = Lab::on(Bench::on_files());
    lab.bench.served.session().open(&lab.cx, at(&file)).await.expect("opened");
    let waits = lab.one().await;
    assert_eq!((waits.track, waits.script), (lane.track, script), "the choice is kept with the project");
    let LookStateOwned::Waits { why } = waits.state else {
        panic!("it waits")
    };
    assert!(why.contains("first Run"), "{why:?}");
    assert_ne!(lab.label(lane), "fix", "it did not run");

    let spec = ScriptRunSpec {
        script,
        revision: ScriptRevision(1),
        on: ScriptRunOn::Session,
        seen: None,
    };
    // refused, as it is no program, but it ends the wait
    lab.bench.served.scripts().run(&lab.cx, spec).await.expect_err("a look is no program");
    assert_eq!(lab.label(lane), "fix");
}
