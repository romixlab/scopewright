//! `scopewright export` (FILE-21), run as the binary: on a made project's file, and on a project open in a window.

use arrow_array::RecordBatch;
use arrow_array::cast::AsArray as _;
use arrow_array::types::{DurationNanosecondType, Int16Type, UInt16Type, UInt64Type};
use arrow_ipc::reader::FileReader;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use sw_py_testkit::{FIRST_SAMPLES, LATE, PROJECT, SAMPLES, number};

/// How many samples all runs of the track `ADC` have: the first, and two of 100.
const ALL_SAMPLES: usize = SAMPLES + 200;

/// The binary with `args` after `export`, in the folder `home` and with nothing of this PC's settings or windows.
fn command(home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_scopewright"));
    command.arg("export").args(args).current_dir(home).env("HOME", home).env("WW_RUNTIME_DIR", home);
    command.env_remove("XDG_CONFIG_HOME").env_remove("XDG_DATA_HOME").stdin(Stdio::null());
    command
}

fn export(home: &Path, args: &[&str]) -> Output {
    command(home, args).output().expect("the program runs")
}

/// A scratch folder with the made project in it.
fn made() -> tempfile::TempDir {
    let home = tempfile::tempdir().expect("a scratch folder");
    sw_py_testkit::whole(home.path()).expect("the project written");
    home
}

