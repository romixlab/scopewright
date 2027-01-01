//! The command line of `sw-web`, run as a person runs it.

use std::process::{Command, Output};

fn run(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sw-web"));
    command.args(args).env_remove("COMPLETE").env_remove("NO_COLOR").envs(env.iter().copied());
    command.output().expect("sw-web starts")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn the_version_names_the_commit() {
    let said = text(&run(&["--version"], &[]).stdout);
    let rest = said.strip_prefix(concat!("sw-web ", env!("CARGO_PKG_VERSION"), " (")).expect("the version first");
    assert!(rest.contains(", commit ") && rest.ends_with(")\n"), "{said}");
}

#[test]
fn each_help_ends_in_examples() {
    for args in [&["--help"][..], &["build", "--help"], &["serve", "--help"]] {
        let said = text(&run(args, &[]).stdout);
        let (_, examples) = said.split_once("Examples:\n").expect("examples");
        assert!(examples.contains("sw-web "), "{args:?}: {said}");
    }
}

#[test]
fn each_shell_gets_its_completion() {
    for shell in ["bash", "zsh", "fish"] {
        let output = run(&[], &[("COMPLETE", shell)]);
        assert!(output.status.success(), "{shell}");
        assert!(text(&output.stdout).contains("sw-web"), "{shell}");
    }
}

#[test]
fn colour_is_as_asked_for_and_a_wrong_call_exits_with_2() {
    let wrong = |colour: &str| run(&["--color", colour, "serve"], &[]);
    for (colour, is_coloured) in [("always", true), ("never", false), ("auto", false)] {
        let output = wrong(colour);
        assert_eq!(output.status.code(), Some(2), "{colour}");
        assert!(output.stdout.is_empty(), "{colour}");
        assert_eq!(text(&output.stderr).contains('\u{1b}'), is_coloured, "{colour}");
    }
}
