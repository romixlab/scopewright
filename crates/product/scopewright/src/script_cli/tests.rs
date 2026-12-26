use super::{Asked, Output, SCRIPT_TEXT_MAX, Told, bounded, time};
use exact_units::Millis;
use std::io::Read as _;
use std::process::ExitCode;
use sw_api::sw_api_types::{ActorId, SessionTime};
use sw_script_api::{
    LeftOnOwned, OutputLineOwned, ScriptId, ScriptRevision, ScriptRunEventOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned,
    ScriptRunStateOwned, ScriptUse,
};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Index, Nanos};

#[test]
fn a_time_has_a_number_and_a_unit() {
    for (text, ms) in [
        ("500ms", 500),
        ("30s", 30_000),
        ("30 s", 30_000),
        ("5min", 300_000),
        ("2h", 7_200_000),
    ] {
        assert_eq!(time(text), Ok(Millis::new(ms)), "{text}");
    }
    for text in [
        "",
        "30",
        "s",
        "0s",
        "-1s",
        "1.5s",
        "3 days",
        "99999999999999999999s",
        "18446744073709551615h",
    ] {
        let error = time(text).expect_err(text);
        assert!(error.contains("such as 30s"), "{text}: {error}");
    }
}

#[test]
fn a_text_is_read_to_its_limit_and_no_further() {
    let longest = "a".repeat(SCRIPT_TEXT_MAX);
    assert_eq!(bounded(longest.as_bytes()).expect("as long as it may be"), longest);
    let error = bounded(std::io::repeat(b'a')).expect_err("it never ends");
    assert!(error.to_string().contains("48 KiB"), "{error}");
    let error = bounded([0xff_u8].as_slice().chain(&b"a"[..])).expect_err("no text");
    assert!(error.to_string().contains("UTF-8"), "{error}");
}

/// What a run that is done tells of the lines numbered `lines`: the standard output, the standard error and the code.
fn told(lines: &[u32], json: bool) -> (String, String, ExitCode) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut output = Output { out: &mut out, err: &mut err, file: "s.rhai".to_owned(), json };
    let at = SessionTime::new(Nanos::new(0));
    let mut told = Told::default();
    for line in lines {
        let text = MaxLen::new(format!("line {line}")).expect("a short line");
        let printed = OutputLineOwned { line: Index::new(*line), at, text };
        told.tell(ScriptRunEventOwned::Printed(printed), &mut output).expect("it is written");
    }
    let run = ended(ScriptRunStateOwned::Done, lines.last().map_or(0, |last| last + 1));
    let code = told.end(&run, &mut output).expect("it is written");
    let text = |bytes| String::from_utf8(bytes).expect("text");
    (text(out), text(err), code)
}

/// A run that ended in `state` after it printed `lines`, and left the output of `pw0` on.
fn ended(state: ScriptRunStateOwned, lines: u32) -> ScriptRunOwned {
    let at = SessionTime::new(Nanos::new(0));
    let left = LeftOnOwned {
        path: MaxLen::new("pw0.vbus_mode".to_owned()).expect("a short path"),
        off: None,
        before: Some(MaxLen::new("\"Auto\"".to_owned()).expect("a short value")),
    };
    ScriptRunOwned {
        run: ScriptRunId(1),
        script: ScriptId(1),
        revision: ScriptRevision(1),
        used_as: ScriptUse::Program,
        actor: ActorId(1),
        started_by: ActorId(1),
        started: at,
        ended: Some(at),
        state,
        at: None,
        progress: None,
        steps: Count::new(1),
        lines: Count::new(lines),
        left_on: MaxLen::new(vec![left]).expect("one"),
        on: ScriptRunOn::Session,
        guarded: None,
    }
}

#[test]
fn as_json_the_end_tells_who_stopped_the_run_and_the_values_from_before() {
    for (asked, by) in [(Asked::Time, "time"), (Asked::Interrupt, "ctrl-c")] {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut output = Output {
            out: &mut out,
            err: &mut err,
            file: "s.rhai".to_owned(),
            json: true,
        };
        let mut told = Told::default();
        told.stopping(Ok(asked), &mut output).expect("it is written");
        let _code = told.end(&ended(ScriptRunStateOwned::Stopped, 0), &mut output).expect("it is written");
        let event: serde_json::Value = serde_json::from_slice(&out).expect("one object");
        assert_eq!((&event["state"], &event["stopped_by"]), (&"stopped".into(), &by.into()), "{event}");
        assert_eq!(event["left_on"][0]["before"], "\"Auto\"", "it can be put back: {event}");
    }
}

#[test]
fn lost_lines_are_told_and_make_the_run_a_failure() {
    let failure = format!("{:?}", ExitCode::FAILURE);
    let (out, err, code) = told(&[0, 7, 8], false);
    assert_eq!(out, "line 0\nline 7\nline 8\n", "the lines there are");
    assert!(err.contains("6 lines were printed faster"), "{err}");
    assert_eq!(format!("{code:?}"), failure, "the output is not all of it");
    let (out, _, code) = told(&[0, 7, 8], true);
    assert!(out.lines().any(|line| line == r#"{"event":"lost","lines":6}"#), "an event of its own: {out}");
    assert_eq!(format!("{code:?}"), failure, "with --json too");
    let (out, _, code) = told(&[0, 1], true);
    assert!(!out.contains("lost"), "{out}");
    assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::SUCCESS), "every line was told");
}
