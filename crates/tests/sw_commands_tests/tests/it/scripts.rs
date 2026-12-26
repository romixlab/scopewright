//! Scripts through the gate (SCR-1): kept with the project, edited by a person and an agent, and who may run what.

use crate::project::at;
use crate::{Bench, TokioTasks};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{ActorId, AnswerOwned, Effects};
use sw_commands::SESSION;
use sw_decode_api::DecoderKind;
use sw_script::{Checked, Fault, FaultKind, Go, Host, Language, Limits, MadeTrack, Named, Samples, Table, Value};
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, ScriptId, ScriptInfoOwned, ScriptRevision, ScriptRunId, ScriptRunOn, ScriptRunSpec, ScriptTextOwned,
    ScriptUse, Scripts as _, ScriptsError, TextChangeOwned, TextPlace,
};
use sw_session_api::{History as _, Project as _, Session as _};
use sw_session_host::Tasks;
use sw_settings::{ConfirmScript, ScriptsSettings};
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError};
use ww_api::prelude::MaxLen;

/// How long a test waits for a run, which has a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);

/// A program that cycles the plug.
pub(crate) const CYCLE: &str = "act devices.pw0.plug.vbus_cycle";
/// The same, and one more command.
pub(crate) const CYCLE_AND_UNDO: &str = "act devices.pw0.plug.vbus_cycle\nact session.history.undo";

/// A language of the tests' own: each line is a call, `read PATH`, `act PATH`, or `?` for one it cannot name. A run
/// calls nothing and ends at once, unless it is held.
#[derive(Default)]
pub(crate) struct Lines {
    pub(crate) is_held: AtomicBool,
    /// Called once, by the next check.
    pub(crate) at_check: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Language for Lines {
    fn stays_open(&self) -> Option<String> {
        Some("nothing is closed here".to_owned())
    }

    fn check(&self, text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
        let at_check = self.at_check.lock().expect("no test panicked").take();
        if let Some(at_check) = at_check {
            at_check();
        }
        let call = |(line, text): (u32, &str)| {
            let (what, path) = text.split_once(' ').unwrap_or((text, ""));
            let (path, effects) = match what {
                "read" => (Some(path.to_owned()), Effects::READ),
                "act" => (Some(path.to_owned()), Effects::ACTUATE),
                "?" => (None, Effects::DESTRUCTIVE),
                _ => return None,
            };
            Some(Named { at: TextPlace { line, column: 1 }, path, effects })
        };
        Checked {
            calls: (1..).zip(text.lines()).filter_map(call).collect(),
            ..Checked::default()
        }
    }

    /// `print N` prints N lines.
    fn run(&self, text: &str, host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        let printed = text.lines().filter_map(|line| line.strip_prefix("print ")?.parse::<u32>().ok()).sum();
        (0..printed).for_each(|line| host.print(&line.to_string()));
        let from = Instant::now();
        while self.is_held.load(Ordering::Acquire) && from.elapsed() < WAIT_MAX {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    fn analyse(
        &self,
        _text: &str,
        _input: &Arc<dyn Samples>,
        _settings: &Value,
        _limits: &Limits,
        _go: Arc<dyn Fn() -> Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault> {
        Ok(Vec::new())
    }

    fn decoder(&self, _name: &str, _text: &str, _limits: &Limits, _go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        let message = "the tests have no decoder".to_owned();
        Err(Fault { kind: FaultKind::Script, at: None, message })
    }
}

/// [Lines] whose every script calls one command more once a device came.
#[derive(Default)]
struct Growing {
    lines: Lines,
    has_grown: AtomicBool,
}

impl Language for Growing {
    fn check(&self, text: &str, used_as: ScriptUse, table: &Table) -> Checked {
        let grown = if self.has_grown.load(Ordering::Acquire) {
            "\nact devices.new.erase"
        } else {
            ""
        };
        self.lines.check(&format!("{text}{grown}"), used_as, table)
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, limits: &Limits) -> Result<(), Fault> {
        self.lines.run(text, host, limits)
    }

    fn analyse(
        &self,
        text: &str,
        input: &Arc<dyn Samples>,
        settings: &Value,
        limits: &Limits,
        go: Arc<dyn Fn() -> Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault> {
        self.lines.analyse(text, input, settings, limits, go)
    }

    fn decoder(&self, name: &str, text: &str, limits: &Limits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        self.lines.decoder(name, text, limits, go)
    }
}

pub(crate) fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("a short text")
}

/// Why `reply` was refused by the scripts' own error.
#[track_caller]
pub(crate) fn refusal<T: std::fmt::Debug>(reply: Result<T, CallError<ScriptsError>>) -> ScriptsError {
    match reply {
        Err(CallError::Api(error)) => error,
        other => panic!("a refusal: {other:?}"),
    }
}

/// `bench` with scripts in [Lines], under the settings' defaults.
pub(crate) fn with_scripts(bench: Bench) -> Bench {
    bench.commands.use_scripts(Arc::new(Lines::default()), ScriptsSettings::default());
    bench
}

/// The commands of scripts as one caller.
pub(crate) struct As<'a>(pub(crate) &'a Bench, pub(crate) CallContext);

pub(crate) fn person(bench: &Bench) -> As<'_> {
    As(bench, Bench::person())
}

pub(crate) fn agent(bench: &Bench) -> As<'_> {
    As(bench, Bench::agent())
}

impl As<'_> {
    pub(crate) async fn create(&self, name: &str, used_as: ScriptUse, holds: &str) -> ScriptId {
        let new = NewScriptOwned { name: text(name), used_as, text: text(holds) };
        self.0.served.scripts().create(&self.1, new).await.expect("it is made")
    }

