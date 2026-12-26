//! What Portwright's update code refuses is refused here, and the board keeps its firmware.

use super::*;

#[test]
fn an_unsigned_a_changed_and_a_foreign_image_are_refused() {
    let other = MockReleases::new([0, 26, 0]);
    let cases = [
        ("unsigned", MockReleases::new(NEW).unsigned(), "no signature"),
        ("keys", MockReleases::new(NEW).without_keys(), "no release key"),
        ("corrupt", MockReleases::new(NEW).with_corrupt_image(), "SHA-256"),
        // an old release under a new name, and an old build signed as a new one
        ("old", MockReleases::new(NEW).with_files_of(&other), ""),
        ("build", MockReleases::new(NEW).with_image_of(OLD), "is not firmware 0.28.0"),
    ];
    for (name, releases, names) in cases {
        let bench = Bench::new(name, releases);
        let failure = refused(&bench);
        assert!(failure.to_string().starts_with("Nothing was written."), "{name}: {failure}");
        assert!(failure.to_string().contains(names), "{name}: {failure}");
    }
}

#[test]
fn an_older_and_the_same_release_are_refused() {
    let bench = Bench::new("older", MockReleases::new([0, 26, 0]));
    assert!(refused(&bench).to_string().ends_with("It runs 0.27.0, newer than the latest release."));
    let bench = Bench::new("same", MockReleases::new(OLD));
    assert!(refused(&bench).to_string().ends_with("It runs 0.27.0 already."));
}

#[test]
fn a_board_of_another_revision_is_refused() {
    let state = MockState { revision: "C".to_owned(), ..MockState::default() };
    let bench = Bench::running("revision", (FirmwareVariant::Standard, OLD), state, MockReleases::new(NEW));
    let failure = refused(&bench);
    assert!(
        failure.to_string().ends_with("The board is revision C, and the release is for revision B."),
        "{failure}"
    );
}

#[test]
fn only_the_release_looked_up_last_is_written() {
    let bench = Bench::new("asked", MockReleases::new(NEW));
    let mut release = block_on(bench.updater.latest()).expect("the release is found");
    release.version = VersionOwned::new(0, 29, 0);
    let failure = bench.update_to(&release).0.expect_err("nobody looked that one up");
    assert!(failure.to_string().ends_with("There is a newer release: check again."), "{failure}");
    assert_eq!(bench.restarts(), 0);
}

#[test]
fn a_release_out_of_reach_says_why() {
    let bench = Bench::new("offline", MockReleases::new(NEW).offline());
    let why = block_on(bench.updater.latest()).expect_err("there is no network").to_string();
    assert!(why.starts_with("Could not fetch"), "{why}");
    assert!(why.ends_with("network is unreachable."), "{why}");
}

#[test]
fn a_dongle_that_is_not_there_is_told() {
    let bench = Bench::new("absent", MockReleases::new(NEW));
    let release = block_on(bench.updater.latest()).expect("the release is found");
    let failure = block_on(update(&bench.updater, "0123", &release, &Run::default())).expect_err("no such dongle");
    assert!(failure.to_string().contains("No dongle 0123 is plugged in"), "{failure}");
}
