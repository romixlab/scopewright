//! `scopewright chart` (AI-43), run as the binary.

use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const LINE: &str = r#"{"chart":1,"kind":"fit","title":"A resistor","data":{"csv":"iv.csv"},"input":{"x":"I","y":"U"}}"#;

/// The binary with `args` in the folder `home`, which holds a description and its numbers in `of/`.
fn chart(home: &Path, args: &[&str]) -> Output {
    fs::create_dir_all(home.join("of")).expect("a folder");
    fs::write(home.join("of/line.json"), LINE).expect("written");
    fs::write(home.join("of/iv.csv"), "I (mA),U (V)\n1,0.5\n2,1.1\n3,1.4\n4,2.0\n").expect("written");
    let mut command = Command::new(env!("CARGO_BIN_EXE_scopewright"));
    command.arg("chart").args(args).current_dir(home).env("HOME", home);
    command.env_remove("XDG_CONFIG_HOME").env_remove("XDG_DATA_HOME");
    command.stdin(Stdio::null()).output().expect("the program runs")
}

fn told(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_chart_is_drawn_from_a_file_and_the_table_beside_it() {
    let home = tempfile::tempdir().expect("a scratch home");
    let ran = chart(home.path(), &["of/line.json", "-o", "line.svg"]);
    assert!(ran.status.success(), "{ran:?}");
    assert!(told(&ran.stdout).contains("b: 480 V/A"), "{ran:?}");
    assert!(told(&ran.stdout).contains("assumed: "), "{ran:?}");
    assert!(fs::read(home.path().join("line.svg")).expect("written").starts_with(b"<svg"));

    // drawn again, over the first one, and told for a program
    let ran = chart(home.path(), &["of/line.json", "-o", "line.svg", "--json"]);
    let answer: Value = serde_json::from_slice(&ran.stdout).expect("one object");
    assert_eq!((answer["path"].as_str(), answer["kind"].as_str()), (Some("line.svg"), Some("fit")));
}

#[test]
fn what_makes_no_chart_says_why_and_writes_nothing() {
    let home = tempfile::tempdir().expect("a scratch home");
    for (args, why) in [
        (["of/line.json", "-o", "line.jpg"].as_slice(), "no .svg, .pdf or .png"),
        (&["of/iv.csv", "-o", "line.svg"], "makes no chart"),
        (&["gone.json"], "cannot be read"),
        (&["--about", "pie"], "no kind of chart"),
        (&[], "FILE"),
    ] {
        let ran = chart(home.path(), args);
        assert_eq!(ran.status.code(), Some(2), "{args:?}: {ran:?}");
        assert!(told(&ran.stderr).contains(why), "{args:?}: {ran:?}");
    }
    assert!(!home.path().join("line.svg").exists());
}

#[test]
fn the_kinds_are_told_without_a_file() {
    let home = tempfile::tempdir().expect("a scratch home");
    let all = told(&chart(home.path(), &["--about"]).stdout);
    assert!(all.lines().any(|line| line.starts_with("bode ")), "{all}");
    let one: Value = serde_json::from_slice(&chart(home.path(), &["--about", "bode"]).stdout).expect("JSON");
    assert_eq!(one["kind"]["example"]["kind"], "bode");
}
