//! `scopewright call` (AI-49), run as the binary: without an app, and on the sessions of windows that take agents.

use std::path::Path;
use std::process::{Command, Output, Stdio};

/// The binary with `args` after `call`, in the folder `home`, in no tile and with no windows but those of `home`.
fn command(home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_scopewright"));
    command.arg("call").args(args).current_dir(home).env("HOME", home).env("WW_RUNTIME_DIR", home);
    for variable in [
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "SCOPEWRIGHT_WINDOW",
        "SCOPEWRIGHT_TILE",
        "SCOPEWRIGHT_ADDRESS",
    ] {
        command.env_remove(variable);
    }
    command.stdin(Stdio::null());
    command
}

fn told(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Checks that `ran` ended with `code`, said `why` on the standard error and nothing on the standard output.
fn is_refused(ran: &Output, code: i32, why: &str) {
    assert_eq!(ran.status.code(), Some(code), "{ran:?}");
    assert!(told(&ran.stderr).contains(why), "no `{why}`: {ran:?}");
    assert!(ran.stdout.is_empty(), "{ran:?}");
}

#[test]
fn without_an_app_a_call_says_to_start_it() {
    let home = tempfile::tempdir().expect("a scratch home");
    let call = |args: &[&str]| command(home.path(), args).output().expect("the program runs");
    is_refused(&call(&["session.list"]), 1, "start the app first");
    is_refused(&call(&["session.list", "--app", "bench"]), 1, "start the app first");
    is_refused(&call(&["session.list", "--app", "2"]), 1, "as window 2");
}

#[test]
fn a_mistake_in_the_call_needs_no_app() {
    let home = tempfile::tempdir().expect("a scratch home");
    let call = |args: &[&str]| command(home.path(), args).output().expect("the program runs");
    is_refused(&call(&[]), 2, "COMMAND");
    is_refused(&call(&["session.new", "{name:bench}"]), 2, "no JSON");
    is_refused(&call(&["session.new", "[1]"]), 2, "no JSON object");
    is_refused(&call(&["session.new", "-"]), 2, "no JSON");
    is_refused(&call(&["session.new", "@gone.json"]), 2, "gone.json cannot be read");
    is_refused(&call(&["session.list", "--timeout", "3"]), 2, "no time");
}

#[test]
fn the_help_of_call_needs_no_app() {
    let home = tempfile::tempdir().expect("a scratch home");
    for flag in ["--help", "-h"] {
        let ran = command(home.path(), &[flag]).output().expect("the program runs");
        assert!(ran.status.success(), "{ran:?}");
        let help = told(&ran.stdout);
        for part in ["--app", "--timeout", "Exit codes:", "On Windows"] {
            assert!(help.contains(part), "no {part} after {flag}: {help}");
        }
    }
}

/// Over the sockets of windows.
#[cfg(unix)]
mod in_the_app {
    use super::{command, is_refused, told};
    use crate::keep::until;
    use crate::settled::TestSession;
    use crate::ui::{Settled, app_on};
    use core::cell::Cell;
    use egui_kittest::Harness;
    use futures_lite::future::block_on;
    use serde_json::Value;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::path::Path;
    use std::process::{Output, Stdio};
    use std::sync::mpsc;
    use sw_api::Scopewright as _;
    use sw_api::sw_actors_api::{Actors as _, ApprovalFilter};
    use sw_api::sw_api_types::{AnswerOwned, ApprovalOwned};
    use sw_api::sw_session_api::Session as _;
    use sw_settings::McpSettings;
    use tempfile::TempDir;
    use wire_weaver::CallContext;
    use ww_api::prelude::MaxLen;

    /// A command that the policy asks the person about.
    const ASKS: &str = "session.project.rename";

    /// An app's window and its session.
    struct Running {
        session: TestSession,
        window: Harness<'static, Settled>,
    }

    /// A folder for the sockets of windows.
    fn home() -> TempDir {
        let home = tempfile::tempdir().expect("a scratch home");
        std::fs::create_dir(home.path().join("ww")).expect("a folder");
        home
    }

    /// A window that takes agents under `home`, with an open project called `project`.
    fn app(home: &TempDir, project: &str) -> Running {
        let session = TestSession::new("roman", [5; 16]);
        let window = app_on(session.clone());
        window
            .state()
            .app_mut()
            .take_agents(McpSettings::default(), Ok(home.path().join("ww").join("scopewright")));
        let name = MaxLen::new(project.to_owned()).expect("short");
        block_on(session.served().session().new(&CallContext::local(), name)).expect("a new project");
        Running { session, window }
    }

    /// Runs the call with `args` and `input` on its standard input.
    fn call_with(home: &Path, args: &[&str], input: &str) -> Output {
        let mut running = command(home, args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the program runs");
        let mut stdin = running.stdin.take().expect("piped");
        stdin.write_all(input.as_bytes()).expect("it reads");
        drop(stdin);
        running.wait_with_output().expect("it ends")
    }

    impl Running {
        /// Runs `call` while the window draws.
        fn during(&mut self, call: impl FnOnce() -> Output + Send + 'static) -> Output {
            let running = std::thread::spawn(call);
            until(&mut self.window, "the call ends", |_| running.is_finished());
            running.join().expect("no panic")
        }

        /// Runs the call with `args`, which asks the person nothing.
        fn call(&mut self, home: &TempDir, args: &[&str]) -> Output {
            let mut command = command(home.path(), args);
            self.during(move || command.output().expect("the program runs"))
        }

        /// The result of the call with `args`.
        fn result(&mut self, home: &TempDir, args: &[&str]) -> Value {
            json(&self.call(home, args))
        }

        /// What waits for the person.
        fn waiting(&self) -> Vec<ApprovalOwned> {
            waiting(&self.session)
        }

        /// Runs the call with `args`, and gives `answer` once the program said that it waits for the person.
        fn asked(&mut self, home: &TempDir, args: &[&str], answer: &AnswerOwned) -> (Output, Vec<String>) {
            let mut running = command(home.path(), args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("the program runs");
            let errors = BufReader::new(running.stderr.take().expect("piped"));
            let (say, said) = mpsc::channel();
            let reading = std::thread::spawn(move || {
                for line in errors.lines().map_while(Result::ok) {
                    say.send(line).expect("the test listens");
                }
            });
            let session = self.session.clone();
            let (answered, lines) = (Cell::new(false), std::cell::RefCell::new(Vec::new()));
            until(&mut self.window, "the program says that it waits", |_| {
                let has_ended = reading.is_finished();
                lines.borrow_mut().extend(said.try_iter());
                if !answered.get() && lines.borrow().iter().any(|line: &String| line.contains("waiting for approval")) {
                    let asked = waiting(&session);
                    let [approval] = &asked[..] else { panic!("one call waits") };
                    assert_eq!(approval.path.as_str(), ASKS);
                    let actors = session.commands().actors().list();
                    let actor = actors.iter().find(|actor| actor.id == approval.actor).expect("the caller is an actor");
                    assert!(actor.name.starts_with("scopewright call"), "{actor:?}");
                    let cx = CallContext::local();
                    block_on(session.served().actors().answer(&cx, approval.id, answer.clone())).expect("still pending");
                    answered.set(true);
                }
                assert!(answered.get() || !has_ended, "it ended and did not wait: {lines:?}");
                answered.get()
            });
            let ran = self.during(move || running.wait_with_output().expect("it ends"));
            reading.join().expect("no panic");
            let mut lines = lines.into_inner();
            lines.extend(said.try_iter());
            (ran, lines)
        }
    }

    fn waiting(session: &TestSession) -> Vec<ApprovalOwned> {
        let filter = ApprovalFilter { actor: None, pending: true };
        block_on(session.served().actors().approvals(&CallContext::local(), filter))
            .expect("readable")
            .into_inner()
    }

    /// The JSON that `ran` printed, which went well.
    fn json(ran: &Output) -> Value {
        assert!(ran.status.success(), "{ran:?}");
        let text = told(&ran.stdout);
        assert_eq!(text.lines().count(), 1, "a line in a pipe: {text}");
        serde_json::from_str(&text).expect("JSON")
    }

    /// The names in `projects`, an answer of `session.list`.
    fn names(projects: &Value) -> Vec<&str> {
        projects.as_array().expect("a list").iter().filter_map(|project| project["name"].as_str()).collect()
    }

    #[test]
    fn a_call_prints_the_result() {
        let home = home();
        let mut app = app(&home, "bench");
        let open = app.result(&home, &["session.list"]);
        assert!(names(&open).contains(&"bench"), "{open}");

        let made = app.during({
            let home = home.path().to_owned();
            move || call_with(&home, &["session.new", "-"], r#"{"name": "from stdin"}"#)
        });
        assert!(json(&made).is_number(), "the number of the project: {made:?}");
        std::fs::write(home.path().join("new.json"), r#"{"name": "from a file"}"#).expect("written");
        app.result(&home, &["session.new", "@new.json"]);
        app.result(&home, &["session.new", r#"{"name": "from the line"}"#]);
        let open = app.result(&home, &["session.list"]);
        for name in ["from stdin", "from a file", "from the line"] {
            assert!(names(&open).contains(&name), "no {name}: {open}");
        }
    }

    #[test]
    fn a_call_is_for_the_project_named() {
        let home = home();
        let mut app = app(&home, "bench");
        let open = app.result(&home, &["session.list"]);
        for project in open.as_array().expect("a list") {
            let number = project["id"].to_string();
            let current = app.result(&home, &["session.current", "--project", &number]);
            assert_eq!(current["id"], project["id"]);
        }
        is_refused(
            &app.call(&home, &["session.current", "--project", "4000000"]),
            1,
            "the window refused session.current",
        );
    }

    #[test]
    fn a_refusal_says_why_and_fails() {
        let home = home();
        let mut app = app(&home, "bench");
        is_refused(&app.call(&home, &["session.new"]), 1, "name");
        is_refused(&app.call(&home, &["session.nothing"]), 1, "session.nothing");
        let gone = r#"{"path": "gone.wav", "spill": "Ask"}"#;
        is_refused(
            &app.call(&home, &["session.tapes.open_file", gone]),
            1,
            "the window refused session.tapes.open_file",
        );
    }

    #[test]
    fn a_call_waits_for_the_person_and_says_so() {
        let home = home();
        let mut app = app(&home, "bench");
        // the yes first: after a no the app holds the same question of any program back for a while, and refuses it at once
        let (ran, said) = app.asked(&home, &[ASKS, r#"{"name": "renamed"}"#], &AnswerOwned::Once);
        assert_eq!(json(&ran), Value::Array(Vec::new()), "nothing to give, as the tools of agents tell it");
        assert_eq!(said.len(), 1, "one line, however long it waits: {said:?}");
        let open = app.result(&home, &["session.list"]);
        assert!(names(&open).contains(&"renamed"), "{open}");

        let no = AnswerOwned::Refuse { why: MaxLen::new("not this one".to_owned()).expect("short") };
        let (ran, said) = app.asked(&home, &[ASKS, r#"{"name": "not so"}"#], &no);
        assert_eq!(ran.status.code(), Some(1), "{said:?}");
        assert!(said.iter().any(|line| line.contains("not this one")), "{said:?}");
        assert!(ran.stdout.is_empty(), "{ran:?}");
        let open = app.result(&home, &["session.list"]);
        assert!(names(&open).contains(&"renamed") && !names(&open).contains(&"not so"), "{open}");
    }

    #[test]
    fn the_end_of_the_time_takes_the_question_back() {
        let home = home();
        let mut app = app(&home, "bench");
        let ran = app.call(&home, &[ASKS, r#"{"name": "late"}"#, "--timeout", "2s"]);
        is_refused(&ran, 4, "in the time of --timeout");
        let session = app.session.clone();
        until(&mut app.window, "nothing waits any more", |_| waiting(&session).is_empty());
        assert!(app.waiting().is_empty());
        let open = app.result(&home, &["session.list"]);
        assert!(!names(&open).contains(&"late"), "{open}");
    }

    #[test]
    fn with_two_apps_the_call_says_which_run_and_takes_the_one_named() {
        let home = home();
        let (mut first, _second) = (app(&home, "bench"), app(&home, "motor"));
        let ran = first.call(&home, &["session.list"]);
        is_refused(&ran, 2, "several apps run, give --app: window 1");
        let said = told(&ran.stderr);
        for part in ["window 2", "bench", "motor"] {
            assert!(said.contains(part), "no {part}: {said}");
        }
        for (app, project) in [("1", "bench"), ("2", "motor"), ("motor", "motor"), ("bench.wwt", "bench")] {
            let open = first.result(&home, &["session.list", "--app", app]);
            assert!(names(&open).contains(&project), "{app}: {open}");
        }
        is_refused(&first.call(&home, &["session.list", "--app", "other"]), 2, "no running app is other: window 1");
    }

    /// The system tells a program the process at the other end of a socket.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_app_is_named_by_its_process() {
        let home = home();
        let mut first = app(&home, "bench");
        // the windows of a test are all in its own process
        let pid = std::process::id().to_string();
        let open = first.result(&home, &["session.list", "--app", &pid]);
        assert!(names(&open).contains(&"bench"), "{open}");
        let _second = app(&home, "motor");
        is_refused(&first.call(&home, &["session.list", "--app", &pid]), 2, "names several windows");
    }

    #[test]
    fn the_app_tells_its_commands_and_what_one_takes() {
        let home = home();
        let mut app = app(&home, "bench");
        let all = told(&app.call(&home, &["--list"]).stdout);
        let some = told(&app.call(&home, &["--list", "TAPES"]).stdout);
        let has = |list: &str, path: &str| list.lines().any(|line| line.split(' ').next() == Some(path));
        assert!(has(&all, "session.list") && has(&all, "session.tapes.open_file"), "{all}");
        assert!(has(&some, "session.tapes.open_file") && !has(&some, "session.current"), "{some}");
        assert!(some.lines().all(|line| line.to_lowercase().contains("tapes")), "{some}");
        is_refused(&app.call(&home, &["--list", "gtkwavy soup"]), 1, "no command has gtkwavy soup");

        for args in [["--help", "session.tapes.open_file"], ["session.tapes.open_file", "--help"]] {
            let ran = app.call(&home, &args);
            assert!(ran.status.success(), "{ran:?}");
            let help = told(&ran.stdout);
            assert!(help.starts_with("session.tapes.open_file\n  Opens the file"), "{help}");
            for part in ["\narguments\n  {path: ", "spill", "\neffects\n  edit"] {
                assert!(help.contains(part), "no {part}: {help}");
            }
        }
        is_refused(&app.call(&home, &["--help", "session.nothing"]), 1, "session.nothing");
    }
}
