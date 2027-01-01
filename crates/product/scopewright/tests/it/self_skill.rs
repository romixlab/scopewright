//! The skill for coding agents in the folders of made-up homes (AI-47): through the program, through the window, and nothing
//! else.

use crate::keep::until;
use crate::ui::{Settled, app};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use sw_agent_skill::{SKILL_FOLDER, Skill};

const RELEASE: &str = "0.1.0-aaaaaaa";

/// A home folder and an install with one release, in `scratch`; where agents look for the skill.
fn skill(scratch: &Path) -> (Skill, PathBuf) {
    let (home, root) = (scratch.join("home"), scratch.join("install"));
    let release = root.join("releases").join(RELEASE);
    fs::create_dir_all(release.join(SKILL_FOLDER)).expect("a release");
    fs::write(release.join(SKILL_FOLDER).join("SKILL.md"), "the skill\n").expect("a skill");
    fs::create_dir(&home).expect("a home");
    let place = home.join(".agents/skills/scopewright");
    (Skill::new(home, root, Some((RELEASE, &release))), place)
}

/// Turns the wheel over the page of the Settings window until its end, where the buttons of the skill are, stands still in
/// view: the window is lower than the page.
fn to_the_end(h: &mut Harness<'static, Settled>) {
    h.hover_at(egui::pos2(470.0, 300.0));
    h.event(egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -4000.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    let before = Cell::new(None);
    until(h, "the button stands still in the window", |h| {
        let now = h.get_by_label("Install the skill").rect();
        let edge = h.get_by_label("Resize window bottom edge").rect();
        before.replace(Some(now)) == Some(now) && now.max.y < edge.min.y
    });
}

#[test]
fn a_click_installs_what_is_shown_above_it_and_another_two_take_it_away() {
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let (skill, place) = skill(scratch.path());
    let mut h = app();
    h.set_size(egui::vec2(1100.0, 1600.0));
    let ctx = h.ctx.clone();
    h.state_mut().app_mut().use_skill(&ctx, Ok(skill));
    h.state_mut().app_mut().open_settings("mcp");
    until(&mut h, "the places are read", |h| h.query_by_label("Not installed").is_some());
    h.get_by_label(&place.display().to_string());
    h.get_by_label_contains("nothing is there; an install makes");
    assert!(!scratch.path().join("home/.agents").exists(), "a look writes nothing");

    to_the_end(&mut h);
    h.get_by_label("Install the skill").click();
    until(&mut h, "it is installed", |h| h.query_by_label("Installed").is_some());
    assert_eq!(fs::read_to_string(place.join("SKILL.md")).expect("the skill"), "the skill\n");

    h.get_by_label("Remove the skill…").click();
    h.run_steps(4);
    assert!(place.join("SKILL.md").is_file(), "it asks first");
    h.get_by_label("Confirm remove").click();
    until(&mut h, "it is removed", |h| h.query_by_label("Not installed").is_some());
    assert!(fs::symlink_metadata(&place).is_err());
}

#[test]
fn a_window_without_an_install_shows_the_button_off_with_the_reason() {
    let mut h = app();
    h.set_size(egui::vec2(1100.0, 1600.0));
    let ctx = h.ctx.clone();
    h.state_mut().app_mut().use_skill(&ctx, Err("not started from an install".to_owned()));
    h.state_mut().app_mut().open_settings("mcp");
    until(&mut h, "the reason is shown", |h| h.query_by_label("not started from an install").is_some());
    assert!(h.get_by_label("Install the skill").accesskit_node().is_disabled());
}

/// The files with Rust code of `folder` and all in it, without those of tests.
fn sources(folder: &Path, into: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).expect("a folder of the repository") {
        let path = entry.expect("readable").path();
        if path.is_dir() {
            if path.file_name().is_none_or(|name| name != "tests" && name != "target") {
                sources(&path, into);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            into.push(path);
        }
    }
}

/// The person's hand is made by the button and by the answer at a terminal. A third place could be reached by what is no
/// person.
#[test]
fn the_persons_hand_is_made_by_the_button_and_at_the_terminal_alone() {
    let mut files = Vec::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), &mut files);
    let mut made = Vec::new();
    for file in files.iter().filter(|file| !file.ends_with("sw_agent_skill/src/skill.rs")) {
        let text = fs::read_to_string(file).expect("a source file is text");
        for line in text.lines().filter(|line| line.contains("::at_the_window") || line.contains("::at_a_terminal")) {
            made.push((file.clone(), line.trim().to_owned()));
        }
    }
    made.sort();
    let [(at_a_terminal, _), (at_the_window, _)] = made.as_slice() else {
        panic!("one place each: {made:#?}")
    };
    assert!(at_a_terminal.ends_with("scopewright/src/self_skill.rs"), "{}", at_a_terminal.display());
    assert!(at_the_window.ends_with("sw_agent_ui/src/skill.rs"), "{}", at_the_window.display());
}

