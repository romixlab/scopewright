//! `scopewright self` and `--self-check` (PLAT-52), run as the binary from a release folder as a package unpacks.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ve_launch::Install;

/// The app's own program, copied with a stand-in launcher and worker, the desktop entry and the icon into `dir`.
fn package(dir: &Path) -> PathBuf {
    fs::create_dir_all(dir).expect("a package folder");
    let program = dir.join("scopewright");
    fs::copy(env!("CARGO_BIN_EXE_scopewright"), &program).expect("the program copied");
    fs::write(dir.join(sw_launch::LAUNCHER_FILE), "a stand-in launcher").expect("a launcher");
    fs::write(dir.join(sw_decode::WORKER_FILE), "a stand-in worker").expect("a worker");
    let deploy = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy");
    for file in ["scopewright.desktop", "scopewright.svg"] {
        fs::copy(deploy.join(file), dir.join(file)).expect("a deploy file copied");
    }
    program
}

/// Runs `program` with `args` in a home of its own, without the launcher's variables.
fn run(program: &Path, home: &Path, args: &[&str]) -> Output {
    let output = Command::new(program)
        .args(args)
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .env_remove(ve_launch::launch::ENV_ROOT)
        .output()
        .expect("the program runs");
    assert!(
        output.status.success(),
        "{args:?} failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn self_install_keeps_the_release_places_the_launcher_and_switches_back() {
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let home = scratch.path().join("home");
    let program = package(&scratch.path().join("pkg"));

    let said = text(&run(&program, &home, &["self", "install"]));
    let root = home.join(".local/lib/scopewright");
    let install = Install::new(&root, "scopewright");
    let state = install.state().expect("a state");
    let first = state.current.clone().expect("a current release");
    assert_eq!(state.good.as_ref(), Some(&first), "installed as good: {said}");
    assert!(said.contains(first.as_str()), "{said}");
    assert!(home.join(".local/bin/scopewright").is_file(), "the launcher on PATH");
    let entry = fs::read_to_string(home.join(".local/share/applications/scopewright.desktop")).expect("the desktop entry");
    let starts = entry.lines().find(|line| line.starts_with("Exec=")).expect("a program");
    assert!(
        starts.ends_with(" %u") && entry.contains("x-scheme-handler/scopewright;"),
        "it takes links: {entry}"
    );

    // from the kept release, as the launcher runs it: its release.toml stays behind
    let kept = install.release_dir(&first).join("scopewright");
    let said = text(&run(&kept, &home, &["self", "install", "--local"]));
    let local = install.state().expect("a state").current.expect("a current release");
    assert_eq!(local.as_str(), format!("{first}-local1"), "{said}");
    assert!(said.contains("on trial"), "{said}");
    let info = install.release_info(&local).expect("the local build's release.toml");
    assert_eq!(info.source, ve_launch::Source::Local, "its own release.toml");

    let listed = text(&run(&program, &home, &["self", "releases"]));
    assert!(listed.contains(&format!("{first}-local1")) && listed.contains("installed"), "{listed}");

    run(&program, &home, &["self", "switch", first.as_str()]);
    let state = install.state().expect("a state");
    assert_eq!((state.current.as_ref(), state.trial), (Some(&first), None), "back on the good release");
}

#[test]
fn self_switch_refuses_a_release_not_kept() {
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let home = scratch.path().join("home");
    let program = package(&scratch.path().join("pkg"));
    run(&program, &home, &["self", "install"]);
    let refused = Command::new(&program)
        .args(["self", "switch", "0.0.1-0000000"])
        .env("HOME", &home)
        .env_remove("XDG_DATA_HOME")
        .output()
        .expect("the program runs");
    assert!(!refused.status.success(), "a release not kept is refused");
    assert!(String::from_utf8_lossy(&refused.stderr).contains("no release 0.0.1-0000000"), "{refused:?}");
}

#[test]
fn the_self_check_names_the_release_the_launcher_started() {
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let home = scratch.path().join("home");
    let program = package(&scratch.path().join("pkg"));
    let alone = text(&run(&program, &home, &["--self-check"]));
    assert!(alone.contains("not started by a launcher"), "{alone}");

    run(&program, &home, &["self", "install"]);
    let root = home.join(".local/lib/scopewright");
    let install = Install::new(&root, "scopewright");
    let id = install.state().expect("a state").current.expect("a current release");
    let check = || {
        Command::new(install.release_dir(&id).join("scopewright"))
            .arg("--self-check")
            .env(ve_launch::launch::ENV_ROOT, &root)
            .env(ve_launch::launch::ENV_RELEASE, id.as_str())
            .env(ve_launch::launch::ENV_TRIAL, "0")
            .env(ve_launch::launch::ENV_LAUNCHER, home.join(".local/bin/scopewright"))
            .output()
            .expect("the release runs")
    };
    let checked = check();
    let said = text(&checked);
    assert!(checked.status.success(), "{checked:?}");
    assert!(said.contains(&format!("release {id} of {}: current, good", root.display())), "{said}");

    fs::remove_file(install.release_dir(&id).join(sw_decode::WORKER_FILE)).expect("the worker taken away");
    let checked = check();
    assert!(!checked.status.success(), "a release without its decoder worker is incomplete");
    assert!(String::from_utf8_lossy(&checked.stderr).contains(sw_decode::WORKER_FILE), "{checked:?}");
}

#[test]
fn self_uninstall_removes_what_the_install_placed_and_keeps_the_settings() {
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let home = scratch.path().join("home");
    let program = package(&scratch.path().join("pkg"));
    run(&program, &home, &["self", "install"]);
    let settings = home.join(".config/scopewright/scopewright.toml");
    fs::create_dir_all(settings.parent().expect("a folder")).expect("the settings folder");
    fs::write(&settings, "").expect("the settings");

    let said = text(&run(&program, &home, &["self", "uninstall"]));
    assert!(said.contains("settings, logs and projects stay"), "{said}");
    for placed in [
        ".local/bin/scopewright",
        ".local/lib/scopewright",
        ".local/share/applications/scopewright.desktop",
        ".local/share/icons/hicolor/scalable/apps/scopewright.svg",
    ] {
        assert!(!home.join(placed).exists(), "{placed} is left: {said}");
    }
    assert!(settings.is_file(), "the settings stay");

    let again = text(&run(&program, &home, &["self", "uninstall"]));
    assert!(again.contains("nothing to remove"), "{again}");
}
