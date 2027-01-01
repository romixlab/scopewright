//! The skill as a copy with a mark, as on Windows. These run on every system.

use crate::bench::{Bench, NEW, OLD, done, everything, state};
use std::fs;
use sw_agent_skill::{Done, Foreign, MARK_FILE, Means, RECORD_FILE, Reader, SKILL_FOLDER, SkillError, State, carry};

fn bench() -> Bench {
    Bench::new(Means::Copy)
}

#[test]
fn a_copy_names_its_release_and_goes_with_all_its_files() {
    let bench = bench();
    assert_eq!(done(&bench.install(OLD)), [&Done::Made(OLD.to_owned()), &Done::Made(OLD.to_owned())]);
    assert_eq!(Bench::read(&bench.shared()), format!("the skill of {OLD}\n"));
    let mark = fs::read_to_string(bench.shared().join(MARK_FILE)).expect("the mark");
    assert!(mark.contains(OLD), "{mark}");
    assert!(bench.shared().join("references/scripts.md").is_file());

    assert_eq!(done(&bench.remove(OLD)), [&Done::Removed, &Done::Removed]);
    assert!(!bench.shared().exists() && !bench.claude().exists());
}

#[test]
fn a_switch_and_a_rollback_renew_the_copy() {
    let bench = bench();
    fs::write(bench.release(NEW).join(SKILL_FOLDER).join("references/python.md"), "python\n").expect("a new reference");
    bench.install(OLD);
    let python = bench.shared().join("references/python.md");
    for (release, has_python) in [(NEW, true), (OLD, false)] {
        let renewed = bench.skill(release).renew().expect("a renewal");
        assert_eq!(done(&renewed), [&Done::Renewed(release.to_owned()), &Done::Renewed(release.to_owned())]);
        assert_eq!(Bench::read(&bench.shared()), format!("the skill of {release}\n"));
        assert_eq!(python.exists(), has_python, "no file of another release is left");
        assert!(bench.skill(release).renew().expect("again").is_empty());
    }
}

#[test]
fn a_copy_that_somebody_changed_is_theirs() {
    for change in ["SKILL.md", "notes.md"] {
        let bench = bench();
        bench.install(OLD);
        fs::write(bench.shared().join(change), "my own words\n").expect("a change");
        let before = everything(&bench.shared());
        let look = bench.skill(NEW).look().expect("a look");
        assert_eq!(state(&look, Reader::Shared), &State::Foreign(Foreign::ChangedCopy), "{change}");
        bench.skill(NEW).renew().expect("a renewal");
        bench.install(NEW);
        bench.remove(NEW);
        assert_eq!(everything(&bench.shared()), before, "{change}");
        assert!(!bench.claude().exists(), "the other one went");
    }
}

#[test]
fn a_copy_cut_short_is_made_whole() {
    let bench = bench();
    bench.install(OLD);
    fs::remove_file(bench.shared().join("SKILL.md")).expect("as after a crash");
    let look = bench.skill(OLD).look().expect("a look");
    assert_eq!(state(&look, Reader::Shared), &State::Made { release: OLD.to_owned(), is_current: false });
    bench.skill(OLD).renew().expect("a renewal");
    assert_eq!(Bench::read(&bench.shared()), format!("the skill of {OLD}\n"));
}

#[test]
fn a_record_that_names_a_file_outside_a_copy_is_refused() {
    let bench = bench();
    bench.install(OLD);
    let own = bench.home().join(".claude/settings.json");
    fs::write(&own, "{}").expect("a file of the person");
    let record = bench.root().join(RECORD_FILE);
    let text = fs::read_to_string(&record).expect("a record");
    fs::write(&record, text.replace("\"SKILL.md\"", "\"../../settings.json\"")).expect("a bad record");
    let refused = bench.skill(NEW).renew();
    assert!(matches!(refused, Err(SkillError::BadRecord { .. })), "{refused:?}");
    assert!(own.is_file());
}

#[test]
fn a_record_that_does_not_read_stops_everything() {
    for text in ["not a record", "schema = 99\n"] {
        let bench = bench();
        bench.install(OLD);
        fs::write(bench.root().join(RECORD_FILE), text).expect("a bad record");
        let before = everything(&bench.home());
        assert!(matches!(bench.skill(NEW).look(), Err(SkillError::BadRecord { .. })), "{text}");
        assert!(matches!(bench.skill(NEW).renew(), Err(SkillError::BadRecord { .. })), "{text}");
        assert_eq!(everything(&bench.home()), before, "{text}");
    }
}

#[test]
fn a_local_build_carries_the_skill_into_its_release() {
    let bench = bench();
    let kept = bench.root().join("releases/0.2.0-bbbbbbb-local1");
    fs::create_dir(&kept).expect("a kept release");
    carry(&bench.release(NEW), &kept).expect("carried");
    let skill = |release: &std::path::Path| {
        let names = everything(&release.join(SKILL_FOLDER)).into_iter();
        names
            .map(|(path, text)| (path.strip_prefix(release).expect("in it").to_owned(), text))
            .collect::<Vec<_>>()
    };
    assert_eq!(skill(&kept), skill(&bench.release(NEW)));
    assert!(carry(&bench.release(OLD), &kept).is_err(), "a release is written once");

    fs::remove_dir_all(bench.release(OLD).join("skills")).expect("a release from before the skill");
    let none = bench.root().join("releases/none");
    fs::create_dir(&none).expect("a kept release");
    carry(&bench.release(OLD), &none).expect("nothing to carry");
    assert!(everything(&none).is_empty());
}
