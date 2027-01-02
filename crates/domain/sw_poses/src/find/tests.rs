//! The finder on made-up joints: random signs, ratios and starts, noise, rivals.

use super::*;
use crate::bound::{bind, empty};
use crate::fixtures::{ARM, ARM_FILE};
use sw_api_types::{DataPathOwned, RoleOwned, TimeRange};
use sw_poses_api::MoveKnown;
use sw_robot::{FilePath, MemoryFolder};
use ww_si::Nanos;
use ww_si::units::Code;

/// Numbers that look random and are the same in each run (splitmix64).
struct Dice(u64);

impl Dice {
    fn throw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// From -1 to 1.
    fn share(&mut self) -> f64 {
        let thousandths = u32::try_from(self.throw() % 2_001).expect("small");
        f64::from(thousandths) / 1_000.0 - 1.0
    }

    fn one_of<T: Copy>(&mut self, all: &[T]) -> T {
        let nth = usize::try_from(self.throw() % all.len() as u64).expect("an index");
        *all.get(nth).expect("within")
    }
}

fn robot() -> Robot {
    let mut folder = MemoryFolder::new(None);
    let file = FilePath::new("arm.urdf").unwrap();
    folder.put(file.clone(), ARM_FILE.as_bytes().to_vec());
    sw_robot::read(&folder, &file).unwrap().robot
}

fn set() -> PoseSetOwned {
    empty(DataPathOwned(short(ARM)))
}

fn source(path: &str) -> SourceRefOwned {
    SourceRefOwned { role: RoleOwned(short("arm")), path: short(path) }
}

fn at(nth: u32) -> SessionTime {
    SessionTime::new(Nanos::new(i64::from(nth) * 10_000_000))
}

/// 0 for two seconds, up to 1 in two, held for two, back in two, 0 again: `nth` of 1,000 samples in ten seconds.
fn there_and_back(nth: u32) -> f64 {
    let second = f64::from(nth) / 100.0;
    ((second - 2.0) / 2.0).clamp(0.0, 1.0) - ((second - 6.0) / 2.0).clamp(0.0, 1.0)
}

fn series(path: &str, unit: &str, mut number: impl FnMut(u32) -> f64) -> NumberSeries {
    NumberSeries {
        source: source(path),
        other_names: Vec::new(),
        pick: NumberPick::Whole,
        unit: unit.to_owned(),
        samples: (0..1_000).map(|nth| (at(nth), number(nth))).collect(),
    }
}

fn over(series: Vec<NumberSeries>) -> NumbersOver {
    NumbersOver { series, is_cut: false }
}

/// `joint` was moved by about `by`, from 0.
fn wanted(joint: &str, by: f64, unit: PoseUnit) -> MoveWantedOwned {
    MoveWantedOwned {
        joint: short(joint),
        moved: TimeRange::new(at(0), at(1_000)).unwrap(),
        still: None,
        by: PoseAmount { number: by, unit },
        known: MoveKnown::About,
        stood: PoseAmount { number: 0.0, unit },
        counts_per_turn: None,
    }
}

fn found(wanted: &MoveWantedOwned, series: Vec<NumberSeries>) -> MoveFoundOwned {
    find((&set(), &robot()), wanted, (&over(series), &NumbersOver::default())).expect("a move that means something")
}

fn paths(found: &MoveFoundOwned) -> Vec<&str> {
    found.proposals.iter().map(|one| one.binding.source.path.as_str()).collect()
}

#[test]
fn random_signs_ratios_and_starts_are_found() {
    let mut dice = Dice(33);
    for round in 0..200 {
        let (unit, turn) = dice.one_of(&[
            ("rad", core::f64::consts::TAU),
            ("deg", 360.0),
            ("rev", 1.0),
            ("mrad", 6_283.185_307),
        ]);
        let gear = dice.one_of(&[1.0, 5.0, 10.0, 20.0, 50.0, 100.0]);
        let sign = dice.one_of(&[1.0, -1.0]);
        let asked = dice.one_of(&[90.0, -90.0, 45.0]);
        // a hand is off by up to 3 %, the start is anywhere
        let went = asked * (1.0 + 0.03 * dice.share());
        let start = 3.0 * turn * dice.share();
        let one_degree = sign * gear * turn / 360.0;
        let motor = series("motor", unit, |nth| start + one_degree * (went * there_and_back(nth) + 0.05 * dice.share()));
        let found = found(&wanted("elbow", asked, PoseUnit::Degree), vec![motor]);
        let case = format!("round {round}: {unit}, 1:{gear}, sign {sign}, {asked} degrees: {found:?}");
        assert_eq!(paths(&found), ["motor"], "{case}");
        let proposal = found.proposals.first().expect("one");
        assert_eq!(proposal.binding.ratio, gear, "{case}");
        assert_eq!(proposal.binding.sense, if sign > 0.0 { Sense::With } else { Sense::Against }, "{case}");
        let zero = -start / one_degree;
        assert!((proposal.binding.zero.number - zero).abs() < 0.1, "a zero of {zero}, {case}");
        assert_eq!((proposal.binding.unit, proposal.is_unit_guessed), (None, false), "{case}");
        assert_ne!(proposal.sure, Sure::Guess, "{case}");
    }
}

