//! `scopewright script` (SCR-1), run as the binary: what goes to which stream, and the exit codes.

use serde_json::Value;
use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Switches plug VBUS on, prints it, and off at its end. The demo's phone holds VBUS over PD until the offer is taken
/// back.
const SWITCH: &str = r##"on_end(|| { pw0.plug.vbus_mode = "ForceOff"; print("off"); });
pw0.plug.pd.source = "Off";
pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };
print(pw0.plug.vbus);
"##;
/// Waits far longer than a test may.
const WAIT: &str = r#"on_end(|| print("ended")); print("started"); sleep(q("1 h"));"#;

/// The binary with `script` and `args`, in the home `home`, which has no settings and no sources of Cargo: the app finds
/// the shared APIs of a device in itself.
fn script(home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_scopewright"));
    command
        .arg("script")
        .args(args)
        .current_dir(home)
        .env("HOME", home)
        .env_remove("CARGO_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_DATA_HOME")
        .stdin(Stdio::null());
    command
}

/// How `script VERB s.rhai ARGS` ended for the script `text`.
fn ran(verb: &str, text: &str, args: &[&str]) -> Ran {
    let home = tempfile::tempdir().expect("a scratch home");
    fs::write(home.path().join("s.rhai"), text).expect("the script written");
    let args = [&[verb, "s.rhai"], args].concat();
    Ran::of(&script(home.path(), &args).output().expect("the program runs"))
}

#[derive(Debug)]
struct Ran {
    code: Option<i32>,
    out: String,
    err: String,
}

