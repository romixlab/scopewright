//! An agent on another PC (AI-32), with a script in place of `ssh` that runs on this one what it is told to run there.

use crate::tile::{is_off, looked, press, restored, screen};
use crate::{Bench, FAKE, until};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use sw_agent::{Here, PROOF_WORD, Preset, Remote, TileId};
use sw_agent_ui::AgentWidget;
use ve_widget::Widget as _;

/// Writes the script `text` that may be run.
pub(crate) fn script(file: &Path, text: &str) {
    std::fs::write(file, format!("#!/bin/sh\n{text}")).expect("a scratch file");
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o700)).expect("it may be run");
}

/// Makes `bench` a PC with an `ssh`, which writes down its arguments, and with `command` kept as an agent on the PC `build`.
pub(crate) fn with_remote(bench: &Bench, preset: Preset, command: String) -> PathBuf {
    let ssh = bench.folder.path().join("ssh");
    script(
        &ssh,
        "printf '%s\\n' \"$@\" >\"$0.args\"\nfor word; do last=$word; done\nexec /bin/sh -c \"$last\"\n",
    );
    let remote = Remote {
        name: "mine".to_owned(),
        host: "ann@build.example.org".to_owned(),
        preset,
        command,
        folder: bench.folder.path().display().to_string(),
    };
    let here = Here {
        programs: [("ssh".to_owned(), ssh.clone())].into(),
        remotes: vec![remote],
        ..Here::default()
    };
    let file = bench.folder.path().join("agents.json");
    here.write(&file).expect("a scratch file");
    bench.commands.agents().keep_in(file.clone());
    bench.commands.agents().set_window(Some(bench.host.window().number()));
    file
}

/// Waits until the screen has `text`; the screen as one line.
pub(crate) fn shown(h: &mut Harness<'_, AgentWidget>, text: &str) -> String {
    until(text, || {
        h.step();
        let line = screen(h).split_whitespace().collect::<Vec<_>>().join(" ");
        line.contains(text).then_some(line)
    })
}

/// The word after `name` on the screen `line`.
fn word<'a>(line: &'a str, name: &str) -> &'a str {
    line.split_once(name).and_then(|(_, rest)| rest.split_whitespace().next()).expect("it is there")
}

#[test]
fn an_agent_there_joins_the_session_through_the_bridge_it_finds() {
    let bench = Bench::new();
    // The bridge takes the Scopewright installed there when that one knows the way.
    let bin = bench.folder.path().join("bin");
    std::fs::create_dir(&bin).expect("a scratch folder");
    script(
        &bin.join("scopewright"),
        &format!("[ \"$2\" = --help ] && echo {PROOF_WORD} && exit\nexec {FAKE} mcp\n"),
    );
    let command = format!("PATH={}:$PATH {FAKE} --server $SCOPEWRIGHT_MCP", bin.display());
    with_remote(&bench, Preset::Other, command);
    let mut h = bench.tile();
    looked(&mut h);
    press(&mut h, "mine", 0);
    shown(&mut h, "ready");
    let light = h.state().frame_spec().led.expect("an agent has a light");
    assert!(light.1.starts_with("Connected to Scopewright"), "{light:?}");
    assert_eq!(bench.actors(), ["person", "Command@build"], "under the name with its PC");
    let kept = serde_json::to_string(h.state()).expect("a tile is kept");
    assert!(!kept.contains("build"), "the project names no PC: {kept}");
}

#[test]
fn an_agent_there_joins_the_session_without_a_scopewright_there() {
    let bench = Bench::new();
    let bin = bench.folder.path().join("bin");
    std::fs::create_dir(&bin).expect("a scratch folder");
    script(&bin.join("scopewright"), "exit 1\n");
    // As socat connects, with what every PC of the tests has.
    let socat = "[ \"$1\" = - ] || exit 1\nat=${2#TCP:}\nexec bash -c 'exec 5<>\"/dev/tcp/$1/$2\"; cat <&5 & cat >&5; kill $!' - \"${at%:*}\" \"${at##*:}\"\n";
    script(&bin.join("socat"), socat);
    let command = format!("PATH={}:$PATH {FAKE} --server $SCOPEWRIGHT_MCP", bin.display());
    with_remote(&bench, Preset::Other, command);
    let mut h = bench.tile();
    looked(&mut h);
    press(&mut h, "mine", 0);
    shown(&mut h, "ready");
    assert_eq!(bench.actors(), ["person", "Command@build"]);
}

