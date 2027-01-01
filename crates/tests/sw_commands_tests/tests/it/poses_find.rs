//! `poses.find` through the gate (FILE-33): a made-up device with an encoder on each motor, moved one joint after another.
#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use crate::Bench;
use crate::data_files::put;
use crate::poses::{at, part, record};
use crate::session::{name, refused};
use sw_api::Scopewright as _;
use sw_api_types::TimeRange;
use sw_capture::Tick;
use sw_poses::fixtures::chain;
use sw_poses_api::{MoveFoundOwned, MoveKnown, MoveWantedOwned, OtherWhy, PoseAmount, PoseErrorOwned, PoseUnit, Poses as _, Sense, Sure};
use sw_session_api::{History as _, Session as _};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Code;

/// One joint is moved in each slot of this many seconds.
const SLOT: u32 = 10;
/// Samples a second.
const RATE: u32 = 20;

/// A joint of the device: what the finder has to find.
struct Motor {
    /// Counts of its encoder for one turn of the motor.
    encoder: u32,
    gear: u32,
    sign: f64,
    /// Its count at rest.
    start: f64,
    /// How far the hand really turned the joint, in degrees.
    went: f64,
}

impl Motor {
    /// Counts for a degree of the joint.
    fn one_degree(&self) -> f64 {
        self.sign * f64::from(self.encoder) * f64::from(self.gear) / 360.0
    }
}

/// Numbers that look random and are the same in each run (xorshift).
struct Dice(u32);

impl Dice {
    fn below(&mut self, end: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % end
    }

    fn motor(&mut self) -> Motor {
        Motor {
            encoder: [1_024, 4_096, 16_384][self.below(3) as usize],
            gear: [1, 5, 10, 20, 50, 100][self.below(6) as usize],
            sign: [1.0, -1.0][self.below(2) as usize],
            start: f64::from(self.below(100_000)) - 50_000.0,
            went: 87.5 + f64::from(self.below(51)) / 10.0,
        }
    }
}

/// How far the joint `nth` is from rest in sample `sample`, as a share of its way: two seconds up, two held, two back.
fn share(nth: usize, sample: u32) -> f64 {
    let begins = f64::from(u32::try_from(nth).expect("few joints") * SLOT);
    let second = f64::from(sample) / f64::from(RATE) - begins;
    ((second - 2.0) / 2.0).clamp(0.0, 1.0) - ((second - 6.0) / 2.0).clamp(0.0, 1.0)
}

/// A robot of as many joints as `motors`, `j1` the first, whose encoders one device records on the tracks `m1` and on. Its supply
/// `bus` is noise. Nothing is bound.
async fn with_robot(bench: &Bench, motors: &[Motor]) {
    let samples = u32::try_from(motors.len()).expect("few joints") * SLOT * RATE;
    let mut dice = Dice(5);
    let mut tracks = Vec::new();
    for (nth, motor) in motors.iter().enumerate() {
        let count = |sample| {
            let moved = motor.one_degree() * motor.went * share(nth, sample);
            (motor.start + moved).round() + f64::from(dice.below(3)) - 1.0
        };
        tracks.push((format!("m{}", nth + 1), (0..samples).map(count).collect::<Vec<f64>>()));
    }
    tracks.push(("bus".to_owned(), (0..samples).map(|_| 24.0 + f64::from(dice.below(100)) / 1_000.0).collect()));
    let tracks: Vec<(&str, Vec<f64>)> = tracks.iter().map(|(path, samples)| (path.as_str(), samples.clone())).collect();
    let captures = bench.commands.captures();
    let clock = captures.file_clock(1);
    record(bench, (1, clock), ("arm", RATE), &tracks);
    captures.place_file(clock, Tick(0)).expect("placed");
    let joints = u16::try_from(motors.len()).expect("few joints");
    put(bench, &Bench::person(), "files/chain.urdf", &chain(joints)).await;
    let text = MaxLen::new("pose-set model=\"files/chain.urdf\"".to_owned()).expect("short");
    bench.served.poses().write(&Bench::person(), name("chain"), text).await.expect("a pose set");
}

/// `joint` was turned by about 90 degrees in the slot `nth`.
fn wanted(joint: &str, nth: usize, counts: Option<u32>) -> MoveWantedOwned {
    let slot = i64::from(SLOT) * 1_000;
    let begins = i64::try_from(nth).expect("few joints") * slot;
    MoveWantedOwned {
        joint: part(joint),
        moved: TimeRange::new(at(begins), at(begins + slot)).expect("in order"),
        still: Some(TimeRange::new(at(begins), at(begins + 1_500)).expect("in order")),
        by: PoseAmount { number: 90.0, unit: PoseUnit::Degree },
        known: MoveKnown::About,
        stood: PoseAmount { number: 0.0, unit: PoseUnit::Degree },
        counts_per_turn: counts.map(Count::<Code, u32>::new),
    }
}

async fn find(bench: &Bench, wanted: MoveWantedOwned) -> MoveFoundOwned {
    // an agent finds it as a person does
    bench.served.poses().find(&Bench::agent(), name("chain"), wanted).await.expect("found")
}

