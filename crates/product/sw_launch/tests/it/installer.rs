//! The Windows installer end to end (PLAT-52): a silent install, `--self-check` through the launcher, an update to
//! a second, local release, a switch back, and an uninstall that leaves no file but the person's projects.
//!
//! It installs for the user running it, so it runs where nothing else is installed: release.yml's smoke job, with
//! the built installer in `SW_SETUP_EXE`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread;
use std::time::{Duration, Instant};

use ve_launch::{Install, ReleaseId};

/// The installer's AppId (deploy/scopewright.iss), the key of its uninstall entry.
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{9F94A3B9-6211-4A50-8860-799A2AF0575F}_is1";

/// Where Windows finds the program of `scopewright:` addresses (PLAT-86).
const LINKS_KEY: &str = r"HKCU\Software\Classes\scopewright";

/// How long the uninstaller may take: it copies itself to a temporary folder and returns at once.
const UNINSTALL_WAIT_MAX: Duration = Duration::from_secs(120);
const UNINSTALL_POLL: Duration = Duration::from_millis(500);

fn var(name: &str) -> PathBuf {
    PathBuf::from(env::var_os(name).unwrap_or_else(|| panic!("{name} is not set")))
}

fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

/// Runs `program` with `args`, which must succeed; answers what it printed.
fn run(program: &Path, args: &[&str]) -> String {
    let output = Command::new(program).args(args).output().expect("the program runs");
    let said = text(&output);
    assert!(output.status.success(), "{} {args:?} failed ({}): {said}", program.display(), output.status);
    said
}

/// The value of `name` under `key`, as `reg query` prints it; `None` when the key or the value is absent.
fn registry(key: &str, name: &str) -> Option<String> {
    let output = Command::new("reg").args(["query", key, "/v", name]).output().expect("reg runs");
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn path_holds(root: &Path) -> bool {
    let want = root.display().to_string().to_lowercase();
    registry(r"HKCU\Environment", "Path").is_some_and(|path| path.to_lowercase().contains(&want))
}

fn current(install: &Install) -> ReleaseId {
    install.state().expect("a state").current.expect("a current release")
}

#[test]
#[ignore = "installs for the user: release.yml's smoke job runs it with SW_SETUP_EXE, the built installer"]
fn the_installer_installs_updates_switches_and_uninstalls() {
    let setup = var("SW_SETUP_EXE");
    let root = var("LOCALAPPDATA").join(r"Programs\Scopewright");
    let start_menu = var("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs\Scopewright.lnk");
    let desktop = var("USERPROFILE").join(r"Desktop\Scopewright.lnk");
    assert!(!root.exists(), "{} exists before the install", root.display());

    let log = env::temp_dir().join("scopewright-setup.log");
    let output = Command::new(&setup)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .arg(format!("/LOG={}", log.display()))
        .output()
        .expect("the installer runs");
    let setup_log = fs::read_to_string(&log).unwrap_or_default();
    assert!(output.status.success(), "the install failed ({}): {setup_log}", output.status);

    let launcher = root.join("Scopewright.exe");
    let install = Install::new(&root, sw_launch::LAUNCHER.program);
    let first = current(&install);
    assert_eq!(install.state().expect("a state").good.as_ref(), Some(&first), "installed as good: {setup_log}");
    for file in [sw_launch::LAUNCHER.program, sw_launch::LAUNCHER_FILE, "sw_worker.exe"] {
        assert!(install.release_dir(&first).join(file).is_file(), "release {first} lacks {file}");
    }
    assert!(launcher.is_file() && root.join("scopewright.ico").is_file(), "the launcher and the icon");
    assert!(start_menu.is_file(), "the Start menu entry");
    assert!(!desktop.exists(), "no desktop icon unless asked for");
    assert!(path_holds(&root), "the install folder on the user's PATH");
    assert!(registry(LINKS_KEY, "URL Protocol").is_some(), "links open with the app");
    let entry = registry(UNINSTALL_KEY, "DisplayVersion").expect("the uninstall entry");
    assert!(entry.contains(first.as_str().split('-').next().unwrap_or_default()), "{entry}");

    let checked = run(&launcher, &["--self-check"]);
    assert!(checked.contains(&format!("release {first} of")) && checked.contains("current, good"), "{checked}");

    run(&launcher, &["self", "install", "--local"]);
    let local = current(&install);
    assert_eq!(local.as_str(), format!("{first}-local1"));
    let checked = run(&launcher, &["--self-check"]);
    assert!(checked.contains(&format!("release {local} of")) && checked.contains("on trial"), "{checked}");

    run(&launcher, &["self", "switch", first.as_str()]);
    let checked = run(&launcher, &["--self-check"]);
    assert!(checked.contains(&format!("release {first} of")) && checked.contains("current, good"), "{checked}");

    let projects = var("USERPROFILE").join(r"Scopewright\projects");
    fs::create_dir_all(&projects).expect("a projects folder");
    let kept = projects.join("smoke-test-keep.txt");
    fs::write(&kept, "the person's work").expect("a project file");

    let uninstaller = root.join("unins000.exe");
    run(&uninstaller, &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]);
    let started = Instant::now();
    while (root.exists() || registry(UNINSTALL_KEY, "DisplayVersion").is_some()) && started.elapsed() < UNINSTALL_WAIT_MAX {
        thread::sleep(UNINSTALL_POLL);
    }
    let left: Vec<_> = fs::read_dir(&root).map(|dir| dir.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    assert!(!root.exists(), "the uninstall left {left:?}");
    assert!(registry(UNINSTALL_KEY, "DisplayVersion").is_none(), "the uninstall entry is gone");
    assert!(!start_menu.exists(), "the Start menu entry is gone");
    assert!(!path_holds(&root), "the PATH entry is gone");
    assert!(registry(LINKS_KEY, "URL Protocol").is_none(), "links are no longer the app's");
    assert!(kept.is_file(), "the person's projects stay");
    fs::remove_file(&kept).expect("the test's own file removed");
}