#[test]
fn the_token_is_in_no_argument_and_its_folder_goes_with_the_agent() {
    let bench = Bench::new();
    let command = "echo token=$SCOPEWRIGHT_TILE run=$SCOPEWRIGHT_RUN; ls -ld $SCOPEWRIGHT_RUN; echo here=$(pwd) end; cat";
    with_remote(&bench, Preset::Other, command.to_owned());
    let mut h = bench.tile();
    looked(&mut h);
    press(&mut h, "mine", 0);
    let line = shown(&mut h, " end");
    let (token, run) = (word(&line, "token="), word(&line, "run="));
    assert_eq!(token.len(), 32, "{line}");
    assert!(line.contains("drwx------"), "{line}");
    assert!(!line.contains("SCOPEWRIGHT-TILE"), "the terminal repeats nothing: {line}");
    let args = std::fs::read_to_string(bench.folder.path().join("ssh.args")).expect("it ran");
    assert!(args.contains("ann@build.example.org") && !args.contains(token));
    assert!(Path::new(run).is_dir());

    let tile = bench.commands.agents().seats().first().expect("it runs").tile;
    bench.commands.agents().end(tile);
    until("the end of its folder", || (!Path::new(run).exists()).then_some(()));
}

#[test]
fn claude_there_is_resumed_by_its_id_after_the_connection_was_lost() {
    let bench = Bench::new();
    let claude = bench.folder.path().join("claude-there");
    script(&claude, "echo \"args: $* end\"\nexit 255\n");
    let file = with_remote(&bench, Preset::Claude, claude.display().to_string());
    let mut h = bench.tile();
    looked(&mut h);
    press(&mut h, "mine", 0);
    let first = shown(&mut h, " end");
    assert!(first.contains("mcp.json"), "{first}");
    until("the end", || {
        h.step();
        h.query_by_label_contains("Claude@build was cut off").map(drop)
    });
    let kept = serde_json::to_string(h.state()).expect("a tile is kept");
    let of_tile: serde_json::Value = serde_json::from_str(&kept).expect("it is JSON");
    let tile: TileId = serde_json::from_value(of_tile["tile"].clone()).expect("it has a number");
    drop(h);
    bench.commands.agents().end(tile);

    // The project opened again offers it, and this PC knows where it ran.
    let mut again = restored(&bench, &kept);
    looked(&mut again);
    until("where it ran", || {
        again.step();
        again.query_by_label("Claude@build is not running").map(drop)
    });
    press(&mut again, "Resume", 0);
    let resumed = shown(&mut again, " end");
    let whole = |line: &str, name: &str| {
        // The terminal breaks a long word at its edge.
        let after = line.split_once(name).expect("it is there").1.replace(' ', "");
        after.trim_end_matches("end").to_owned()
    };
    assert_eq!(whole(&resumed, "--resume "), whole(&first, "--session-id "), "{resumed}");
    let here = Here::read(&file).expect("it is kept");
    assert_eq!(here.remotes.len(), 1);
    assert!(here.folders.is_empty(), "no folder of another PC is kept as one of this");
}

#[test]
fn the_page_says_why_nothing_starts_there_and_forgets_on_demand() {
    let bench = Bench::new();
    let file = with_remote(&bench, Preset::Other, "true".to_owned());
    let mut h = bench.tile();
    looked(&mut h);
    assert!(is_off(&h, "Start on that PC"), "no PC is named");
    h.get_by_label("PC").focus();
    h.run_steps(2);
    h.get_by_label("PC").type_text("-oProxyCommand=x");
    h.run_steps(2);
    assert!(is_off(&h, "Start on that PC"), "an option is no PC");
    press(&mut h, "Forget", 0);
    until("the list without it", || {
        h.step();
        h.query_by_label("mine").is_none().then_some(())
    });
    assert!(Here::read(&file).expect("it is kept").remotes.is_empty());

    bench.commands.agents().set_door(None);
    press(&mut h, "Look again", 0);
    looked(&mut h);
    until("the reason", || {
        h.step();
        h.query_by_label_contains("No agent of another PC can connect").map(drop)
    });
}

/// Starts a tile of `bench` whose program goes on, then another tile of the same mark, as the same tile is after its
/// connection was lost; the process of the first, and the second.
fn started_again(bench: &Bench, file: &Path) -> (u32, Harness<'static, AgentWidget>, Harness<'static, AgentWidget>) {
    started_after(bench, file, || {})
}