    pub(crate) async fn program(&self, holds: &str) -> ScriptId {
        self.create("power", ScriptUse::Program, holds).await
    }

    pub(crate) async fn list(&self) -> Vec<ScriptInfoOwned> {
        self.0.served.scripts().list(&self.1).await.expect("readable").into_inner()
    }

    pub(crate) async fn get(&self, script: ScriptId) -> ScriptTextOwned {
        self.0.served.scripts().get(&self.1, script).await.expect("it is there")
    }

    pub(crate) async fn check(&self, script: ScriptId) -> CheckReportOwned {
        self.0.served.scripts().check(&self.1, script).await.expect("checked")
    }

    pub(crate) async fn try_edit(
        &self,
        script: ScriptId,
        base: ScriptRevision,
        holds: &str,
    ) -> Result<ScriptRevision, CallError<ScriptsError>> {
        self.0.served.scripts().edit(&self.1, script, base, TextChangeOwned::Whole(text(holds))).await
    }

    pub(crate) async fn edit(&self, script: ScriptId, holds: &str) -> ScriptRevision {
        let base = self.get(script).await.info.revision;
        self.try_edit(script, base, holds).await.expect("changed")
    }

    pub(crate) async fn remove(&self, script: ScriptId) -> Result<(), CallError<ScriptsError>> {
        self.0.served.scripts().remove(&self.1, script).await
    }

    /// Runs the text `script` has now; its caller says whether they saw the list.
    pub(crate) async fn run(&self, script: ScriptId, seen: bool) -> Result<ScriptRunId, CallError<ScriptsError>> {
        let revision = self.get(script).await.info.revision;
        let seen = if seen { Some(self.check(script).await.list) } else { None };
        let spec = ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen };
        self.0.served.scripts().run(&self.1, spec).await
    }

    /// Runs `script`, whose list they saw, to its end.
    pub(crate) async fn runs_through(&self, script: ScriptId) {
        let run = self.run(script, true).await.expect("it starts");
        self.ended(run).await;
    }

    pub(crate) async fn ended(&self, run: ScriptRunId) {
        let from = Instant::now();
        while self.0.served.scripts().status(&self.1, run).await.expect("the run is kept").ended.is_none() {
            assert!(from.elapsed() < WAIT_MAX, "the run ends in time");
            std::thread::sleep(Duration::from_millis(1));
            tokio::task::yield_now().await;
        }
    }

    pub(crate) async fn undo(&self) {
        self.0.served.session().history().undo(&self.1).await.expect("undone");
    }
}

/// The scripts of `all` with what a reader compares: number, name, revision and whether it waits.
fn rows(all: &[ScriptInfoOwned]) -> Vec<(ScriptId, &str, ScriptRevision, bool)> {
    all.iter().map(|info| (info.script, info.name.as_str(), info.revision, info.waits)).collect()
}