fn told(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The batches of an Arrow file.
fn batches(bytes: Vec<u8>) -> Vec<RecordBatch> {
    let reader = FileReader::try_new(Cursor::new(bytes), None).expect("an Arrow file");
    reader.map(|batch| batch.expect("a batch")).collect()
}

fn levels(batches: &[RecordBatch]) -> Vec<i16> {
    let of = |batch: &RecordBatch| batch.column_by_name("Level").expect("the column").as_primitive::<Int16Type>().values().to_vec();
    batches.iter().flat_map(of).collect()
}

#[test]
fn a_track_goes_to_a_file_and_the_project_stays_as_it_was() {
    let home = made();
    let before = fs::read(home.path().join(PROJECT)).expect("the project");
    let ran = export(home.path(), &[PROJECT, "ADC", "--format", "arrow", "-o", "adc.arrow"]);
    assert!(ran.status.success(), "{ran:?}");
    assert!(ran.stdout.is_empty(), "the data is in the file");
    assert!(told(&ran.stderr).contains("written to adc.arrow"), "{ran:?}");
    let read = batches(fs::read(home.path().join("adc.arrow")).expect("written"));
    let stored: Vec<i16> = (0..SAMPLES).map(number).chain([0; 100]).chain([1; 100]).collect();
    assert_eq!(levels(&read), stored);
    let runs: Vec<u16> = read.iter().map(|batch| batch.column(0).as_primitive::<UInt16Type>().value(0)).collect();
    assert_eq!((runs.first(), runs.last()), (Some(&0), Some(&2)), "the runs stand apart");
    assert_eq!(fs::read(home.path().join(PROJECT)).expect("the project"), before);

    // again, over the first one
    let ran = export(home.path(), &[PROJECT, "ADC", "--format", "arrow", "--to", "10ms", "-o", "adc.arrow"]);
    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(levels(&batches(fs::read(home.path().join("adc.arrow")).expect("written"))).len(), 10);
}

#[test]
fn a_pipe_gets_the_data_alone() {
    let home = made();
    for args in [
        &[PROJECT, "ADC", "--format", "arrow"][..],
        &[PROJECT, "ADC", "--format", "arrow", "-o", "-"],
    ] {
        let ran = export(home.path(), args);
        assert!(ran.status.success(), "{ran:?}");
        assert_eq!(levels(&batches(ran.stdout)).len(), ALL_SAMPLES);
        assert!(!told(&ran.stderr).contains('\r'), "no progress where no terminal is");
    }
    let ran = export(home.path(), &[PROJECT, "ADC", "--format", "csv", "--from", "2ms", "--to", "5 ms"]);
    assert!(ran.status.success(), "{ran:?}");
    let text = told(&ran.stdout);
    for at in 2..5 {
        let level = f64::from(number(at)) / 1024.0;
        assert!(text.contains(&level.to_string()), "sample {at}, {level}: {text}");
    }
}

#[test]
fn a_range_counts_from_the_start_of_the_run() {
    let home = made();
    let of = |from: &str, to: &str| {
        let ran = export(home.path(), &[PROJECT, "ADC", "--format", "arrow", "--from", from, "--to", to]);
        assert!(ran.status.success(), "{from} to {to}: {ran:?}");
        batches(ran.stdout)
    };
    assert_eq!(levels(&of("2ms", "5ms")), [number(2), number(3), number(4)]);
    let over_the_gap = of("9.999s", "10.501s");
    assert_eq!(levels(&over_the_gap), [number(FIRST_SAMPLES - 1), number(FIRST_SAMPLES)]);
    let frames: Vec<u64> = over_the_gap
        .iter()
        .flat_map(|batch| batch.column_by_name("frame").expect("the column").as_primitive::<UInt64Type>().values().to_vec())
        .collect();
    assert_eq!(frames, [0, 501], "the samples not recorded count");
    // in the gap
    let ran = export(home.path(), &[PROJECT, "ADC", "--format", "arrow", "--from", "10.1s", "--to", "10.2s"]);
    assert_eq!(ran.status.code(), Some(1), "{ran:?}");
    assert!(told(&ran.stderr).contains("no sample was recorded in this time"), "{ran:?}");
    assert!(ran.stdout.is_empty(), "{ran:?}");
}

/// The samples that the made project's track `ADC` holds, as a file of raw samples has them.
fn stored_bytes() -> Vec<u8> {
    let stored = (0..SAMPLES).map(number).chain([0; 100]).chain([1; 100]);
    stored.flat_map(i16::to_le_bytes).collect()
}

/// FILE-25.
#[test]
fn samples_go_out_as_sigmf_and_alone() {
    let home = made();
    let ran = export(home.path(), &[PROJECT, "ADC", "--format", "sigmf", "-o", "adc.sigmf-data"]);
    assert!(ran.status.success(), "{ran:?}");
    assert!(fs::read(home.path().join("adc.sigmf-data")).expect("written") == stored_bytes(), "every sample");
    let meta = fs::read_to_string(home.path().join("adc.sigmf-meta")).expect("the description beside it");
    assert!(
        meta.contains("ri16_le") && meta.contains(&format!("\"core:sample_start\": {FIRST_SAMPLES}")),
        "{meta}"
    );

    let ran = export(home.path(), &[PROJECT, "ADC", "--format", "iq"]);
    assert!(ran.status.success(), "{ran:?}");
    assert!(ran.stdout == stored_bytes(), "every sample into the pipe");
    assert!(told(&ran.stderr).contains("were not recorded and are left out"), "{}", told(&ran.stderr));

    let ran = export(home.path(), &[PROJECT, "ADC", "--format", "sigmf"]);
    assert!(!ran.status.success() && ran.stdout.is_empty(), "two files do not go into one pipe: {ran:?}");
}

/// When each event starts.
fn starts(batches: &[RecordBatch]) -> Vec<Option<i64>> {
    let of = |batch: &RecordBatch| {
        let starts = batch.column_by_name("start").expect("the column");
        starts.as_primitive::<DurationNanosecondType>().iter().collect::<Vec<_>>()
    };
    batches.iter().flat_map(of).collect()
}

#[test]
fn events_have_the_late_one_among_them() {
    let home = made();
    let ran = export(home.path(), &[PROJECT, "CAN", "--format", "arrow"]);
    assert!(ran.status.success(), "{ran:?}");
    let all = starts(&batches(ran.stdout));
    assert!(all.contains(&Some(LATE)) && all.is_sorted(), "{all:?}");

    // a range without an event is a file without a row
    let ran = export(home.path(), &[PROJECT, "CAN", "--format", "arrow", "--from", "110ms", "--to", "190ms"]);
    assert!(ran.status.success(), "{ran:?}");
    assert!(starts(&batches(ran.stdout)).is_empty());
}

#[test]
fn what_cannot_be_exported_says_why_and_writes_nothing() {
    let home = made();
    fs::write(home.path().join("text.wwt"), "no project").expect("written");
    let whole = |rest: &[&'static str]| [&[PROJECT, "ADC", "--format"][..], rest].concat();
    for (args, code, why) in [
        (whole(&["pdf", "-o", "a"]), 2, "there is no format pdf: the formats are"),
        (whole(&["candump", "-o", "a"]), 2, "does not go to candump"),
        (whole(&["arrow", "-o", PROJECT]), 2, "no export writes over"),
        (whole(&["arrow", "-o", "."]), 2, "is a folder"),
        (whole(&["wav"]), 2, "give -o FILE"),
        (whole(&["arrow", "-o", "a", "--from", "2s", "--to", "1s"]), 2, "ends before it starts"),
        (whole(&["arrow", "-o", "a", "--from", "2"]), 2, "no unit"),
        (vec![PROJECT, "Volts", "--format", "arrow", "-o", "a"], 2, "there is no track Volts: the tracks are"),
        (vec![PROJECT, "--format", "arrow", "-o", "a"], 2, "give the TRACK to export: the tracks are"),
        (vec!["gone.wwt", "ADC", "--format", "arrow", "-o", "a"], 2, "there is no file gone.wwt"),
        (vec!["text.wwt", "ADC", "--format", "arrow", "-o", "a"], 1, "does not open as a project"),
        (vec!["--project", "made", "ADC", "--format", "arrow", "-o", "a"], 1, "start the app first"),
        (vec!["--project", "made", PROJECT, "ADC", "--format", "arrow", "-o", "a"], 2, "not both"),
    ] {
        let ran = export(home.path(), &args);
        assert_eq!(ran.status.code(), Some(code), "{args:?}: {ran:?}");
        assert!(told(&ran.stderr).contains(why), "{args:?}: {ran:?}");
        assert!(ran.stdout.is_empty(), "{args:?}");
    }
    assert!(!home.path().join("a").exists());
}

/// Over the socket of a window: only there is a project open.
#[cfg(unix)]
pub(crate) mod in_the_app {
    use super::{ALL_SAMPLES, batches, command, levels, made, stored_bytes, told};
    use crate::keep::until;
    use crate::settled::TestSession;
    use crate::ui::{Settled, app_on};
    use egui_kittest::Harness;
    use futures_lite::future::block_on;
    use std::fs;
    use std::path::Path;
    use std::process::Output;
    use sw_api::Scopewright as _;
    use sw_api::sw_actors_api::{Actors as _, ApprovalFilter};
    use sw_api::sw_api_types::AnswerOwned;
    use sw_api::sw_session_api::Session as _;
    use sw_py_testkit::{PROJECT, number};
    use sw_settings::McpSettings;
    use wire_weaver::CallContext;

    /// A window with the made project open, its sockets under `home` and its projects in `root`.
    pub(crate) fn window(home: &Path, root: &Path) -> (TestSession, Harness<'static, Settled>) {
        let limits = sw_commands::Limits::default();
        let session = TestSession::on_files("roman", [3; 16], root.to_owned(), limits).expect("a session on files");
        let mut h = app_on(session.clone());
        fs::create_dir(home.join("ww")).expect("a folder");
        h.state_mut().app_mut().take_agents(McpSettings::default(), Ok(home.join("ww").join("scopewright")));
        h.state_mut().app_mut().open_file(home.join(PROJECT));
        let served = session.served();
        until(&mut h, "the project opens", |_| {
            let open = block_on(served.session().list(&CallContext::local()));
            open.is_ok_and(|open| open.iter().any(|project| project.name.starts_with("made")))
        });
        (session, h)
    }

    /// Runs the export with `args` while the window draws, the person giving `answer` to each call that asks.
    fn export(home: &Path, (session, h): &mut (TestSession, Harness<'static, Settled>), args: &[&str], answer: &AnswerOwned) -> Output {
        let mut command = command(home, args);
        let running = std::thread::spawn(move || command.output().expect("the program runs"));
        let served = session.served();
        until(h, "the export ends", |_| {
            let (cx, filter) = (CallContext::local(), ApprovalFilter { actor: None, pending: true });
            for approval in block_on(served.actors().approvals(&cx, filter)).expect("readable").iter() {
                block_on(served.actors().answer(&cx, approval.id, answer.clone())).expect("still pending");
            }
            running.is_finished()
        });
        running.join().expect("no panic")
    }

    /// The files of an export left anywhere under `folder`.
    fn left(folder: &Path) -> usize {
        let entries = fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok);
        let count = |entry: fs::DirEntry| {
            let is_one = entry.file_name().to_string_lossy().starts_with("scopewright-export-");
            usize::from(is_one) + if entry.path().is_dir() { left(&entry.path()) } else { 0 }
        };
        entries.map(count).sum()
    }

    #[test]
    fn a_project_open_in_the_app_is_exported_by_its_window() {
        let (home, root) = (made(), tempfile::tempdir().expect("a scratch folder"));
        let mut window = window(home.path(), root.path());
        let open = ["--project", "made", "ADC", "--format", "arrow"];
        let ran = export(home.path(), &mut window, &[&open[..], &["-o", "adc.arrow"]].concat(), &AnswerOwned::Once);
        assert!(ran.status.success(), "{ran:?}");
        let read = batches(fs::read(home.path().join("adc.arrow")).expect("written"));
        assert_eq!(levels(&read).len(), ALL_SAMPLES);

        let part = [&open[..], &["--from", "2ms", "--to", "5ms"]].concat();
        let ran = export(home.path(), &mut window, &part, &AnswerOwned::Once);
        assert!(ran.status.success(), "{ran:?}");
        assert_eq!(levels(&batches(ran.stdout)), [number(2), number(3), number(4)], "as from the file");

        let sigmf = ["--project", "made", "ADC", "--format", "sigmf", "-o", "adc.sigmf-data"];
        let ran = export(home.path(), &mut window, &sigmf, &AnswerOwned::Once);
        assert!(ran.status.success(), "{ran:?}");
        assert!(fs::read(home.path().join("adc.sigmf-data")).expect("written") == stored_bytes(), "every sample");
        assert!(home.path().join("adc.sigmf-meta").is_file(), "its description beside it");
        assert_eq!(left(root.path()), 0, "the window's own files are gone");
    }

    #[test]
    fn an_open_project_has_the_same_refusals() {
        let (home, root) = (made(), tempfile::tempdir().expect("a scratch folder"));
        let mut window = window(home.path(), root.path());
        for (args, why) in [
            (["--project", "other", "ADC", "--format", "arrow"], "no open project is called other"),
            (["--project", "made", "Volts", "--format", "arrow"], "there is no track Volts"),
            (["--project", "made", "ADC", "--format", "pdf"], "there is no format pdf"),
            (["--project", "made", "ADC", "--format", "candump"], "does not go to candump"),
        ] {
            let ran = export(home.path(), &mut window, &args, &AnswerOwned::Once);
            assert_eq!(ran.status.code(), Some(2), "{args:?}: {ran:?}");
            assert!(told(&ran.stderr).contains(why), "{args:?}: {ran:?}");
            assert!(ran.stdout.is_empty(), "{args:?}");
        }
        assert_eq!(left(root.path()), 0);
    }
}
