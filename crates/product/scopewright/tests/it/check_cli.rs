//! `scopewright check FILE` (SCR-13), run as the binary: the exit codes, what it prints, the page it writes, and that the
//! project stays as it was.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The binary with `check` and `args`, in the home `home` and with scratch files in `tmp` there.
fn check(home: &Path, args: &[&str]) -> Output {
    let tmp = home.join("tmp");
    fs::create_dir_all(&tmp).expect("a folder for scratch files");
    let mut command = Command::new(env!("CARGO_BIN_EXE_scopewright"));
    command
        .arg("check")
        .args(args)
        .current_dir(home)
        .env("HOME", home)
        .envs([("TMPDIR", &tmp), ("TMP", &tmp), ("TEMP", &tmp)])
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_DATA_HOME")
        .stdin(Stdio::null());
    let ran = command.output().expect("the program runs");
    let left: Vec<PathBuf> = fs::read_dir(&tmp).expect("it reads").flatten().map(|entry| entry.path()).collect();
    assert_eq!(left, Vec::<PathBuf>::new(), "the scratch copy is gone: {ran:?}");
    ran
}

fn told(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_call_that_is_wrong_says_why_and_is_no_failed_check() {
    let home = tempfile::tempdir().expect("a scratch home");
    fs::write(home.path().join("notes.wwt"), "no project").expect("written");
    for (args, why) in [
        (["gone.wwt"].as_slice(), "there is no file gone.wwt"),
        (&["notes.wwt"], "does not open as a project"),
        (&["notes.wwt", "--report", "other.wwt"], "is a project's file"),
        (&["notes.wwt", "--report", "tmp"], "is a folder"),
        (&["notes.wwt", "--span", "2s..1s"], "ends before it starts"),
    ] {
        let ran = check(home.path(), args);
        assert_eq!(ran.status.code(), Some(2), "{args:?}: {ran:?}");
        assert!(told(&ran.stderr).contains(why), "{args:?}: {ran:?}");
        assert_eq!(told(&ran.stdout), "", "{args:?}");
    }
    assert!(!home.path().join("other.wwt").exists(), "nothing is written");
}

// Windows names the app's folder itself, whatever a test sets: a test there would read the lists of the person.
#[cfg(unix)]
mod projects {
    use super::{check, told};
    use futures_lite::future::block_on;
    use scopewright::session::Session;
    use serde_json::Value;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use sw_api::Scopewright as _;
    use sw_api::sw_api_types::{SessionTime, TapeRun, TimeRange, TrackRef};
    use sw_api::sw_capture_api::{Capture as _, NewTrackOwned, NewTracksOwned, SampledOwned, TrackKind};
    use sw_api::sw_session_api::{Project as _, ProjectPathOwned, Session as _, Tapes as _};
    use sw_commands::Limits;
    use sw_script_api::entries::Entries as _;
    use sw_script_api::{
        EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned, NewScriptOwned, ScriptEntryChangeOwned, ScriptUse,
        Scripts as _,
    };
    use sw_script_rhai::Rhai;
    use sw_settings::ScriptsSettings;
    use wire_weaver::CallContext;
    use ww_api::prelude::MaxLen;
    use ww_si::exact_units::Unit as _;
    use ww_si::units::Second;
    use ww_si::ww_numeric::NumericValue;
    use ww_si::{AnyQuantityOwned, Nanos, Prefix, SIExprOwned};

    /// Marks a stretch whose highest sample is above the limit.
    const HIGHEST: &str = r#"
fn settings() { #{ limit: 50.5 } }

fn analyse(input, settings) {
    let found = track("found");
    if input.start == () { return; }
    // `end` is when the last sample is, and `max` leaves the end of its span out
    let highest = input.max(input.start, input.end + q("1 ns"));
    if highest > settings.limit {
        found.item(input.start, input.end, "too high", #{ value: `${highest} V`, limit: `${settings.limit} V`, ok: false });
    }
}
"#;
    /// The script of the check that [saved] switches off.
    const OFF: &str = "switched off";
    /// Where the samples start on the session's clock.
    const START: Nanos<i64> = Nanos::new(2_000_000_000);
    /// How long they last.
    const LENGTH: Nanos<i64> = Nanos::new(100_000_000);

    fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
        MaxLen::new(text.to_owned()).expect("a short text")
    }

    /// The folder the app keeps its own files in, for a person whose home is `home`.
    fn app_folder(home: &Path) -> PathBuf {
        let id = scopewright::APP_ID;
        if cfg!(target_os = "macos") {
            home.join("Library/Application Support").join(id.replace(char::is_whitespace, "-"))
        } else {
            home.join(".local/share").join(id.to_lowercase().replace(char::is_whitespace, ""))
        }
    }

    /// A series in V that rises from 0 to 99 in [LENGTH], on a tape of `session`: a check goes only on a track a tape holds.
    fn ramp(session: &Session) -> TrackRef {
        let (served, cx) = (session.served(), CallContext::local());
        let period = AnyQuantityOwned {
            prefix: Prefix::Milli,
            value: NumericValue::F64(1.0),
            unit: SIExprOwned::from(Second::EXPR),
        };
        let rail = NewTrackOwned {
            name: short("rail"),
            kind: TrackKind::Series,
            unit: short("V"),
            sampled: Some(SampledOwned { start: SessionTime::new(START), period, channels: 1 }),
        };
        let new = NewTracksOwned { tape: None, tracks: MaxLen::new(vec![rail]).expect("one") };
        let track = block_on(served.capture().create_tracks(&cx, new)).expect("made")[0];
        let values = MaxLen::new((0..100).map(f64::from).collect()).expect("a call's worth");
        block_on(served.capture().append_samples(&cx, track, values, None)).expect("written");
        let tapes = block_on(served.session().tapes().list(&cx)).expect("listed");
        let holds = tapes.iter().find(|tape| tape.runs.iter().any(|run| run.run == track.run));
        let run = TapeRun { tape: holds.expect("a tape holds it").tape, run: track.run };
        block_on(served.capture().finish(&cx, run)).expect("finished");
        track
    }

    /// Saves `bench.wwt` in `home`: a ramp, and a check of its highest value for each of `checks`, a script's name and its
    /// limit. The person of `home` wrote the scripts.
    fn saved(home: &Path, checks: &[(&str, f64)]) -> PathBuf {
        let session = Session::on_files("roman", [1; 16], app_folder(home), Limits::default()).expect("a session");
        // a session has no language of its own: without one it takes no script
        session.commands().use_scripts(Arc::new(Rhai), ScriptsSettings::default());
        let (served, cx) = (session.served(), CallContext::local());
        let track = ramp(&session);
        let start = SessionTime::new(START);
        let range = TimeRange::new(start, SessionTime::new(Nanos::new(START.get() + LENGTH.get()))).expect("a range");
        for (name, limit) in checks {
            let script = NewScriptOwned {
                name: short(name),
                used_as: ScriptUse::Analysis,
                text: short(HIGHEST),
            };
            let script = block_on(served.scripts().create(&cx, script)).expect("made");
            let entry = NewEntryOwned {
                place: EntryPlace::OnTrack { track, range },
                script,
                when: EntryWhen {
                    runs: EntryRuns::AsCheck,
                    ways: EntryWays::Forwards,
                    passes: EntryPasses::Each,
                },
                settings: short(&format!("{{\"limit\":{limit:?}}}")),
            };
            let entry = block_on(served.scripts().entries().put(&cx, entry)).expect("put");
            if *name == OFF {
                let off = ScriptEntryChangeOwned::Switch(false);
                let base = session
                    .commands()
                    .script_entries()
                    .entries
                    .iter()
                    .find(|info| info.entry == entry)
                    .expect("listed")
                    .version;
                block_on(served.scripts().entries().change(&cx, entry, base, off)).expect("switched off");
            }
        }
        let file = home.join("bench.wwt");
        let path = ProjectPathOwned(short(file.to_str().expect("a UTF-8 path")));
        block_on(served.session().project().save_as(&cx, path)).expect("saved");
        session.commands().quit();
        file
    }

    #[test]
    fn a_failed_check_is_named_with_its_value_and_limit() {
        let home = tempfile::tempdir().expect("a scratch home");
        let file = saved(home.path(), &[("stays <low>", 50.5), ("stays in range", 200.5)]);
        let before = fs::read(&file).expect("it reads");

        let ran = check(home.path(), &["bench.wwt", "--report", "page.html"]);
        assert_eq!(ran.status.code(), Some(1), "{ran:?}");
        let out = told(&ran.stdout);
        let line = |name: &str| out.lines().find(|line| line.contains(name)).unwrap_or_else(|| panic!("no {name}: {ran:?}"));
        assert!(line("stays <low>").starts_with("failed "), "{out}");
        assert!(
            line("stays <low>").contains("99") && line("stays <low>").contains("50.5 V"),
            "value and limit: {out}"
        );
        assert!(line("stays in range").starts_with("ok "), "{out}");
        assert_eq!(out.lines().last(), Some("1 of 2 checks passed."), "{out}");
        assert!(!out.contains('\u{1b}'), "no colour in a pipe: {out:?}");

        let page = fs::read_to_string(home.path().join("page.html")).expect("written though a check failed");
        assert!(page.contains("Checks of bench") && page.contains("stays &lt;low&gt;"), "{page}");
        assert!(!page.contains("<low>"), "{page}");
        assert_eq!(fs::read(&file).expect("it reads"), before, "the project is as it was");
    }

    #[test]
    fn a_check_that_did_not_run_says_why() {
        let home = tempfile::tempdir().expect("a scratch home");
        saved(home.path(), &[(OFF, 200.5)]);
        let ran = check(home.path(), &["bench.wwt"]);
        assert_eq!(ran.status.code(), Some(1), "no pass: {ran:?}");
        let out = told(&ran.stdout);
        assert!(out.contains("it did not run: it is switched off"), "{out}");
    }

    #[test]
    fn json_is_one_object_and_nothing_else() {
        let home = tempfile::tempdir().expect("a scratch home");
        saved(home.path(), &[("low", 50.5)]);
        let ran = check(home.path(), &["bench.wwt", "--json"]);
        assert_eq!(ran.status.code(), Some(1), "{ran:?}");
        let answer: Value = serde_json::from_slice(&ran.stdout).expect("one object");
        assert_eq!((&answer["project"], &answer["passed"]), (&Value::from("bench"), &Value::from(false)));
        let one = &answer["checks"][0];
        assert_eq!((&one["name"], &one["state"]), (&Value::from("low"), &Value::from("failed")), "{answer}");
        let time = |key: &str| one[key].as_i64().unwrap_or_else(|| panic!("{key} in {answer}"));
        assert_eq!(time("end_ns") - time("start_ns"), LENGTH.get(), "{answer}");
        assert!((time("start_ns")..time("end_ns")).contains(&time("first_ns")), "{answer}");
    }

    #[test]
    fn checks_that_all_pass_give_0() {
        let home = tempfile::tempdir().expect("a scratch home");
        saved(home.path(), &[("stays in range", 200.5)]);
        let ran = check(home.path(), &["bench.wwt"]);
        assert_eq!(ran.status.code(), Some(0), "{ran:?}");
        assert!(told(&ran.stdout).ends_with("1 of 1 check passed.\n"), "{ran:?}");

        let ran = check(home.path(), &["bench.wwt", "--span", "1000s..2000s"]);
        assert_eq!(ran.status.code(), Some(1), "nothing was checked: {ran:?}");
        assert!(told(&ran.stdout).contains("no check in that span"), "{ran:?}");
    }

    #[test]
    fn a_project_without_a_check_does_not_pass() {
        let home = tempfile::tempdir().expect("a scratch home");
        saved(home.path(), &[]);
        let ran = check(home.path(), &["bench.wwt"]);
        assert_eq!(ran.status.code(), Some(1), "{ran:?}");
        assert_eq!(told(&ran.stdout), "There is no check.\n", "{ran:?}");
    }

    #[test]
    fn a_script_nobody_ran_on_this_pc_does_not_run() {
        let author = tempfile::tempdir().expect("a scratch home");
        let file = saved(author.path(), &[("stays in range", 200.5)]);
        let other = tempfile::tempdir().expect("another scratch home");
        let ran = check(other.path(), &[file.to_str().expect("a UTF-8 path")]);
        assert_eq!(ran.status.code(), Some(1), "{ran:?}");
        assert!(told(&ran.stdout).starts_with("error "), "{ran:?}");
        assert!(told(&ran.stderr).contains("press Run once: stays in range"), "it names the way: {ran:?}");
        assert!(!app_folder(other.path()).join("library").exists(), "it is not known by now either");
    }
}