#[tokio::test(start_paused = true)]
async fn a_saved_project_opens_with_the_same_scripts() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("bench.wwt");
    let cx = Bench::person();
    let bench = with_scripts(Bench::on_files());
    let power = person(&bench).program(CYCLE).await;
    person(&bench).edit(power, CYCLE_AND_UNDO).await;
    person(&bench).create("ripple", ScriptUse::Analysis, "ripple").await;
    let gone = person(&bench).create("gone", ScriptUse::Program, "").await;
    person(&bench).remove(gone).await.expect("removed");
    let before = person(&bench).list().await;
    let session = bench.served.session();
    session.project().save_as(&cx, at(&file)).await.expect("saved");
    assert!(!session.current(&cx).await.expect("the session").unsaved, "all is stored");
    person(&bench).edit(power, CYCLE).await;
    assert!(session.current(&cx).await.expect("the session").unsaved, "a changed script is an unsaved change");
    person(&bench).edit(power, CYCLE_AND_UNDO).await;
    session.project().save(&cx).await.expect("saved again");
    let last = person(&bench).get(power).await;
    // the same PC, so what is known here stays known
    let Bench { root, commands, served, .. } = bench;
    // the project file is free once the app is gone
    drop((commands, served));

    let bench = with_scripts(Bench::on_files_again(root, [8; 16], crate::WALL_ZERO, sw_commands::Limits::default()));
    bench.served.session().open(&cx, at(&file)).await.expect("opened");
    let after = person(&bench).list().await;
    assert_eq!(after.len(), before.len(), "the removed one stays removed");
    let read = person(&bench).get(power).await;
    assert_eq!(
        (read.text.as_str(), read.info.revision),
        (last.text.as_str(), last.info.revision),
        "the same text and revision"
    );
    assert!(after.iter().all(|info| !info.waits), "written on this PC, so none waits: {:?}", rows(&after));
    let next = person(&bench).create("next", ScriptUse::Program, "").await;
    assert!(next > gone, "the number {gone:?} of the removed script is not given again");
}

#[tokio::test(start_paused = true)]
async fn an_edit_from_an_older_text_is_refused_and_writes_nothing() {
    let bench = with_scripts(Bench::new());
    let script = person(&bench).program("read a").await;
    let base = agent(&bench).get(script).await.info.revision;
    let now = person(&bench).edit(script, "read b").await;
    let refused = refusal(agent(&bench).try_edit(script, base, "read c").await);
    assert_eq!(refused, ScriptsError::Changed { now }, "it says which revision is there");
    assert_eq!(person(&bench).get(script).await.text.as_str(), "read b", "the person's edit stays");
}

#[tokio::test(start_paused = true)]
async fn an_undo_takes_back_only_the_actors_own_edits() {
    let bench = with_scripts(Bench::new());
    let script = person(&bench).program("read a").await;
    let first = person(&bench).get(script).await.info.revision;
    person(&bench).edit(script, "read b").await;
    let undone = bench.served.session().history().undo(&Bench::agent()).await;
    assert!(undone.is_err(), "the agent made no change");
    person(&bench).undo().await;
    let now = person(&bench).get(script).await;
    assert_eq!(now.text.as_str(), "read a", "the text before");
    assert!(now.info.revision > first, "under a revision of its own");
    person(&bench).remove(script).await.expect("removed");
    assert!(person(&bench).list().await.is_empty(), "gone");
    person(&bench).undo().await;
    assert_eq!(person(&bench).get(script).await.text.as_str(), "read a", "back under its number");
    let name = text("other");
    bench.served.scripts().rename(&Bench::person(), script, name).await.expect("renamed");
    person(&bench).undo().await;
    assert_eq!(person(&bench).get(script).await.info.name.as_str(), "power", "its old name");
}

#[tokio::test(start_paused = true)]
async fn a_number_is_never_given_twice() {
    let bench = with_scripts(Bench::new());
    let first = person(&bench).program("").await;
    person(&bench).remove(first).await.expect("removed");
    let second = person(&bench).program("").await;
    person(&bench).undo().await;
    let third = person(&bench).program("").await;
    assert!(first < second && second < third, "{first:?}, {second:?}, {third:?}");
}

