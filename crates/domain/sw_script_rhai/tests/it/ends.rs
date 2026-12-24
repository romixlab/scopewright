//! The end of a run with its project or the app (SCR-1), on a dongle whose plug VBUS it switched on, and what is told
//! of what stays on.

use crate::gate::{Bench, LEAVE_ON, VBUS_MODE, on_and_wait, person};
use futures_lite::future::block_on;
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_api_types::AnswerOwned;
use sw_script_api::{ScriptRunId, ScriptRunStateOwned, Scripts as _};
use sw_settings::{ScriptEnd, ScriptsSettings};
use ww_api::prelude::MaxLen;

/// Switches plug VBUS off.
const OFF: &str = r#"pw0.plug.vbus_mode = "ForceOff";"#;

impl Bench {
    /// Starts `text` as the person and waits for its first line.
    fn goes_on(&self, text: &str) -> ScriptRunId {
        self.goes_on_as("switch", text)
    }

    /// [Self::goes_on] of a script called `name`.
    fn goes_on_as(&self, name: &str, text: &str) -> ScriptRunId {
        let run = self.start_as(&person(), (name, text), true).expect("it starts");
        self.until(|| (!self.lines(run).is_empty()).then_some(()));
        run
    }

    /// A run that switched plug VBUS on, and switches it off in its `on_end`.
    fn switches_off_at_its_end(&self) -> ScriptRunId {
        let run = self.goes_on(&on_and_wait(""));
        assert_ne!(self.vbus_mode(), "ForceOff", "it is on");
        run
    }

    /// Runs `text` as the person to its end.
    fn runs(&self, name: &str, text: &str) {
        self.ended(self.start_as(&person(), (name, text), true).expect("it starts"));
    }

    fn close(&self) {
        block_on(self.served.session().project().discard_and_close(&person())).expect("closed");
    }

    /// The paths `run` left on.
    fn left_on(&self, run: ScriptRunId) -> Vec<String> {
        self.ended(run).left_on.iter().map(|left| left.path.to_string()).collect()
    }
}

/// `LEAVE_ON`, and then it waits.
fn on_and_stays() -> String {
    format!("{LEAVE_ON}\nprint(\"on\"); sleep(q(\"1 h\"));")
}

fn puts_back() -> Bench {
    Bench::with(ScriptsSettings { at_end: ScriptEnd::PutBack, ..ScriptsSettings::default() })
}

#[test]
fn a_quit_lets_a_script_switch_off_what_it_switched_on() {
    let bench = Bench::new();
    let run = bench.switches_off_at_its_end();
    assert_eq!(bench.commands.running_scripts(None), ["switch"], "a question may name it");
    bench.commands.quit();
    assert_eq!(bench.vbus_mode(), "ForceOff", "its on_end ran before the quit was over");
    assert_eq!(bench.ended(run).state, ScriptRunStateOwned::Stopped);
    assert!(bench.start_as(&person(), ("again", LEAVE_ON), true).is_ok(), "the quit holds nothing after it");
}

#[test]
fn a_quit_puts_the_values_back() {
    let bench = puts_back();
    bench.goes_on(&on_and_stays());
    bench.commands.quit();
    assert_eq!(bench.vbus_mode(), "ForceOff", "it is as before the run");
}

#[test]
fn closing_the_only_project_ends_its_scripts_first() {
    let bench = Bench::new();
    let run = bench.switches_off_at_its_end();
    bench.close();
    assert_eq!(bench.vbus_mode(), "ForceOff", "its on_end ran before the close was over");
    let status = block_on(bench.served.scripts().status(&person(), run));
    assert!(status.is_err(), "the new project has no run of the old one: {status:?}");
    assert!(bench.commands.running_scripts(None).is_empty());
}

#[test]
fn a_script_of_a_project_that_closes_ends_on_it_and_not_on_another() {
    let bench = Bench::new();
    block_on(bench.served.session().new(&person(), MaxLen::new("second".to_owned()).expect("a name"))).expect("a second project");
    bench.switches_off_at_its_end();
    bench.close();
    assert_eq!(bench.vbus_mode(), "ForceOff", "its on_end ran before the close was over");
    assert!(bench.acts().is_empty(), "the project that stays has no act of it: {:?}", bench.acts());
}

#[test]
fn a_close_that_is_refused_stops_no_script() {
    let bench = Bench::new();
    let run = bench.switches_off_at_its_end();
    let refused = block_on(bench.served.session().project().close(&person()));
    assert!(refused.is_err(), "it has unsaved changes");
    assert_ne!(bench.vbus_mode(), "ForceOff");
    bench.is(run, |state| *state == ScriptRunStateOwned::Waiting);
}

#[test]
fn a_script_cannot_close_the_project_it_runs_in() {
    let bench = Bench::new();
    let text = "try { session.project.discard_and_close(); } catch(why) { print(why.to_string()); }";
    let run = bench.start(&person(), text, true).expect("it starts");
    // it deletes what is not saved, so the person is asked
    let filter = ApprovalFilter { actor: None, pending: true };
    let asked = bench.until(|| {
        let asked = block_on(bench.served.actors().approvals(&person(), filter.clone())).expect("readable");
        asked.first().map(|approval| approval.id)
    });
    block_on(bench.served.actors().answer(&person(), asked, AnswerOwned::Once)).expect("the person allows it");
    bench.ended(run);
    let lines = bench.lines(run);
    assert!(lines.iter().any(|line| line.contains("cannot close the project it runs in")), "{lines:?}");
}

#[test]
fn what_stays_on_is_told_once_the_project_closed() {
    let bench = Bench::new();
    bench.goes_on(&on_and_stays());
    bench.close();
    assert_ne!(bench.vbus_mode(), "ForceOff", "nothing switches it off");
    let told: Vec<_> = bench.commands.take_left_on().into_iter().map(|entry| entry.path).collect();
    assert_eq!(told, [VBUS_MODE]);
    assert!(bench.commands.take_left_on().is_empty(), "it is told once");
}

#[test]
fn what_is_left_on_stays_listed_until_it_is_off() {
    let bench = Bench::new();
    let first = bench.start(&person(), LEAVE_ON, true).expect("it starts");
    assert_eq!(bench.left_on(first), [VBUS_MODE]);
    bench.runs("prints", "print(1);");
    assert_eq!(bench.left_on(first), [VBUS_MODE], "a next run hides nothing");
    bench.runs("other", r##"pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("9 V") } };"##);
    assert_eq!(bench.left_on(first), [VBUS_MODE], "another value is no way off");
    bench.runs("off", OFF);
    assert!(bench.left_on(first).is_empty(), "it is off");
}

#[test]
fn a_value_someone_else_set_during_the_run_is_not_put_back() {
    let bench = puts_back();
    let run = bench.goes_on(&on_and_stays());
    let other = r##"on_end(|| ()); pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("9 V") } }; print("theirs"); sleep(q("1 h"));"##;
    bench.goes_on_as("other", other);
    let theirs = bench.vbus_mode();
    block_on(bench.served.scripts().stop(&person(), run)).expect("the run is known");
    bench.ended(run);
    assert_eq!(bench.vbus_mode(), theirs, "the value is the other's");
    let lines = bench.lines(run);
    assert!(lines.iter().any(|line| line.contains("was set by someone else")), "it says so: {lines:?}");
}
