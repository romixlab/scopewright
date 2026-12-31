//! The scripts of `examples/`, which the skill for agents shows (AI-46), run as an agent runs them: `scopewright script check`,
//! then `scopewright script test` on the demo dongle.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The scripts of `examples/`.
fn scripts() -> Vec<PathBuf> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples");
    let entries = std::fs::read_dir(folder).expect("the examples are listed");
    let paths = entries.map(|entry| entry.expect("an entry is read").path());
    paths.filter(|path| path.extension().is_some_and(|extension| extension == "rhai")).collect()
}

/// How `scopewright script VERB FILE` ended, in a home of its own without settings and without the sources of Cargo.
fn script(verb: &str, file: &Path) -> Output {
    let home = tempfile::tempdir().expect("a scratch home");
    Command::new(env!("CARGO_BIN_EXE_scopewright"))
        .args(["script", verb])
        .arg(file)
        .current_dir(home.path())
        .env("HOME", home.path())
        .env_remove("CARGO_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_DATA_HOME")
        .stdin(Stdio::null())
        .output()
        .expect("the program runs")
}

#[test]
fn the_scripts_of_the_skill_check_clean_and_pass_on_the_demo() {
    let scripts = scripts();
    assert!(!scripts.is_empty(), "the skill shows a script");
    for file in scripts {
        let checked = script("check", &file);
        let told = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(0), "{}: {told}", file.display());
        assert!(!told.contains("warning:"), "{}: {told}", file.display());
        let tested = script("test", &file);
        assert_eq!(tested.status.code(), Some(0), "{}: {tested:?}", file.display());
        assert!(tested.stdout.starts_with(b"PASS "), "{}: {tested:?}", file.display());
    }
}
