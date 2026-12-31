//! What somebody else put where the skill goes: left as it is, and told.

use crate::bench::{Bench, NEW, OLD, everything, state};
use std::fs;
use sw_agent_skill::{Done, Foreign, Means, Reader, State};

/// Installs, renews and removes on `bench`, whose place for Claude Code holds `foreign`; the home folder's part of it stays.
fn is_left(bench: &Bench, foreign: &Foreign) {
    let before = everything(&bench.home().join(".claude"));
    let look = bench.skill(OLD).look().expect("a look");
    assert_eq!(state(&look, Reader::Claude), &State::Foreign(foreign.clone()));
    let steps = bench.install(OLD);
    let Ok(Done::Left(told)) = &steps[1].done else {
        panic!("left alone: {steps:?}")
    };
    assert!(told.contains("did not make") && told.contains("Move it away yourself"), "{told}");
    assert!(matches!(steps[0].done, Ok(Done::Made(_))), "the other place gets it: {steps:?}");
    bench.skill(NEW).renew().expect("a renewal");
    bench.remove(NEW);
    assert_eq!(everything(&bench.home().join(".claude")), before);
}

#[test]
fn a_foreign_folder_and_a_foreign_file_are_left() {
    for means in [Means::Copy, Means::HERE] {
        let bench = Bench::new(means);
        fs::create_dir_all(bench.claude()).expect("a folder");
        fs::write(bench.claude().join("SKILL.md"), "somebody's own\n").expect("a skill");
        is_left(&bench, &Foreign::Folder);

        let bench = Bench::new(means);
        fs::create_dir_all(bench.home().join(".claude/skills")).expect("a folder");
        fs::write(bench.claude(), "a file\n").expect("a file");
        is_left(&bench, &Foreign::File);
    }
}

#[cfg(unix)]
#[test]
fn a_foreign_link_is_left_and_not_followed() {
    for means in [Means::Copy, Means::Link] {
        for is_there in [true, false] {
            let bench = Bench::new(means);
            let own = bench.root().join("elsewhere");
            if is_there {
                fs::create_dir(&own).expect("a folder");
                fs::write(own.join("SKILL.md"), "somebody's own\n").expect("a skill");
            }
            fs::create_dir_all(bench.home().join(".claude/skills")).expect("a folder");
            std::os::unix::fs::symlink(&own, bench.claude()).expect("a link");
            is_left(&bench, &Foreign::Link(own.clone()));
            assert_eq!(own.exists(), is_there, "nothing came to where it leads");
        }
    }
}