#[tokio::test(start_paused = true)]
async fn a_script_gets_no_blank_name() {
    let bench = with_scripts(Bench::new());
    let script = person(&bench).program("read a").await;
    let scripts = bench.served.scripts();
    for blank in ["", " \t"] {
        let new = NewScriptOwned { name: text(blank), used_as: ScriptUse::Program, text: text("") };
        let made = scripts.create(&Bench::person(), new).await;
        assert!(matches!(made, Err(CallError::Common(_))), "{blank:?}: {made:?}");
        let renamed = scripts.rename(&Bench::person(), script, text(blank)).await;
        assert!(matches!(renamed, Err(CallError::Common(_))), "{blank:?}: {renamed:?}");
    }
    assert_eq!(person(&bench).list().await[0].name.as_str(), "power", "it keeps its name");
}

#[tokio::test(start_paused = true)]
async fn a_script_is_not_removed_while_it_runs() {
    let bench = Bench::new();
    let language = Arc::new(Lines { is_held: AtomicBool::new(true), ..Lines::default() });
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    let script = person(&bench).program("read a").await;
    let run = person(&bench).run(script, false).await.expect("a script that only reads needs no look");
    assert_eq!(refusal(person(&bench).remove(script).await), ScriptsError::Runs, "it runs");
    language.is_held.store(false, Ordering::Release);
    person(&bench).ended(run).await;
    person(&bench).remove(script).await.expect("it ended");
}

#[tokio::test(start_paused = true)]
async fn a_run_stays_in_the_project_it_was_asked_for() {
    let bench = Bench::new();
    let language = Arc::new(Lines { is_held: AtomicBool::new(true), ..Lines::default() });
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    let session = bench.served.session();
    let script = person(&bench).program("read a").await;
    let b = session.new(&Bench::person(), text("bench B")).await.expect("room for one more");
    // an empty session would close as the person leaves it
    let other = person(&bench).program("read b").await;
    session.attach(&Bench::person(), SESSION).await.expect("an open session");
    // the person goes to the other project while the script is checked
    let commands = bench.commands.clone();
    let goes = move || {
        let served = commands.served();
        futures_lite::future::block_on(served.session().attach(&Bench::person(), b)).expect("an open session");
    };
    *language.at_check.lock().expect("no test panicked") = Some(Box::new(goes));
    let run = person(&bench).run(script, false).await.expect("it starts");
    assert_eq!(
        session.current(&Bench::person()).await.expect("readable").id,
        b,
        "the person is on the other project"
    );
    let scripts = bench.served.scripts();
    assert!(scripts.runs(&Bench::person()).await.expect("readable").is_empty(), "which has no run");
    assert_eq!(
        person(&bench).list().await.iter().map(|of| of.script).collect::<Vec<_>>(),
        [other],
        "and its own script alone"
    );
    session.attach(&Bench::person(), SESSION).await.expect("an open session");
    let runs = scripts.runs(&Bench::person()).await.expect("readable");
    assert_eq!(runs.iter().map(|of| of.run).collect::<Vec<_>>(), [run], "the script's own project lists it");
    assert_eq!(
        refusal(person(&bench).remove(script).await),
        ScriptsError::Runs,
        "and keeps the script while it runs"
    );
    language.is_held.store(false, Ordering::Release);
    person(&bench).ended(run).await;
}

