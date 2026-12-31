//! `scopewright guide` (AI-31), run as the binary, with no app beside it.

use std::process::{Command, Output, Stdio};

/// The binary with `args` in a home of its own, where no app runs.
fn guide(args: &[&str]) -> Output {
    let home = tempfile::tempdir().expect("a scratch home");
    let mut command = Command::new(env!("CARGO_BIN_EXE_scopewright"));
    command.arg("guide").args(args).current_dir(home.path()).env("HOME", home.path());
    command
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_DATA_HOME")
        .env("XDG_RUNTIME_DIR", home.path());
    command.stdin(Stdio::null()).output().expect("the program runs")
}

/// What it prints for `args`, which it takes.
fn told(args: &[&str]) -> String {
    let ran = guide(args);
    assert!(ran.status.success(), "{args:?}: {ran:?}");
    String::from_utf8(ran.stdout).expect("text")
}

#[test]
fn the_guide_is_told_without_the_app() {
    let all = told(&[]);
    assert!(all.contains("\ncan: CAN buses and logs") && all.contains("\nfind: "), "{all}");
    let topic = sw_guide::topic("find").expect("a topic").text;
    assert_eq!(told(&["find"]).trim_end(), topic.trim_end());
    let area = told(&["--area", "can"]);
    assert!(area.starts_with("can: CAN buses and logs.") && area.contains("`session.can.dbc`"), "{area}");
}

#[test]
fn a_job_is_searched_by_its_words() {
    let found = told(&["--find", "filter a CAN bus by id"]);
    assert!(found.contains("`session.analyses.start` (`Filter`)"), "{found}");
    assert!(found.contains("`scopewright guide --area "), "a shell is told how to ask in a shell: {found}");
    let nothing = told(&["--find", "gtkwavy soup"]);
    assert!(nothing.starts_with("Found nothing for `gtkwavy`, `soup`."), "{nothing}");
}

#[test]
fn what_the_guide_has_not_says_what_it_has() {
    for (args, why) in [
        (["cooking"].as_slice(), "no such topic"),
        (&["buses"], "scopewright guide --area buses"),
        (&["--area", "cooking"], "no such area"),
        (&["find", "--area", "can"], "cannot be used with"),
    ] {
        let ran = guide(args);
        assert_eq!(ran.status.code(), Some(2), "{args:?}: {ran:?}");
        assert!(String::from_utf8_lossy(&ran.stderr).contains(why), "{args:?}: {ran:?}");
    }
}
