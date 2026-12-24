//! The side of the process, over a pipe in this one.

use std::io::{PipeReader, PipeWriter, pipe};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use sw_api_types::PATH_MAX;
use sw_decode_api::DecoderKind;
use sw_link::frame;
use sw_link::script::*;
use sw_script::{Call, Checked, Fault, FaultKind, Go, Host, HostError, Language, Limits, MadeTrack, Op, Samples, Steps, Table, Value};
use sw_script_api::{ScriptUse, TextPlace};
use sw_script_process::{Leash, ServeError, serve};
use ww_api::prelude::*;

/// A language whose texts are one command each: `read PATH` prints what it gives, `write COUNT` writes
/// so many texts of a megabyte, `loop` goes on until it is stopped,
/// `panic` crashes.
pub struct Echo;

impl Language for Echo {
    fn check(&self, _text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
        Checked::default()
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        host.at(TextPlace { line: 7, column: 1 });
        let ran = match text.split_once(' ') {
            Some(("write", count)) => {
                let texts = vec![Value::Text("x".repeat(1 << 20)); count.parse().expect("a count")];
                host.call(&Call { path: "a".to_owned(), op: Op::Write(Value::List(texts)) }).map(|_| ())
            }
            Some((_, path)) => host
                .call(&Call { path: path.to_owned(), op: Op::Read })
                .map(|value| host.print(&format!("{value:?}"))),
            None if text == "panic" => panic!("the language crashed"),
            None => {
                while host.step(Steps::new(64)) == Go::On {}
                Err(HostError::Stopped)
            }
        };
        host.ending();
        host.print("cleaned");
        ran.map_err(|error| Fault {
            kind: if error == HostError::Stopped {
                FaultKind::Stopped
            } else {
                FaultKind::Script
            },
            at: None,
            message: error.to_string(),
        })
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
        Err(Fault {
            kind: FaultKind::Script,
            at: None,
            message: "it is no decoder".to_owned(),
        })
    }
}

/// The app's end of a process that runs in this one.
struct App {
    /// `None` once the app is gone.
    to: Option<PipeWriter>,
    from: PipeReader,
    serving: JoinHandle<Result<(), ServeError>>,
    gone: Receiver<()>,
}

impl App {
    fn start(contract: u32, text: &str, limit: Result<(), &'static str>) -> Self {
        let (input, to) = pipe().expect("a pipe");
        let (from, output) = pipe().expect("a pipe");
        let (say, gone) = channel();
        let serving = std::thread::spawn(move || {
            let leash = Leash {
                limit_memory: Box::new(move |_| limit.map_err(Into::into)),
                app_gone: Box::new(move || say.send(()).expect("the test listens")),
            };
            serve(Arc::new(Echo), input, output, leash)
        });
        let mut app = Self { to: Some(to), from, serving, gone };
        app.say(&ToScriptOwned::Start {
            contract,
            text: MaxLen::new(text.to_owned()).expect("short"),
            limits: limits(),
            purpose: PurposeOwned::Program {
                names: NamesOwned { names: MaxLen::new(Vec::new()).expect("none") },
            },
        });
        app
    }

    fn say(&mut self, message: &ToScriptOwned) {
        let bytes = message.to_ww_bytes_owned().expect("it serializes");
        frame::write(self.to.as_mut().expect("the app is there"), &bytes).expect("it is written");
    }

    /// The next message that is no count of steps.
    fn hear(&mut self) -> Option<FromScriptOwned> {
        loop {
            let bytes = frame::read(&mut self.from).expect("it reads")?;
            let said = FromScriptOwned::from_ww_bytes_owned(&bytes).expect("a message");
            if !matches!(said, FromScriptOwned::Steps { .. }) {
                return Some(said);
            }
        }
    }

    /// What it prints and how it ends, after [FromScriptOwned::Ending].
    fn rest(&mut self) -> (String, Option<Badness>) {
        let mut printed = String::new();
        loop {
            match self.hear() {
                Some(FromScriptOwned::Print { text }) => printed.push_str(&text),
                Some(FromScriptOwned::Ending) => {}
                Some(FromScriptOwned::Ended { fault }) => return (printed, fault.map(|fault| fault.kind)),
                other => panic!("its end: {other:?}"),
            }
        }
    }
}