#[tokio::test(start_paused = true)]
async fn a_person_never_runs_a_list_they_did_not_see() {
    let bench = with_scripts(Bench::new());
    let script = person(&bench).program(CYCLE).await;
    assert_eq!(refusal(person(&bench).run(script, false).await), ScriptsError::Unseen, "the list is new");
    person(&bench).runs_through(script).await;
    assert!(person(&bench).check(script).await.seen, "it was seen");
    let again = person(&bench).run(script, false).await.expect("it was seen");
    person(&bench).ended(again).await;
    for grown in [
        CYCLE_AND_UNDO,
        "act devices.pw0.plug.vbus_cycle\n?",
        "act devices.pw0.plug.vbus_cycle\n?\n?",
    ] {
        person(&bench).edit(script, grown).await;
        assert_eq!(refusal(person(&bench).run(script, false).await), ScriptsError::Unseen, "the list grew: {grown:?}");
        person(&bench).runs_through(script).await;
        assert!(person(&bench).check(script).await.seen, "it was seen: {grown:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_yes_counts_only_for_the_list_that_was_shown() {
    let bench = with_scripts(Bench::new());
    let language = Arc::new(Growing::default());
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    let person = person(&bench);
    let script = person.program(CYCLE).await;
    let CheckReportOwned { revision, list, .. } = person.check(script).await;
    let spec = ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: Some(list) };
    language.has_grown.store(true, Ordering::Release);
    let refused = refusal(bench.served.scripts().run(&person.1, spec).await);
    assert_eq!(refused, ScriptsError::Unseen, "the text is the same, a device brought another command");
    let shown = person.check(script).await;
    assert!(!shown.seen, "the refused yes is remembered for no list");
    let spec = ScriptRunSpec { seen: Some(shown.list), ..spec };
    let run = bench.served.scripts().run(&person.1, spec).await.expect("the list of now was shown");
    person.ended(run).await;
}

#[tokio::test(start_paused = true)]
async fn an_agent_never_says_for_the_person_that_the_list_was_seen() {
    let bench = with_scripts(Bench::new());
    let script = person(&bench).program(CYCLE).await;
    person(&bench).runs_through(script).await;
    agent(&bench).edit(script, CYCLE_AND_UNDO).await;
    agent(&bench).runs_through(script).await;
    let report = person(&bench).check(script).await;
    assert!(!report.seen, "the agent said it saw the list, which is not the person's word");
    let by: Vec<Option<ActorId>> = report.calls.iter().map(|call| call.changed_by).collect();
    assert_eq!(by, [None, Some(Bench::agent_id())], "the line the agent wrote is marked");
    assert_eq!(refusal(person(&bench).run(script, false).await), ScriptsError::Unseen, "the person is shown it");
    person(&bench).runs_through(script).await;
    let marked = person(&bench).check(script).await.calls.iter().any(|call| call.changed_by.is_some());
    assert!(!marked, "the person ran it with that line");
}

/// A program whose second line stands for the argument of its first one: the list does not say it.
const SET: &str = "act devices.pw0.supply.set\n3.3 V";

#[tokio::test(start_paused = true)]
async fn a_person_is_shown_an_argument_an_agent_changed() {
    let bench = with_scripts(Bench::new());
    let script = person(&bench).program(SET).await;
    person(&bench).runs_through(script).await;
    person(&bench).edit(script, "act devices.pw0.supply.set\n5 V").await;
    let own = person(&bench)
        .run(script, false)
        .await
        .expect("the person's own change of an argument needs no look");
    person(&bench).ended(own).await;
    agent(&bench).edit(script, "act devices.pw0.supply.set\n20 V").await;
    assert!(!person(&bench).check(script).await.seen, "the same command with another argument");
    assert_eq!(refusal(person(&bench).run(script, false).await), ScriptsError::Unseen, "the person is shown it");
    person(&bench).edit(script, "act devices.pw0.supply.set\n20 V\n").await;
    assert_eq!(
        refusal(person(&bench).run(script, false).await),
        ScriptsError::Unseen,
        "an edit of theirs is no look at it"
    );
    person(&bench).runs_through(script).await;
    let again = person(&bench).run(script, false).await.expect("now it was seen");
    person(&bench).ended(again).await;
}

#[tokio::test(start_paused = true)]
async fn a_line_an_agent_took_away_is_said_before_the_run() {
    let bench = with_scripts(Bench::new());
    let script = person(&bench).program(&format!("on_end off\n{SET}")).await;
    person(&bench).runs_through(script).await;
    agent(&bench).edit(script, SET).await;
    let said = |report: &CheckReportOwned| report.findings.iter().any(|found| found.error.message.contains("`on_end off`"));
    let report = person(&bench).check(script).await;
    assert!(said(&report) && !report.seen, "the line that went: {report:?}");
    assert_eq!(report.calls[0].changed_by, Some(Bench::agent_id()), "what follows it is marked");
    person(&bench).runs_through(script).await;
    assert!(!said(&person(&bench).check(script).await), "the person ran it without that line");
}

#[tokio::test(start_paused = true)]
async fn a_line_an_agent_only_added_is_said_before_the_run() {
    let bench = with_scripts(Bench::new());
    let script = person(&bench).program(SET).await;
    person(&bench).runs_through(script).await;
    agent(&bench).edit(script, &format!("on_end off\n{SET}")).await;
    let said = |report: &CheckReportOwned| report.findings.iter().any(|found| found.error.message.contains("`on_end off`"));
    let report = person(&bench).check(script).await;
    assert!(said(&report) && !report.seen, "the line that came: {report:?}");
    assert_eq!(report.calls[0].changed_by, None, "the call after it is the person's");
    person(&bench).runs_through(script).await;
    assert!(!said(&person(&bench).check(script).await), "the person ran it with that line");
}

#[tokio::test(start_paused = true)]
async fn an_edit_an_agent_makes_while_the_person_starts_a_script_is_still_to_be_seen() {
    let bench = Bench::new();
    let language = Arc::new(Lines::default());
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    let script = person(&bench).program(SET).await;
    let commands = bench.commands.clone();
    let edits = move || {
        let (served, cx) = (commands.served(), Bench::agent());
        let change = TextChangeOwned::Whole(text("act devices.pw0.supply.set\n20 V"));
        let edit = async {
            let base = served.scripts().get(&cx, script).await?.info.revision;
            served.scripts().edit(&cx, script, base, change).await
        };
        futures_lite::future::block_on(edit).expect("changed");
    };
    let CheckReportOwned { revision, list, .. } = person(&bench).check(script).await;
    let spec = ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: Some(list) };
    *language.at_check.lock().expect("no test panicked") = Some(Box::new(edits));
    let run = bench.served.scripts().run(&Bench::person(), spec).await.expect("it starts");
    person(&bench).ended(run).await;
    assert_eq!(
        refusal(person(&bench).run(script, false).await),
        ScriptsError::Unseen,
        "they saw the text before it"
    );
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_before_it_stops_or_holds_a_persons_run() {
    let bench = Bench::new();
    let language = Arc::new(Lines::default());
    language.is_held.store(true, Ordering::Release);
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    let script = person(&bench).program(CYCLE).await;
    let run = person(&bench).run(script, true).await.expect("it starts");
    let own = agent(&bench).run(script, false).await.expect("the agent's own starts");
    let scripts = bench.served.scripts();
    scripts.pause(&Bench::agent(), own, true).await.expect("its own run, without a question");
    scripts.stop(&Bench::agent(), own).await.expect("its own run, without a question");
    for path in ["scripts.pause", "scripts.stop"] {
        let served = bench.served.clone();
        let asks = tokio::spawn(async move {
            let scripts = served.scripts();
            match path {
                "scripts.pause" => scripts.pause(&Bench::agent(), run, true).await,
                _ => scripts.stop(&Bench::agent(), run).await,
            }
        });
        let asked = bench.pending().await;
        assert_eq!(asked[0].path.as_str(), path, "the person is asked");
        let no = AnswerOwned::Refuse { why: text("not now") };
        bench.served.actors().answer(&Bench::person(), asked[0].id, no).await.expect("the person answers");
        asks.await.expect("the task ends").expect_err("the person said no");
    }
    scripts.stop(&Bench::person(), run).await.expect("a person stops it without a question");
    language.is_held.store(false, Ordering::Release);
    person(&bench).ended(run).await;
}

#[tokio::test(start_paused = true)]
async fn an_agent_stops_itself_or_all_without_a_question_unless_a_person_runs_a_script() {
    let bench = Bench::new();
    let language = Arc::new(Lines::default());
    language.is_held.store(true, Ordering::Release);
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    let script = person(&bench).program(CYCLE).await;
    let run = person(&bench).run(script, true).await.expect("it starts");
    let served = bench.served.clone();
    let asks = tokio::spawn(async move { served.actors().stop(&Bench::agent(), None).await });
    let asked = bench.pending().await;
    assert_eq!(asked[0].path.as_str(), "actors.stop", "the person's run would end");
    let no = AnswerOwned::Refuse { why: text("not now") };
    let actors = bench.served.actors();
    actors.answer(&Bench::person(), asked[0].id, no).await.expect("the person answers");
    asks.await.expect("the task ends").expect_err("the person said no");

    let me = actors.me(&Bench::agent()).await.expect("it is here").id;
    actors.stop(&Bench::agent(), Some(me)).await.expect("the person's run goes on");
    bench.served.scripts().stop(&Bench::person(), run).await.expect("the person's own");
    language.is_held.store(false, Ordering::Release);
    person(&bench).ended(run).await;
    actors.resume(&Bench::person(), me).await.expect("it goes on");
    actors.stop(&Bench::agent(), None).await.expect("no run of a person is left");
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_before_it_closes_a_saved_project_where_a_person_runs_a_script() {
    let kept = tempfile::tempdir().expect("a folder for the project");
    let bench = Bench::on_files();
    let language = Arc::new(Lines::default());
    language.is_held.store(true, Ordering::Release);
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    let script = person(&bench).program(CYCLE).await;
    let run = person(&bench).run(script, true).await.expect("it starts");
    let file = kept.path().join("bench.swp");
    bench.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");
    let served = bench.served.clone();
    let asks = tokio::spawn(async move { served.session().project().close(&Bench::agent()).await });
    let asked = bench.pending().await;
    assert_eq!(asked[0].path.as_str(), "session.project.close", "the person's run would end");
    let no = AnswerOwned::Refuse { why: text("not now") };
    bench.served.actors().answer(&Bench::person(), asked[0].id, no).await.expect("the person answers");
    asks.await.expect("the task ends").expect_err("the person said no");
    language.is_held.store(false, Ordering::Release);
    person(&bench).ended(run).await;
}

#[tokio::test(start_paused = true)]
async fn the_setting_holds_from_the_next_run_on() {
    let bench = with_scripts(Bench::new());
    let script = person(&bench).program(CYCLE).await;
    assert_eq!(refusal(person(&bench).run(script, false).await), ScriptsError::Unseen, "the default asks");
    let never = ScriptsSettings { confirm: ConfirmScript::Never, ..ScriptsSettings::default() };
    bench.commands.use_scripts(Arc::new(Lines::default()), never);
    let run = person(&bench).run(script, false).await.expect("the person asked for no list");
    person(&bench).ended(run).await;
    bench.commands.use_scripts(Arc::new(Lines::default()), ScriptsSettings::default());
    let unseen = refusal(person(&bench).run(script, false).await);
    assert_eq!(unseen, ScriptsError::Unseen, "a run without the list is no look at it");
}

/// A project another person wrote: `file` with an analysis and a decoder, made on another PC.
pub(crate) async fn from_elsewhere(file: &std::path::Path) {
    let cx = Bench::person();
    let theirs = with_scripts(Bench::on_files_at([9; 16], crate::WALL_ZERO));
    person(&theirs).create("ripple", ScriptUse::Analysis, "ripple").await;
    person(&theirs).create("sensor", ScriptUse::Decoder, "sensor").await;
    person(&theirs).create("power", ScriptUse::Program, CYCLE).await;
    theirs.served.session().project().save_as(&cx, at(file)).await.expect("saved");
}

/// The script called `name` in the caller's session.
pub(crate) async fn called(who: &As<'_>, name: &str) -> ScriptInfoOwned {
    let all = who.list().await;
    all.into_iter().find(|info| info.name.as_str() == name).expect("it came with the project")
}

#[tokio::test(start_paused = true)]
async fn an_analysis_of_another_person_waits_until_the_person_runs_it() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("theirs.wwt");
    from_elsewhere(&file).await;

    let bench = with_scripts(Bench::on_files());
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    bench.agent_to_front().await;
    let ripple = called(&person(&bench), "ripple").await;
    assert!(ripple.waits, "nobody ran it here");
    assert!(called(&person(&bench), "sensor").await.waits, "nor the decoder");
    let power = called(&person(&bench), "power").await;
    assert!(!power.waits, "a program runs only by hand");
    assert!(!person(&bench).check(power.script).await.seen, "that they saw its list is not in the project");

    // an analysis runs by itself, so a run is refused either way; the person's lets it go on from here
    assert_eq!(refusal(agent(&bench).run(ripple.script, true).await), ScriptsError::NotAProgram, "no program");
    assert!(called(&person(&bench), "ripple").await.waits, "an agent never makes it known");
    assert_eq!(refusal(person(&bench).run(ripple.script, false).await), ScriptsError::NotAProgram, "no program");
    assert!(!called(&person(&bench), "ripple").await.waits, "the person's first run does");
    assert!(called(&person(&bench), "sensor").await.waits, "the other one still waits");
}

#[tokio::test(start_paused = true)]
async fn an_agent_never_makes_a_waiting_script_known_by_an_edit_or_a_copy() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("theirs.wwt");
    from_elsewhere(&file).await;

    let bench = with_scripts(Bench::on_files());
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    bench.agent_to_front().await;
    for (name, holds) in [("copy", "ripple"), ("near copy", "ripple "), ("a program's", CYCLE)] {
        agent(&bench).create(name, ScriptUse::Analysis, holds).await;
        assert!(called(&person(&bench), name).await.waits, "{name:?} waits as the first one does");
    }
    let ripple = called(&person(&bench), "ripple").await.script;
    agent(&bench).edit(ripple, "ripple, a little changed").await;
    assert!(called(&person(&bench), "ripple").await.waits, "so does a changed one");
    for name in ["ripple", "copy", "near copy"] {
        let script = called(&agent(&bench), name).await.script;
        agent(&bench).remove(script).await.expect("removed");
    }
    agent(&bench).create("again", ScriptUse::Analysis, "ripple").await;
    assert!(called(&person(&bench), "again").await.waits, "and one made anew after the first one is gone");
    bench.served.session().new(&Bench::agent(), text("bench B")).await.expect("room for one more");
    agent(&bench).create("elsewhere", ScriptUse::Analysis, "ripple ").await;
    assert!(called(&agent(&bench), "elsewhere").await.waits, "in another project too");
}

