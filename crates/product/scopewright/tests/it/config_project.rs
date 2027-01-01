//! `scopewright config show --project` (DATA-11), run as the binary: what holds in a project's file, and in a project open in
//! a window, each value with the place it comes from.

use std::path::Path;
use std::process::{Command, Output, Stdio};
use sw_capture::{Actor, ActorId, Captures, Tick};
use sw_data::settings;
use sw_py_testkit::PROJECT;
use sw_session_clock::SessionClock;

/// Who wrote what no command of the app wrote.
const SOMEBODY: Actor = Actor { id: ActorId(9), session: 0 };

/// A scratch home with the made project in it, which sets `values`, and the person's file holding `own`.
fn made(values: &[(&str, &str)], own: &str) -> tempfile::TempDir {
    let home = tempfile::tempdir().expect("a scratch folder");
    sw_py_testkit::whole(home.path()).expect("the project written");
    let clock = SessionClock::new([8; 16], Tick(0));
    let captures = Captures::open(&home.path().join(PROJECT), 2, clock).expect("the project opens");
    for (key, value) in values {
        settings::put(captures.store(), SOMEBODY, (*key, None), value).expect("put past the command");
    }
    captures.close().expect("closed");
    let folder = home.path().join("config").join("scopewright");
    std::fs::create_dir_all(&folder).expect("the config folder");
    std::fs::write(folder.join("scopewright.toml"), own).expect("the person's file");
    home
}

/// `scopewright config show args` in `home`, with `env` and nothing of this PC's settings or windows.
fn show(home: &Path, args: &[&str], env: &[(&str, &str)]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_scopewright"));
    command.args(["config", "show"]).args(args).current_dir(home).env_clear().stdin(Stdio::null());
    command
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("WW_RUNTIME_DIR", home)
        .env("NO_COLOR", "1");
    command.envs(env.iter().copied());
    command
}

fn ran(home: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    show(home, args, env).output().expect("the program runs")
}

fn told(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The line of `key` in what was printed.
fn line(ran: &Output, key: &str) -> String {
    let out = told(&ran.stdout);
    let line = out.lines().find(|line| line.starts_with(&format!("{key} = ")));
    line.unwrap_or_else(|| panic!("no {key}: {ran:?}")).to_owned()
}

#[test]
fn a_projects_values_lie_over_the_persons_file_and_say_so() {
    let values = [("timeline.fold_lanes", "false"), ("timeline.folded_height", "28")];
    let home = made(&values, "[timeline]\nfolded_height = 30\nspotlight = false\n");
    let ran = ran(home.path(), &["timeline", "--project", PROJECT], &[]);
    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(line(&ran, "timeline.fold_lanes"), format!("timeline.fold_lanes = false  # project file {PROJECT}"));
    assert_eq!(
        line(&ran, "timeline.folded_height"),
        format!("timeline.folded_height = 28  # project file {PROJECT}")
    );
    let spotlight = line(&ran, "timeline.spotlight");
    assert!(spotlight.starts_with("timeline.spotlight = false  # user file "), "{spotlight}");
    assert_eq!(line(&ran, "timeline.torch_width"), "timeline.torch_width = 24  # default");
    assert!(!told(&ran.stdout).contains("mcp."), "the section alone: {ran:?}");
}

#[test]
fn the_environment_wins_over_a_project_and_json_has_the_origins() {
    let home = made(&[("timeline.fold_lanes", "false"), ("timeline.folded_height", "28")], "");
    let env = [("SCOPEWRIGHT_TIMELINE_FOLD_LANES", "true")];
    let ran = ran(home.path(), &["timeline", "--json", "--project", PROJECT], &env);
    assert!(ran.status.success(), "{ran:?}");
    let json: serde_json::Value = serde_json::from_slice(&ran.stdout).expect("JSON");
    assert_eq!(json["timeline.fold_lanes"]["value"], true);
    assert_eq!(json["timeline.fold_lanes"]["origin"]["source"], "SCOPEWRIGHT_TIMELINE_FOLD_LANES");
    assert_eq!(json["timeline.folded_height"]["value"], 28);
    let origin = &json["timeline.folded_height"]["origin"];
    assert_eq!((&origin["source"], &origin["line"]), (&PROJECT.into(), &serde_json::Value::Null));
}

#[test]
fn what_a_project_may_not_set_is_a_warning_and_changes_nothing() {
    let home = made(&[("agents.write_anywhere", "true"), ("timeline.folded_height", "90")], "");
    let ran = ran(home.path(), &["--project", PROJECT], &[]);
    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(line(&ran, "agents.write_anywhere"), "agents.write_anywhere = false  # default");
    assert_eq!(line(&ran, "timeline.folded_height"), "timeline.folded_height = 22  # default");
    let warned = told(&ran.stderr);
    for key in ["agents.write_anywhere", "timeline.folded_height"] {
        assert!(warned.contains(&format!("the project's `{key}` is not used")), "{warned}");
    }
}

#[test]
fn a_project_that_is_not_there_is_refused() {
    let home = made(&[], "");
    let missing = ran(home.path(), &["--project", "nowhere/made.wwt"], &[]);
    assert_eq!(missing.status.code(), Some(2), "{missing:?}");
    assert!(told(&missing.stderr).contains("there is no file nowhere/made.wwt"), "{missing:?}");
    let window = ran(home.path(), &["--project", PROJECT, "--window", "1"], &[]);
    assert_eq!(window.status.code(), Some(2), "a file is in no window: {window:?}");
}

/// Over the socket of a window: only there is a project open.
#[cfg(unix)]
#[test]
fn a_project_open_in_the_app_is_read_by_its_name() {
    let home = made(&[("timeline.fold_lanes", "false")], "");
    let root = tempfile::tempdir().expect("a scratch folder");
    let (_session, mut h) = crate::export_cli::in_the_app::window(home.path(), root.path());
    let mut command = show(home.path(), &["timeline", "--project", "made"], &[]);
    let running = std::thread::spawn(move || command.output().expect("the program runs"));
    crate::keep::until(&mut h, "the command ends", |_| running.is_finished());
    let ran = running.join().expect("no panic");
    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(
        line(&ran, "timeline.fold_lanes"),
        "timeline.fold_lanes = false  # project file made, open in the app"
    );
}