fn limits() -> ScriptLimits {
    let limits = Limits::default();
    ScriptLimits {
        steps_max: limits.steps_max,
        calls_max: limits.calls_max,
        text_max: limits.text_max,
        list_max: limits.list_max,
        map_max: limits.map_max,
        variables_max: limits.variables_max,
        functions_max: limits.functions_max,
        nesting_max: limits.nesting_max,
        memory_max: limits.memory_max,
    }
}

#[test]
fn a_call_is_asked_with_its_place_and_answered() {
    let mut app = App::start(VERSION, "read a.b", Ok(()));
    assert_eq!(app.hear(), Some(FromScriptOwned::Ready));
    let Some(FromScriptOwned::Ask { at, ask: AskOwned::Call { path, op: OpOwned::Read }, .. }) = app.hear() else {
        panic!("the call")
    };
    assert_eq!((at, path.as_str()), (Some(TextPlace { line: 7, column: 1 }), "a.b"));
    let value = FlatOwned { nodes: MaxLen::new(vec![NodeOwned::Integer(5)]).expect("one") };
    app.say(&ToScriptOwned::Answer { answer: AnswerOwned::Value { value } });
    assert_eq!(app.rest(), ("Integer(5)cleaned".to_owned(), None));
    assert!(app.serving.join().expect("no panic").is_ok(), "it ran");
}

#[test]
fn a_path_no_message_holds_fails_in_the_process() {
    let mut app = App::start(VERSION, &format!("read {}", "x".repeat(PATH_MAX + 1)), Ok(()));
    assert_eq!(app.hear(), Some(FromScriptOwned::Ready));
    assert_eq!(app.rest(), ("cleaned".to_owned(), Some(Badness::Script)));
}

#[test]
fn a_script_that_computes_ends_when_it_is_told_and_cleans_up() {
    let mut app = App::start(VERSION, "loop", Ok(()));
    assert_eq!(app.hear(), Some(FromScriptOwned::Ready));
    app.say(&ToScriptOwned::Hold { is_held: true });
    app.say(&ToScriptOwned::Stop);
    assert_eq!(app.rest(), ("cleaned".to_owned(), Some(Badness::Stopped)));
}

#[test]
fn a_script_without_its_app_ends() {
    let mut app = App::start(VERSION, "loop", Ok(()));
    assert_eq!(app.hear(), Some(FromScriptOwned::Ready));
    app.to = None;
    app.gone.recv_timeout(Duration::from_secs(10)).expect("the program is told");
    assert!(app.serving.join().expect("no panic").is_ok(), "the script saw it too");
}

#[test]
fn nothing_runs_without_its_limit_or_for_another_version() {
    for (contract, limit, why) in [(VERSION, Err("no limit here"), "no limit here"), (VERSION + 1, Ok(()), "version")] {
        let mut app = App::start(contract, "loop", limit);
        let Some(FromScriptOwned::Refused { reason }) = app.hear() else {
            panic!("a refusal")
        };
        assert!(reason.contains(why), "{}", *reason);
        assert_eq!(app.hear(), None, "nothing follows");
    }
}

#[test]
fn a_language_that_crashes_is_told_to_the_program() {
    let app = App::start(VERSION, "panic", Ok(()));
    assert!(matches!(app.serving.join().expect("the panic stays on its thread"), Err(ServeError::Crashed)));
}

/// P2482#24dec-1041b
#[test]
fn a_call_longer_than_a_message_fails_and_the_script_goes_on() {
    let mut app = App::start(VERSION, "write 40", Ok(()));
    assert_eq!(app.hear(), Some(FromScriptOwned::Ready));
    assert_eq!(app.rest(), ("cleaned".to_owned(), Some(Badness::Script)), "it cleans up and says why it ended");
    assert!(app.serving.join().expect("no panic").is_ok(), "it ran");
}