#[tokio::test(start_paused = true)]
async fn what_an_agent_writes_is_known_while_no_script_came_from_elsewhere() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("theirs.wwt");
    from_elsewhere(&file).await;

    let bench = with_scripts(Bench::on_files());
    agent(&bench).create("own", ScriptUse::Analysis, "the agent's own").await;
    assert!(!called(&person(&bench), "own").await.waits, "an agent of the person wrote it");
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    bench.agent_to_front().await;
    for name in ["ripple", "sensor"] {
        let script = called(&person(&bench), name).await.script;
        assert_eq!(refusal(person(&bench).run(script, false).await), ScriptsError::NotAProgram, "no program");
    }
    let power = called(&person(&bench), "power").await.script;
    person(&bench).runs_through(power).await;
    let Bench { root, commands, served, .. } = bench;
    // the project file is free once the app is gone
    drop((commands, served));

    let bench = with_scripts(Bench::on_files_again(root, [8; 16], crate::WALL_ZERO, sw_commands::Limits::default()));
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    bench.agent_to_front().await;
    agent(&bench).create("next", ScriptUse::Analysis, "the agent's next").await;
    assert!(!called(&person(&bench), "next").await.waits, "the person ran every script of the project");
}

#[tokio::test(start_paused = true)]
async fn without_a_language_scripts_are_listed_and_not_run() {
    let bench = Bench::new();
    let listed = bench.served.scripts().list(&Bench::person()).await.expect("a project keeps its scripts");
    assert!(listed.is_empty(), "none yet: {listed:?}");
    let refused = bench.served.scripts().check(&Bench::person(), ScriptId(0)).await;
    assert!(matches!(refused, Err(CallError::Unavailable(_) | CallError::Common(_))), "refused: {refused:?}");
}