#[test]
fn a_binding_that_is_found_is_one_that_binds() {
    let motor = series("motor", "", |nth| (500.0 - 10_240.0 * there_and_back(nth)).round());
    let found = found(&wanted("elbow", 90.0, PoseUnit::Degree), vec![motor]);
    let proposal = found.proposals.first().expect("one").clone();
    assert!(proposal.is_unit_guessed && proposal.are_counts_guessed, "{proposal:?}");
    assert_eq!(proposal.sure, Sure::Guess);
    let mut set = set();
    bind(&mut set, proposal.binding).expect("it fits");
}

#[test]
fn noise_alone_moves_nothing() {
    let mut dice = Dice(7);
    for scale in [0.001, 1.0, 500.0] {
        let noise = (0..20).map(|nth| series(&format!("m{nth}"), "rad", |_| scale * dice.share())).collect();
        let found = found(&wanted("shoulder", 90.0, PoseUnit::Degree), noise);
        assert!(found.proposals.is_empty(), "{found:?}");
        assert!(found.others.is_empty(), "{found:?}");
        assert_eq!(found.looked_at, Count::new(20));
    }
}

#[test]
fn two_tracks_that_moved_are_two_candidates() {
    let motor = series("motor", "rad", |nth| 10.0 * 1.6 * there_and_back(nth));
    let output = series("output", "deg", |nth| 12.0 - 91.0 * there_and_back(nth));
    let current = series("current", "A", |nth| 2.0 * there_and_back(nth));
    let found = found(&wanted("shoulder", 90.0, PoseUnit::Degree), vec![motor, output, current]);
    let mut both = paths(&found);
    both.sort_unstable();
    assert_eq!(both, ["motor", "output"]);
    assert!(found.proposals.iter().all(|one| one.sure == Sure::Likely), "{found:?}");
    assert_eq!(found.others.iter().map(|one| one.why).collect::<Vec<_>>(), [OtherWhy::OtherUnit]);
}

#[test]
fn one_track_far_over_its_noise_is_sure() {
    let output = series("output", "deg", |nth| 12.0 - 91.0 * there_and_back(nth));
    let clock = series("uptime", "", f64::from);
    let found = found(&wanted("shoulder", 90.0, PoseUnit::Degree), vec![clock, output]);
    assert_eq!(paths(&found), ["output"]);
    let proposal = found.proposals.first().expect("one");
    assert_eq!((proposal.sure, proposal.binding.sense), (Sure::Sure, Sense::Against));
    assert!((proposal.binding.zero.number - 12.0).abs() < 1e-9, "{proposal:?}");
    assert_eq!(found.others.iter().map(|one| one.why).collect::<Vec<_>>(), [OtherWhy::StayedAway]);
}

#[test]
fn a_number_of_another_joint_comes_last_and_says_so() {
    let mut set = set();
    let output = || series("output", "deg", |nth| 90.0 * there_and_back(nth));
    let first = found(&wanted("elbow", 90.0, PoseUnit::Degree), vec![output()]);
    bind(&mut set, first.proposals.first().expect("one").binding.clone()).expect("bound");
    let other = series("other", "deg", |nth| 4.0 + 90.0 * there_and_back(nth));
    let moved = over(vec![output(), other]);
    let wanted = wanted("shoulder", 90.0, PoseUnit::Degree);
    let found = find((&set, &robot()), &wanted, (&moved, &NumbersOver::default())).expect("found");
    assert_eq!(paths(&found), ["other", "output"]);
    let bound = found.proposals.iter().map(|one| one.bound_to.as_ref().map(|joint| joint.as_str()));
    assert_eq!(bound.collect::<Vec<_>>(), [None, Some("elbow")]);
}

#[test]
fn a_joint_that_slides_takes_lengths() {
    let height = series("height", "mm", |nth| 40.0 + 300.0 * there_and_back(nth));
    let angle = series("angle", "deg", |nth| 90.0 * there_and_back(nth));
    let found = found(&wanted("lift", 30.0, PoseUnit::Centimetre), vec![height, angle]);
    assert_eq!(paths(&found), ["height"]);
    let zero = found.proposals.first().expect("one").binding.zero;
    assert_eq!((zero.number, zero.unit), (-40.0, PoseUnit::Millimetre));
}

#[test]
fn a_time_of_rest_tells_what_moves_anyway() {
    let shakes = || over(vec![series("shakes", "deg", |nth| 90.0 * there_and_back(nth))]);
    let asked = wanted("shoulder", 90.0, PoseUnit::Degree);
    let found = find((&set(), &robot()), &asked, (&shakes(), &shakes())).expect("found");
    assert!(found.proposals.is_empty(), "it does that by itself: {found:?}");
}

#[test]
fn a_move_that_means_nothing_is_refused() {
    let refused = |wanted: &MoveWantedOwned| {
        let nothing = NumbersOver::default();
        find((&set(), &robot()), wanted, (&nothing, &nothing)).expect_err("refused")
    };
    assert_eq!(refused(&wanted("tail", 90.0, PoseUnit::Degree)), PoseErrorOwned::NotInRobot);
    let no_counts = MoveWantedOwned {
        counts_per_turn: Some(Count::<Code, u32>::new(0)),
        ..wanted("elbow", 90.0, PoseUnit::Degree)
    };
    let not_a_number = wanted("elbow", f64::NAN, PoseUnit::Degree);
    for bad in [
        wanted("wrist", 90.0, PoseUnit::Degree),
        wanted("elbow", 0.0, PoseUnit::Degree),
        wanted("elbow", 90.0, PoseUnit::Millimetre),
        not_a_number,
        no_counts,
    ] {
        assert!(matches!(refused(&bad), PoseErrorOwned::BadBinding { .. }), "{bad:?}");
    }
}
