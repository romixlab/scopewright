//! The command line of `sw-site`, run as a person runs it.

use std::process::{Command, Output};

fn run(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sw-site"));
    command.args(args).env_remove("COMPLETE").env_remove("NO_COLOR").envs(env.iter().copied());
    command.output().expect("sw-site starts")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn the_version_names_the_commit() {
    let said = text(&run(&["--version"], &[]).stdout);
    let rest = said.strip_prefix(concat!("sw-site ", env!("CARGO_PKG_VERSION"), " (")).expect("the version first");
    assert!(rest.contains(", commit ") && rest.ends_with(")\n"), "{said}");
}

#[test]
fn each_help_ends_in_examples() {
    for args in [&["--help"][..], &["build", "--help"], &["serve", "--help"]] {
        let said = text(&run(args, &[]).stdout);
        let (_, examples) = said.split_once("Examples:\n").expect("examples");
        assert!(examples.contains("sw-site "), "{args:?}: {said}");
    }
}

#[test]
fn each_shell_gets_its_completion() {
    for shell in ["bash", "zsh", "fish"] {
        let output = run(&[], &[("COMPLETE", shell)]);
        assert!(output.status.success(), "{shell}");
        assert!(text(&output.stdout).contains("sw-site"), "{shell}");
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

/// A folder that looks like the root of the repository, so that the site is written outside of it.
#[cfg(unix)]
fn root() -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a scratch folder");
    for part in ["CHANGELOG.md", "README.md", "assets", "deploy", "features", "site"] {
        std::os::unix::fs::symlink(crate::root().join(part), folder.path().join(part)).expect("a link to the repository");
    }
    folder
}

#[cfg(unix)]
#[test]
fn a_preview_is_written_and_told_with_the_size_of_each_page() {
    let root = root();
    let release = crate::root().join("crates/product/sw_site_cli/tests/release/stable.json");
    let release = release.canonicalize().expect("the release is there");
    let mut command = Command::new(env!("CARGO_BIN_EXE_sw-site"));
    let command = command.current_dir(root.path()).args(["build", "--preview", "--release"]).arg(release);
    for _ in ["a new folder", "a folder with an earlier site"] {
        let output = command.output().expect("sw-site starts");
        let said = text(&output.stdout);
        assert!(output.status.success(), "{}", text(&output.stderr));
        assert!(said.contains("  index.html\n") && said.contains("  /download/\n"), "{said}");
        assert!(root.path().join("target/site/404.html").is_file());
    }
}

#[cfg(unix)]
#[test]
fn a_release_that_is_not_there_is_named_and_nothing_is_written() {
    let root = root();
    let mut command = Command::new(env!("CARGO_BIN_EXE_sw-site"));
    let output = command
        .current_dir(root.path())
        .args(["build", "--release", "nowhere/stable.json"])
        .output()
        .expect("sw-site starts");
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("nowhere/stable.json"), "{}", text(&output.stderr));
    assert!(!root.path().join("target").exists());
}