/// [TokioTasks], but for work that may block, which gets a thread of its own.
pub(crate) struct BlockingApart;

impl Tasks for BlockingApart {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        TokioTasks.spawn(name, work)
    }

    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        let runtime = tokio::runtime::Handle::current();
        let work = move || {
            // what it spawns runs on the test's runtime
            let _entered = runtime.enter();
            work();
        };
        std::thread::Builder::new().name(name.to_owned()).spawn(work).map(|_detached| ())
    }
}

#[tokio::test]
async fn a_check_leaves_the_thread_that_serves_calls() {
    let bench = Bench::on_files_on(Arc::new(BlockingApart));
    let language = Arc::new(Lines::default());
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    let person = person(&bench);
    let script = person.program(CYCLE).await;
    let CheckReportOwned { revision, list, .. } = person.check(script).await;
    let own = std::thread::current().id();
    for starts in [false, true] {
        let (tell, told) = std::sync::mpsc::sync_channel(1);
        let at_check = move || tell.send(std::thread::current().id()).expect("the test waits");
        *language.at_check.lock().expect("no test panicked") = Some(Box::new(at_check));
        if starts {
            let spec = ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: Some(list) };
            bench.served.scripts().run(&person.1, spec).await.expect("it starts");
        } else {
            person.check(script).await;
        }
        assert_ne!(told.try_recv().expect("it was checked"), own, "a run: {starts}: other calls are served meanwhile");
    }
}

/// P2482#24dec-1041c
#[tokio::test]
async fn the_app_says_what_the_system_leaves_open_to_a_script() {
    let bench = Bench::new();
    assert_eq!(bench.commands.scripts_stay_open(), None, "there are no scripts yet");
    let bench = with_scripts(bench);
    assert_eq!(bench.commands.scripts_stay_open().as_deref(), Some("nothing is closed here"));
}