impl Ran {
    fn of(output: &Output) -> Self {
        Self {
            code: output.status.code(),
            out: String::from_utf8_lossy(&output.stdout).into_owned(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    /// The events of a `--json` run.
    fn events(&self) -> Vec<Value> {
        let event = |line: &str| serde_json::from_str(line).unwrap_or_else(|error| panic!("`{line}` is no JSON: {error}"));
        self.out.lines().map(event).collect()
    }
}

#[test]
fn check_lists_what_the_script_will_do_and_does_none_of_it() {
    let ran = ran("check", SWITCH, &[]);
    assert_eq!(ran.code, Some(0), "it can run: {ran:?}");
    assert_eq!(ran.out, "", "the script printed nothing, as it did not run");
    assert!(ran.err.contains("What it will do:"), "{ran:?}");
    assert!(ran.err.contains("devices.pw0.plug.vbus_mode"), "the command by its path: {ran:?}");
}

#[test]
fn check_names_the_place_of_an_error_and_ends_with_2() {
    let ran = ran("check", "print(1);\nlet x = ;\n", &[]);
    assert_eq!(ran.code, Some(2), "an error is found: {ran:?}");
    assert!(ran.err.lines().any(|line| line.starts_with("s.rhai:2:")), "FILE:LINE:COLUMN: {ran:?}");
}

#[test]
fn check_as_json_has_one_object_a_line() {
    let good = ran("check", SWITCH, &["--json"]);
    let events = good.events();
    let commands: Vec<&Value> = events.iter().filter(|event| event["event"] == "command").collect();
    assert!(commands.iter().any(|event| event["path"] == "devices.pw0.plug.vbus_mode"), "{good:?}");
    assert_eq!(events.last().map(|event| &event["ok"]), Some(&Value::Bool(true)), "{good:?}");
    let bad = ran("check", "let x = ;", &["--json"]);
    assert_eq!(bad.code, Some(2), "{bad:?}");
    let found = bad.events();
    // a warning about the missing version comes before it
    let error = found.iter().find(|event| event["severity"] == "error").expect("an error is found");
    assert_eq!((&error["event"], &error["line"]), (&Value::from("finding"), &Value::from(1)), "{bad:?}");
}

#[test]
fn test_runs_the_script_on_the_demo_and_prints_only_its_lines() {
    let ran = ran("test", SWITCH, &[]);
    assert_eq!(ran.code, Some(0), "it is done: {ran:?}");
    assert_eq!(ran.out, "On\noff\n", "the script's lines alone, its on_end's too");
    assert!(ran.err.contains("Done."), "{ran:?}");
}

#[test]
fn test_as_json_tells_each_line_and_the_end() {
    let ran = ran("test", SWITCH, &["--json"]);
    let events = ran.events();
    let printed: Vec<&str> = events
        .iter()
        .filter(|event| event["event"] == "printed")
        .filter_map(|event| event["text"].as_str())
        .collect();
    assert_eq!(printed, ["On", "off"], "{ran:?}");
    let last = events.last().expect("an end");
    assert_eq!((&last["event"], &last["state"]), (&Value::from("ended"), &Value::from("done")), "{ran:?}");
    assert_eq!(ran.err, "", "nothing beside the objects");
}

#[test]
fn a_script_that_fails_ends_with_1_and_names_the_line() {
    let ran = ran("test", "print(1);\nthrow \"no load\";\n", &[]);
    assert_eq!(ran.code, Some(1), "it failed: {ran:?}");
    assert_eq!(ran.out, "1\n", "what it printed before");
    assert!(ran.err.lines().any(|line| line.starts_with("s.rhai:2:") && line.contains("no load")), "{ran:?}");
}

#[test]
fn a_script_with_an_error_is_not_run() {
    let ran = ran("test", "print(1);\nlet x = ;\n", &[]);
    assert_eq!(ran.code, Some(2), "{ran:?}");
    assert_eq!(ran.out, "", "not one line of it ran");
}

#[test]
fn a_time_limit_stops_the_script_and_is_no_failure() {
    let ran = ran("test", WAIT, &["--time", "300ms"]);
    assert_eq!(ran.code, Some(0), "the time asked for is over: {ran:?}");
    assert!(ran.out.ends_with("ended\n"), "its on_end ran: {ran:?}");
    assert!(ran.err.contains("--time is over"), "{ran:?}");
}

#[test]
fn a_dash_reads_the_script_from_standard_input() {
    let home = tempfile::tempdir().expect("a scratch home");
    let mut child = script(home.path(), &["test", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    let mut stdin = child.stdin.take().expect("a pipe");
    stdin.write_all(b"print(\"piped\");").expect("the script is taken");
    drop(stdin);
    let ran = Ran::of(&child.wait_with_output().expect("the program ends"));
    assert_eq!((ran.code, ran.out.as_str()), (Some(0), "piped\n"), "{ran:?}");
}

#[test]
fn a_file_too_long_missing_or_no_text_is_wrong_usage() {
    let long = ran("check", &" ".repeat(48 * 1024 + 1), &[]);
    assert_eq!(long.code, Some(2), "{long:?}");
    assert!(long.err.contains("longer than 48 KiB"), "{long:?}");
    let home = tempfile::tempdir().expect("a scratch home");
    let missing = Ran::of(&script(home.path(), &["check", "none.rhai"]).output().expect("the program runs"));
    assert_eq!(missing.code, Some(2), "{missing:?}");
    assert!(missing.err.contains("none.rhai cannot be read"), "{missing:?}");
    fs::write(home.path().join("bytes.rhai"), [0xff, 0xfe]).expect("a file");
    let bytes = Ran::of(&script(home.path(), &["check", "bytes.rhai"]).output().expect("the program runs"));
    assert_eq!(bytes.code, Some(2), "{bytes:?}");
}

#[test]
fn run_says_it_is_not_there_yet_and_names_test() {
    let ran = ran("run", SWITCH, &[]);
    assert_eq!(ran.code, Some(2), "{ran:?}");
    assert_eq!(ran.out, "", "it did not run");
    assert!(ran.err.contains("scopewright script test"), "{ran:?}");
}

#[test]
fn an_analysis_and_a_decoder_are_checked_and_not_run_yet() {
    for used_as in ["analysis", "decoder"] {
        let bad = ran("check", "let x = ;", &["--use", used_as]);
        assert_eq!(bad.code, Some(2), "{used_as}: checked: {bad:?}");
        assert!(bad.err.contains("s.rhai:1:"), "{used_as}: {bad:?}");
        for input in [&["--use", used_as][..], &["--use", used_as, "--input", "i.csv"]] {
            let ran = ran("test", "", input);
            assert_eq!(ran.code, Some(2), "{input:?}: {ran:?}");
            assert!(ran.err.contains("not there yet"), "{input:?}: {ran:?}");
        }
    }
}

#[test]
fn a_time_without_a_unit_is_wrong_usage() {
    let ran = ran("test", WAIT, &["--time", "30"]);
    assert_eq!(ran.code, Some(2), "{ran:?}");
    assert!(ran.err.contains("such as 30s"), "{ran:?}");
}

#[cfg(unix)]
mod interrupts {
    use super::{WAIT, script};
    use std::fs;
    use std::io::{BufRead as _, BufReader, Read as _};
    use std::process::{Child, ChildStdout, Command, Stdio};
    use std::time::{Duration, Instant};

    /// How long a script may take to end once it is told to.
    const WAIT_MAX: Duration = Duration::from_secs(20);

    /// The script `text` on the demo, and its output.
    fn started(home: &tempfile::TempDir, text: &str) -> (Child, BufReader<ChildStdout>) {
        fs::write(home.path().join("s.rhai"), text).expect("the script written");
        let mut child = script(home.path(), &["test", "s.rhai"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the program starts");
        let out = child.stdout.take().expect("a pipe");
        (child, BufReader::new(out))
    }

    /// Waits for the script's next line, which is `line`.
    fn printed(out: &mut BufReader<ChildStdout>, line: &str) {
        let mut read = String::new();
        out.read_line(&mut read).expect("the output is readable");
        assert_eq!(read.trim_end(), line, "the script's next line");
    }

    /// Ctrl-C, as the terminal sends it.
    fn interrupt(child: &Child) {
        let sent = Command::new("kill").args(["-INT", &child.id().to_string()]).status().expect("kill runs");
        assert!(sent.success(), "the signal is sent");
    }

    #[test]
    fn ctrl_c_lets_on_end_run_and_ends_with_130() {
        let home = tempfile::tempdir().expect("a scratch home");
        let (mut child, mut out) = started(&home, WAIT);
        printed(&mut out, "started");
        interrupt(&child);
        printed(&mut out, "ended");
        assert_eq!(child.wait().expect("it ends").code(), Some(130), "stopped with Ctrl-C");
    }

    #[test]
    fn a_second_ctrl_c_ends_at_once() {
        let home = tempfile::tempdir().expect("a scratch home");
        let text = r#"on_end(|| { print("ending"); sleep(q("4 s")); print("late"); }); print("started"); sleep(q("1 h"));"#;
        let (mut child, mut out) = started(&home, text);
        printed(&mut out, "started");
        interrupt(&child);
        printed(&mut out, "ending");
        interrupt(&child);
        let mut rest = String::new();
        out.read_to_string(&mut rest).expect("the output is readable");
        assert_eq!(rest, "", "its on_end was not waited for");
        assert_eq!(child.wait().expect("it ends").code(), Some(130), "ended with Ctrl-C");
    }

    #[test]
    fn ctrl_c_ends_a_script_whose_output_nobody_reads() {
        let home = tempfile::tempdir().expect("a scratch home");
        let (mut child, mut out) = started(&home, r#"print("started"); loop { print("more"); }"#);
        printed(&mut out, "started");
        // the pipe is full from here on, and the command stands in its write
        let from = Instant::now();
        let ended = loop {
            // two sent at once may arrive as one
            interrupt(&child);
            std::thread::sleep(Duration::from_millis(100));
            if let Some(ended) = child.try_wait().expect("it can be asked") {
                break ended;
            }
            if from.elapsed() > WAIT_MAX {
                child.kill().expect("it can be killed");
                panic!("Ctrl-C did not end it in {WAIT_MAX:?}");
            }
        };
        assert_eq!(ended.code(), Some(130), "ended with Ctrl-C");
        drop(out);
    }
}