#[cfg(target_os = "linux")]
mod program {
    use super::{Path, PathBuf, SKILL_FOLDER, Skill, fs};
    use std::process::{Command, Output, Stdio};
    use sw_agent_skill::PersonsHand;
    use ve_launch::{Install, ReleaseId};

    /// An unpacked release with this program and a skill, in `dir`; the program.
    fn package(dir: &Path) -> PathBuf {
        fs::create_dir_all(dir.join(SKILL_FOLDER)).expect("a package folder");
        let program = dir.join("scopewright");
        fs::copy(env!("CARGO_BIN_EXE_scopewright"), &program).expect("the program copied");
        fs::write(dir.join(sw_launch::LAUNCHER_FILE), "a stand-in launcher").expect("a launcher");
        fs::write(dir.join(sw_decode::WORKER_FILE), "a stand-in worker").expect("a worker");
        fs::write(dir.join(SKILL_FOLDER).join("SKILL.md"), "the skill\n").expect("a skill");
        let deploy = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy");
        for file in ["scopewright.desktop", "scopewright.svg"] {
            fs::copy(deploy.join(file), dir.join(file)).expect("a deploy file copied");
        }
        program
    }

    /// Runs `program self ARGS` as an agent or a script does: with pipes, and a yes in the input.
    fn run(program: &Path, home: &Path, args: &[&str]) -> Output {
        let yes = home.with_file_name("yes");
        fs::write(&yes, "yes\n").expect("an answer");
        Command::new(program)
            .arg("self")
            .args(args)
            .env("HOME", home)
            .env_remove("XDG_DATA_HOME")
            .env_remove(ve_launch::launch::ENV_ROOT)
            .stdin(Stdio::from(fs::File::open(&yes).expect("an answer")))
            .output()
            .expect("the program runs")
    }

    fn said(output: &Output) -> String {
        format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
    }

    fn current(install: &Install) -> ReleaseId {
        install.state().expect("a state").current.expect("a current release")
    }

    #[test]
    fn a_script_is_refused_and_nothing_is_written() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let home = scratch.path().join("home");
        let program = package(&scratch.path().join("pkg"));
        assert!(run(&program, &home, &["install"]).status.success());
        let look = run(&program, &home, &["skill"]);
        assert!(look.status.success() && said(&look).contains("self skill install"), "{}", said(&look));
        for verb in ["install", "remove"] {
            let refused = run(&program, &home, &["skill", verb]);
            assert!(!refused.status.success(), "{verb}");
            assert!(said(&refused).contains("only a person at a terminal"), "{}", said(&refused));
        }
        assert!(!home.join(".agents").exists());
    }

    #[test]
    fn a_switch_and_a_rollback_lead_the_link_along_and_an_uninstall_takes_it() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let home = scratch.path().join("home");
        let program = package(&scratch.path().join("pkg"));
        assert!(run(&program, &home, &["install"]).status.success());
        let root = home.join(".local/lib/scopewright");
        let install = Install::new(&root, "scopewright");
        let first = current(&install);

        // the person installs it
        let skill = Skill::new(home.clone(), root, Some((first.as_str(), &install.release_dir(&first))));
        let shown = skill.look().expect("a look");
        skill.install(&PersonsHand::at_a_terminal(), &shown).expect("installed");
        let link = home.join(".agents/skills/scopewright");
        let leads_to = |release: &ReleaseId| {
            assert_eq!(fs::read_link(&link).expect("a link"), install.release_dir(release).join(SKILL_FOLDER));
            assert!(link.join("SKILL.md").is_file(), "the release has the skill");
        };
        leads_to(&first);

        let kept = install.release_dir(&first).join("scopewright");
        assert!(run(&kept, &home, &["install", "--local"]).status.success());
        let local = current(&install);
        assert_ne!(local, first, "a new release");
        leads_to(&local);
        assert!(run(&program, &home, &["switch", first.as_str()]).status.success());
        leads_to(&first);

        assert!(run(&program, &home, &["uninstall"]).status.success());
        assert!(fs::symlink_metadata(&link).is_err(), "it would lead nowhere");
    }
}