#[tokio::test(start_paused = true)]
async fn every_joint_of_random_sign_and_ratio_is_found() {
    let mut dice = Dice(2_026);
    let motors: Vec<Motor> = (0..12).map(|_| dice.motor()).collect();
    let bench = Bench::on_files();
    with_robot(&bench, &motors).await;
    for (nth, motor) in motors.iter().enumerate() {
        let joint = format!("j{}", nth + 1);
        // the encoder is known, and then it is not
        for counts in [Some(motor.encoder), None] {
            let found = find(&bench, wanted(&joint, nth, counts)).await;
            let case = format!("{joint}: {} counts, 1:{}, sign {}: {found:?}", motor.encoder, motor.gear, motor.sign);
            assert_eq!(found.proposals.len(), 1, "{case}");
            assert!(found.others.is_empty(), "{case}");
            let binding = &found.proposals[0].binding;
            assert_eq!(binding.source.path.as_str(), format!("m{}", nth + 1), "{case}");
            assert_eq!(binding.sense, if motor.sign > 0.0 { Sense::With } else { Sense::Against }, "{case}");
            let of_joint = f64::from(binding.counts_per_turn.expect("they are counts").get()) * binding.ratio;
            assert!((of_joint - f64::from(motor.encoder * motor.gear)).abs() < 1e-6, "{case}");
            let zero = -motor.start / motor.one_degree();
            assert!((binding.zero.number - zero).abs() < 0.5, "a zero of {zero}, {case}");
            if counts.is_some() {
                assert_eq!(binding.ratio, f64::from(motor.gear), "{case}");
                assert_ne!(found.proposals[0].sure, Sure::Guess, "{case}");
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn what_is_found_binds_the_joint_in_one_step() {
    let motor = Motor { encoder: 4_096, gear: 50, sign: -1.0, start: 1_234.0, went: 90.0 };
    let bench = Bench::on_files();
    with_robot(&bench, &[motor]).await;
    let found = find(&bench, wanted("j1", 0, Some(4_096))).await;
    let (poses, person) = (bench.served.poses(), Bench::person());
    let binding = found.proposals[0].binding.clone();
    assert!(poses.get(&person, name("chain")).await.expect("there").joints.is_empty(), "a search binds nothing");
    poses.bind(&person, name("chain"), binding.clone()).await.expect("bound");
    let bound = poses.get(&person, name("chain")).await.expect("there").joints;
    assert_eq!(bound.iter().collect::<Vec<_>>(), [&binding]);
    bench.served.session().history().undo(&person).await.expect("one step");
    assert!(poses.get(&person, name("chain")).await.expect("there").joints.is_empty(), "one undo takes it back");
}

#[tokio::test(start_paused = true)]
async fn noise_alone_and_a_time_without_a_move_give_nothing() {
    let still = |start| Motor { encoder: 4_096, gear: 10, sign: 1.0, start, went: 0.0 };
    let bench = Bench::on_files();
    with_robot(&bench, &[still(0.0), still(900.0)]).await;
    for nth in [0, 1] {
        let found = find(&bench, wanted("j1", nth, None)).await;
        assert!(found.proposals.is_empty(), "{found:?}");
        assert!(found.others.is_empty(), "{found:?}");
        assert_eq!(found.looked_at, Count::new(3), "both motors and the supply");
    }
    let nowhere = find(&bench, wanted("j1", 50, None)).await;
    assert_eq!((nowhere.looked_at, nowhere.proposals.len()), (Count::new(0), 0), "nothing was recorded then");
}

#[tokio::test(start_paused = true)]
async fn a_recording_that_ended_before_the_move_is_not_looked_at() {
    let bench = Bench::on_files();
    with_robot(&bench, &[Motor { encoder: 4_096, gear: 1, sign: 1.0, start: 0.0, went: 90.0 }]).await;
    let [during, after] = [0, 2].map(|nth| wanted("j1", nth, None));
    assert_eq!(find(&bench, during).await.looked_at, Count::new(2), "the motor and the supply");
    assert_eq!(find(&bench, after).await.looked_at, Count::new(0), "it lasted one slot");
}

#[tokio::test(start_paused = true)]
async fn two_motors_that_moved_are_two_candidates_and_a_speed_is_none() {
    let bench = Bench::on_files();
    with_robot(&bench, &[Motor { encoder: 4_096, gear: 1, sign: 1.0, start: 0.0, went: 90.0 }]).await;
    let captures = bench.commands.captures();
    let clock = captures.file_clock(2);
    let samples = || 0..SLOT * RATE;
    let twin = samples().map(|sample| -(10_240.0 * share(0, sample)).round()).collect();
    let speed = samples().map(|sample| share(0, sample + 1) - share(0, sample)).collect();
    captures.place_file(clock, Tick(0)).expect("placed");
    record(&bench, (2, clock), ("other", RATE), &[("twin", twin), ("speed", speed)]);
    let found = find(&bench, wanted("j1", 0, Some(4_096))).await;
    let mut paths: Vec<&str> = found.proposals.iter().map(|one| one.binding.source.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["m1", "twin"]);
    assert!(found.proposals.iter().all(|one| one.sure == Sure::Likely), "{found:?}");
    let others: Vec<_> = found.others.iter().map(|one| (one.source.path.as_str(), one.why)).collect();
    assert_eq!(others, [("speed", OtherWhy::BothWays)]);
}

#[tokio::test(start_paused = true)]
async fn a_search_for_what_is_not_there_is_refused() {
    let bench = Bench::on_files();
    with_robot(&bench, &[Motor { encoder: 4_096, gear: 1, sign: 1.0, start: 0.0, went: 90.0 }]).await;
    let (poses, agent) = (bench.served.poses(), Bench::agent());
    let no_joint = poses.find(&agent, name("chain"), wanted("tail", 0, None)).await;
    assert_eq!(refused(no_joint), Some(PoseErrorOwned::NotInRobot));
    let no_set = poses.find(&agent, name("crane"), wanted("j1", 0, None)).await;
    assert_eq!(refused(no_set), Some(PoseErrorOwned::NoSet));
}