/// [started_again], with `between` done before the second start.
fn started_after(
    bench: &Bench,
    file: &Path,
    between: impl FnOnce(),
) -> (u32, Harness<'static, AgentWidget>, Harness<'static, AgentWidget>) {
    let mut first = bench.tile();
    looked(&mut first);
    press(&mut first, "mine", 0);
    let line = shown(&mut first, " is up");
    let pid = word(&line, "at=").parse().expect("the number of a process");
    let mut here = Here::read(file).expect("it is kept");
    let kept = here.tiles.values().next().cloned().expect("the first tile");
    here.tiles.insert(TileId(8), kept);
    here.write(file).expect("a scratch file");
    let mut again = restored(bench, r#"{"tile":8,"preset":"other","name":"Command"}"#);
    looked(&mut again);
    between();
    press(&mut again, "Start again", 0);
    (pid, first, again)
}

/// Whether the process `pid` runs.
fn runs(pid: u32) -> bool {
    let asked = std::process::Command::new("kill").args(["-0", &pid.to_string()]).output();
    asked.expect("the system has kill").status.success()
}

#[test]
fn a_start_ends_what_still_runs_there_of_its_tile() {
    let bench = Bench::new();
    // One that takes no notice of a lost terminal.
    let command = "trap '' HUP TERM; echo at=$$ is up; for i in 1 2 3 4 5 6; do sleep 10; done";
    let file = with_remote(&bench, Preset::Other, command.to_owned());
    let (pid, _first, mut again) = started_again(&bench, &file);
    let line = shown(&mut again, " is up");
    assert!(line.contains("ends the run of this tile"), "{line}");
    assert!(!runs(pid), "the first run is over before the second begins: {line}");
    let second = word(&line, "at=");
    assert!(runs(second.parse().expect("a number")), "the second goes on");
    let killed = std::process::Command::new("kill").args(["-9", second]).status();
    assert!(killed.expect("the system has kill").success(), "nothing of the test stays");
}

#[test]
fn a_start_follows_no_link_and_reads_no_pipe() {
    let bench = Bench::new();
    let file = with_remote(&bench, Preset::Other, "echo at=$$ is up; cat".to_owned());
    let there = bench.folder.path().join("there");
    std::fs::create_dir(&there).expect("a scratch folder");
    let ssh = format!("for word; do last=$word; done\nXDG_RUNTIME_DIR={} exec /bin/sh -c \"$last\"\n", there.display());
    script(&bench.folder.path().join("ssh"), &ssh);
    let kept = bench.folder.path().join("kept");
    let (pid, _first, mut again) = started_after(&bench, &file, || {
        let mut runs = std::fs::read_dir(&there).expect("it is there");
        let run = runs.next().expect("one start").expect("it is read").path();
        std::fs::rename(&run, &kept).expect("the same disk");
        std::os::unix::fs::symlink(&kept, there.join("scopewright-link")).expect("a link");
        let piped = there.join("scopewright-pipe");
        std::fs::create_dir(&piped).expect("a scratch folder");
        std::fs::copy(kept.join("tile"), piped.join("tile")).expect("the mark");
        let made = std::process::Command::new("mkfifo").arg(piped.join("pid")).status();
        assert!(made.expect("the system has mkfifo").success());
    });
    let line = shown(&mut again, " is up");
    assert!(!line.contains("ends the run"), "{line}");
    assert!(runs(pid), "what a link leads to is left alone");
    assert!(kept.join("pid").exists());
}

#[test]
fn a_start_says_when_it_cannot_end_the_run_there() {
    let bench = Bench::new();
    let file = with_remote(&bench, Preset::Other, "echo at=$$ is up; cat".to_owned());
    let bin = bench.folder.path().join("bin");
    std::fs::create_dir(&bin).expect("a scratch folder");
    script(&bin.join("ps"), "exit 1\n");
    let ssh = format!("for word; do last=$word; done\nPATH={}:$PATH exec /bin/sh -c \"$last\"\n", bin.display());
    script(&bench.folder.path().join("ssh"), &ssh);
    let (pid, _first, mut again) = started_again(&bench, &file);
    let line = shown(&mut again, "Ctrl+C does not");
    assert!(line.contains("could not be ended") && !line.contains("at="), "{line}");
    assert!(runs(pid));
}
