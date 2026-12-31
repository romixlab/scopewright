//! Homes in which nothing can be written, each told.

use crate::bench::{Bench, OLD, everything, state};
use std::fs;
use std::path::PathBuf;
use sw_agent_skill::{Means, Reader, Skill, SkillError, State};
#[cfg(unix)]
use sw_agent_skill::Closed;

#[test]
fn a_home_that_is_not_there_is_told() {
    let bench = Bench::new(Means::HERE);
    for home in [bench.root().join("nobody"), PathBuf::from("home"), PathBuf::new()] {
        let error = bench.skill_in(home.clone(), OLD).look().expect_err("no home");
        assert!(matches!(error, SkillError::NoHome(_)), "{error}");
        assert!(error.to_string().contains("is not there"), "{error}");
        assert!(!home.exists() || home.as_os_str().is_empty(), "it is not made");
    }
}

#[test]
fn without_claude_code_its_folder_is_not_made() {
    let bench = Bench::new(Means::HERE);
    fs::remove_dir(bench.home().join(".claude")).expect("no Claude Code");
    let look = bench.skill(OLD).look().expect("a look");
    let folder = bench.home().join(".claude");
    assert_eq!(state(&look, Reader::Claude), &State::NotSetUp(folder.clone()));
    assert!(look.told(&look.spots[1]).contains("Claude Code is not set up"));
    bench.install(OLD);
    assert!(bench.shared().join("SKILL.md").is_file() && !folder.exists());
}

#[test]
fn without_an_install_there_is_nothing_to_offer() {
    let bench = Bench::new(Means::HERE);
    let skill = Skill::new(bench.home(), bench.root(), None);
    let shown = skill.look().expect("a look");
    assert!(shown.no_install().expect("none").contains("not installed here"));
    let before = everything(&bench.home());
    assert!(matches!(skill.install(&crate::bench::hand(), &shown), Err(SkillError::NotOffered(_))));
    assert_eq!(everything(&bench.home()), before);
}

#[cfg(unix)]
#[test]
fn a_home_that_is_a_link_is_refused() {
    let bench = Bench::new(Means::Link);
    let link = bench.root().join("home-link");
    std::os::unix::fs::symlink(bench.home(), &link).expect("a link");
    let before = everything(&bench.home());
    let skill = bench.skill_in(link, OLD);
    let error = skill.look().expect_err("a link");
    assert!(error.to_string().contains(&bench.home().display().to_string()), "it says where it leads: {error}");
    assert!(matches!(error, SkillError::HomeIsALink { .. }));
    assert_eq!(everything(&bench.home()), before);
}

#[cfg(unix)]
#[test]
fn a_folder_on_the_way_that_is_a_link_or_a_file_is_not_gone_through() {
    let elsewhere = tempfile::tempdir().expect("another folder");
    for on_the_way in [".agents", ".agents/skills"] {
        let bench = Bench::new(Means::Link);
        let folder = bench.home().join(on_the_way);
        fs::create_dir_all(folder.parent().expect("a folder")).expect("the folders above");
        std::os::unix::fs::symlink(elsewhere.path(), &folder).expect("a link");
        let look = bench.skill(OLD).look().expect("a look");
        let leads_to = elsewhere.path().to_owned();
        assert_eq!(state(&look, Reader::Shared), &State::Closed(Closed::Link { folder: folder.clone(), leads_to }));
        bench.install(OLD);
        assert!(everything(elsewhere.path()).is_empty(), "{on_the_way}");

        fs::remove_file(&folder).expect("removed");
        fs::write(&folder, "a file").expect("a file");
        let look = bench.skill(OLD).look().expect("a look");
        assert_eq!(state(&look, Reader::Shared), &State::Closed(Closed::NoFolder(folder)));
    }
}

/// The right is read from the folder's mode, so this holds for a test that runs as root too.
#[cfg(unix)]
#[test]
fn a_folder_without_the_right_to_write_is_told_before_anything_is_made() {
    use std::os::unix::fs::PermissionsExt as _;
    let bench = Bench::new(Means::Link);
    let skills = bench.home().join(".claude/skills");
    fs::create_dir(&skills).expect("a folder");
    let mode = |mode| fs::set_permissions(&skills, fs::Permissions::from_mode(mode)).expect("its mode");
    mode(0o555);
    let look = bench.skill(OLD).look().expect("a look");
    assert_eq!(state(&look, Reader::Claude), &State::Closed(Closed::NoRight(skills.clone())));
    assert!(look.told(&look.spots[1]).contains("no right to write"));
    bench.install(OLD);
    assert!(fs::symlink_metadata(bench.claude()).is_err() && bench.shared().exists());
    mode(0o755);
}
