//! What a program gets of the place the app was started from (AI-26). A test cannot change its own variables, so each part
//! runs in a process of its own, started as the app would be: from another app's tile, in another terminal.

use crate::tile::{command, is_off, looked};
use crate::{Bench, until};
use egui_kittest::kittest::Queryable as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

/// This program.
fn me() -> PathBuf {
    std::env::current_exe().expect("this program has a path")
}

/// The login shell. Asked for its environment it runs the question; as a program it notes its variables, a line each.
const SHELL: &str = r#"#!/bin/sh
if [ "$1" = -l ]; then eval "$4"; exit; fi
for name in SCOPEWRIGHT_WINDOW SCOPEWRIGHT_TILE TMUX TERM_PROGRAM TERM COLORTERM; do
    eval "echo \"$name=\$$name\""
done > "$HOME/part"
mv "$HOME/part" "$HOME/said"
"#;

/// A home folder with the login shell, and in the folder installers use a script whose interpreter lies beside it. The
/// folder is beside this program, so a link to it can be made there.
fn home() -> TempDir {
    let home = tempfile::tempdir_in(me().parent().expect("a folder")).expect("a scratch folder");
    let bin = home.path().join(".local/bin");
    std::fs::create_dir_all(&bin).expect("the installers' folder");
    let files = [
        (home.path().join("shell"), SHELL),
        (bin.join("sw-script"), "#!/usr/bin/env sw-helper\n"),
        (bin.join("sw-helper"), "#!/bin/sh\necho helped > \"$HOME/part\"\nmv \"$HOME/part\" \"$HOME/said\"\n"),
        (bin.join("gemini"), "#!/bin/sh\n"),
    ];
    for (file, text) in files {
        std::fs::write(&file, text).expect("a script");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("it may be run");
    }
    home
}

/// Runs the ignored test `part` as `program`, with the home folder `home`, as if from a tile of another app in tmux.
fn run(program: &Path, part: &str, home: &TempDir) {
    let mut app = Command::new(program);
    app.args(["--ignored", "--exact", "--nocapture", &format!("inherited::{part}")]);
    app.env("HOME", home.path()).env("SHELL", home.path().join("shell")).env("PATH", "/usr/bin:/bin");
    app.env("SCOPEWRIGHT_WINDOW", "9").env("SCOPEWRIGHT_TILE", "of another app");
    app.env("TMUX", "/tmp/tmux")
        .env("TERM_PROGRAM", "tmux")
        .env("TERM", "linux")
        .env("COLORTERM", "none");
    let output = app.output().expect("it starts");
    let text = String::from_utf8_lossy(&output.stdout);
    let is_run = output.status.success() && text.contains("1 passed");
    assert!(is_run, "{part}: {text}\n{}", String::from_utf8_lossy(&output.stderr));
}

/// What the program in the tile noted in the home folder.
fn said(what: &str, mut step: impl FnMut()) -> String {
    let file = std::env::home_dir().expect("the home folder").join("said");
    until(what, || {
        step();
        std::fs::read_to_string(&file).ok()
    })
}

#[test]
fn a_shell_gets_nothing_of_the_tile_and_terminal_the_app_was_started_from() {
    run(&me(), "part_shell", &home());
}

#[test]
#[ignore = "runs in a process of its own, started by the test above"]
fn part_shell() {
    let bench = Bench::new();
    let mut h = bench.tile();
    looked(&mut h);
    h.get_by_label("Shell").scroll_to_me();
    h.run_steps(4);
    h.get_by_label("Shell").click();
    let said = said("the shell's variables", || h.step());
    let wanted = "SCOPEWRIGHT_WINDOW=\nSCOPEWRIGHT_TILE=\nTMUX=\nTERM_PROGRAM=\nTERM=xterm-256color\nCOLORTERM=truecolor\n";
    assert_eq!(said, wanted);
}

#[test]
fn a_script_finds_its_interpreter_beside_it() {
    run(&me(), "part_script", &home());
}

#[test]
#[ignore = "runs in a process of its own, started by the test above"]
fn part_script() {
    let bench = Bench::new();
    let mut h = bench.tile();
    command(&mut h, "sw-script");
    assert_eq!(said("the script's interpreter", || h.step()), "helped\n");
}

#[test]
fn gemini_is_not_connected_once_the_apps_file_is_gone() {
    let home = home();
    let link = home.path().join("app");
    std::fs::hard_link(me(), &link).expect("a second name of this program");
    run(&link, "part_connect", &home);
}

#[test]
#[ignore = "runs in a process of its own, started by the test above"]
fn part_connect() {
    let bench = Bench::new();
    // As an update that replaces the file does: the system tells another path from here on.
    std::fs::remove_file(me()).expect("the second name goes");
    let mut h = bench.tile();
    looked(&mut h);
    assert!(is_off(&h, "Connect"), "Gemini would keep the path of a program that is gone");
}
