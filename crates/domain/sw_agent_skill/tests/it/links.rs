//! The skill as a link: put in place, led along with the release, taken away.

use crate::bench::{Bench, NEW, OLD, done, everything, state};
use std::fs;
use sw_agent_skill::{Done, Means, RECORD_FILE, Reader, SKILL_FOLDER, SkillError, State};

fn bench() -> Bench {
    Bench::new(Means::Link)
}

#[test]
fn a_look_tells_what_an_install_writes_and_writes_nothing() {
    let bench = bench();
    let before = everything(bench.home().parent().expect("the scratch folder"));
    let look = bench.skill(OLD).look().expect("a look");
    assert_eq!(everything(bench.home().parent().expect("the scratch folder")), before, "a look changes nothing");

    let skill = bench.release(OLD).join(SKILL_FOLDER);
    let told: Vec<String> = look.spots.iter().map(|spot| look.told(spot)).collect();
    for told in &told {
        assert!(told.contains(&format!("a link to {}", skill.display())), "{told}");
    }
    assert!(
        told[0].contains(&bench.home().join(".agents/skills").display().to_string()),
        "the folders it makes: {told:?}"
    );
    assert_eq!(look.no_install(), None);
    assert!(look.no_remove().is_some(), "nothing to take away yet");
}

#[test]
fn an_install_links_into_the_release_and_a_removal_takes_only_the_links() {
    let bench = bench();
    assert_eq!(done(&bench.install(OLD)), [&Done::Made(OLD.to_owned()), &Done::Made(OLD.to_owned())]);
    let skill = bench.release(OLD).join(SKILL_FOLDER);
    for place in [bench.shared(), bench.claude()] {
        assert_eq!(fs::read_link(&place).expect("a link"), skill);
        assert_eq!(Bench::read(&place), format!("the skill of {OLD}\n"));
    }
    let look = bench.skill(OLD).look().expect("a look");
    assert!(look.no_install().expect("no second one").contains("installed"));

    let release = everything(&bench.release(OLD));
    assert_eq!(done(&bench.remove(OLD)), [&Done::Removed, &Done::Removed]);
    assert!(fs::symlink_metadata(bench.shared()).is_err() && fs::symlink_metadata(bench.claude()).is_err());
    assert_eq!(everything(&bench.release(OLD)), release, "what the links led to stays");
    assert!(bench.home().join(".agents/skills").is_dir(), "the folder may hold other skills by now");
}

#[test]
fn a_switch_and_a_rollback_take_the_links_along() {
    let bench = bench();
    bench.install(OLD);
    for (release, other) in [(NEW, OLD), (OLD, NEW)] {
        let look = bench.skill(release).look().expect("a look");
        let old = State::Made { release: other.to_owned(), is_current: false };
        assert_eq!(state(&look, Reader::Shared), &old);
        let renewed = bench.skill(release).renew().expect("a renewal");
        assert_eq!(done(&renewed), [&Done::Renewed(release.to_owned()), &Done::Renewed(release.to_owned())]);
        for place in [bench.shared(), bench.claude()] {
            assert_eq!(Bench::read(&place), format!("the skill of {release}\n"));
        }
        assert!(bench.skill(release).renew().expect("again").is_empty(), "once is enough");
    }
    let record = fs::read_to_string(bench.root().join(RECORD_FILE)).expect("a record");
    assert_eq!(record.matches("[[made]]").count(), 2, "one line for each place: {record}");
}

#[test]
fn a_renewal_adds_nothing() {
    let bench = bench();
    assert!(bench.skill(NEW).renew().expect("a renewal").is_empty(), "nobody installed it");
    assert!(!bench.root().join(RECORD_FILE).exists() && !bench.home().join(".agents").exists());

    // a link that the person took away stays away
    bench.install(OLD);
    fs::remove_file(bench.claude()).expect("the person's own hand");
    let renewed = bench.skill(NEW).renew().expect("a renewal");
    assert_eq!(done(&renewed), [&Done::Renewed(NEW.to_owned())]);
    assert!(fs::symlink_metadata(bench.claude()).is_err());
}

#[test]
fn a_release_without_the_skill_leaves_the_link_where_it_leads() {
    let bench = bench();
    bench.install(NEW);
    fs::remove_dir_all(bench.release(OLD).join("skills")).expect("a release from before the skill");
    let old = bench.skill(OLD);
    assert!(old.renew().expect("nothing to lead to").is_empty());
    assert_eq!(Bench::read(&bench.shared()), format!("the skill of {NEW}\n"));
    let look = old.look().expect("a look");
    assert!(look.no_install().expect("none to install").contains(OLD));
    assert_eq!(done(&bench.remove(OLD)), [&Done::Removed, &Done::Removed], "it is still taken away");
}

#[test]
fn a_link_whose_release_is_gone_is_led_to_the_new_one() {
    let bench = bench();
    bench.install(OLD);
    fs::remove_dir_all(bench.release(OLD)).expect("an update prunes old releases");
    bench.skill(NEW).renew().expect("a renewal");
    assert_eq!(Bench::read(&bench.shared()), format!("the skill of {NEW}\n"));
}

#[test]
fn a_link_that_somebody_led_elsewhere_is_not_led_back() {
    let bench = bench();
    bench.install(OLD);
    let own = bench.home().join("my-skill");
    fs::create_dir(&own).expect("a skill of the person");
    fs::remove_file(bench.shared()).expect("removed");
    std::os::unix::fs::symlink(&own, bench.shared()).expect("their own link");
    let renewed = bench.skill(NEW).renew().expect("a renewal");
    assert_eq!(done(&renewed), [&Done::Renewed(NEW.to_owned())], "the other place alone");
    bench.remove(NEW);
    assert_eq!(fs::read_link(bench.shared()).expect("it stays"), own);
}

#[test]
fn the_same_link_made_by_hand_is_not_the_apps() {
    let bench = bench();
    let skill = bench.release(OLD).join(SKILL_FOLDER);
    fs::create_dir_all(bench.home().join(".agents/skills")).expect("the folder");
    std::os::unix::fs::symlink(&skill, bench.shared()).expect("a link by hand");
    bench.install(OLD);
    bench.skill(NEW).renew().expect("a renewal");
    bench.remove(NEW);
    assert_eq!(fs::read_link(bench.shared()).expect("it stays"), skill);
}

#[test]
fn an_install_after_a_change_since_the_look_writes_nothing() {
    let bench = bench();
    let skill = bench.skill(OLD);
    let shown = skill.look().expect("a look");
    fs::create_dir_all(bench.shared()).expect("somebody was faster");
    let before = everything(&bench.home());
    let refused = skill.install(&crate::bench::hand(), &shown);
    assert!(matches!(refused, Err(SkillError::Changed)), "{refused:?}");
    assert_eq!(everything(&bench.home()), before);
}

#[test]
fn the_removal_of_the_install_takes_the_links_along() {
    let bench = bench();
    assert!(bench.skill(OLD).remove_with_the_install().expect("nothing made").is_empty());
    bench.install(OLD);
    let steps = bench.skill(OLD).remove_with_the_install().expect("a removal");
    assert_eq!(done(&steps), [&Done::Removed, &Done::Removed]);
}
