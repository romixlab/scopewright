//! Groups of bursts of known kinds.

use crate::made::Chance;
use sw_burst_maths::{Chosen, Compared, Feature, GroupError, Groups, GroupsAsked, group};

/// Sizes about the middle `of` each, spread by `share` of it.
fn about(chance: &mut Chance, of: &[f64], share: f64) -> Feature {
    let values = of.iter().map(|middle| middle * (1.0 + share * chance.normal())).collect();
    Feature { compared: Compared::Size, values }
}

/// The number of each burst's group, 0 for none.
fn numbers(groups: &Groups) -> Vec<u8> {
    groups.placed.iter().map(|placed| placed.map_or(0, |placed| placed.group.get())).collect()
}

fn sizes(groups: &Groups) -> Vec<u32> {
    groups.sizes.iter().map(|size| size.get()).collect()
}

fn chosen(groups: u8) -> GroupsAsked {
    GroupsAsked {
        groups: Some(Chosen::try_new(groups).unwrap()),
        ..GroupsAsked::default()
    }
}

/// 36 bursts of one kind and 24 of another, in turn as far as they go: alike in length, apart in the time they decay.
fn two_kinds() -> (Vec<u8>, [Feature; 2]) {
    let kinds: Vec<u8> = (0..60).map(|at| if at % 5 < 3 { 1 } else { 2 }).collect();
    let mut chance = Chance::new(5);
    let length = about(&mut chance, &[0.02; 60], 0.1);
    let times: Vec<f64> = kinds.iter().map(|kind| if *kind == 1 { 0.003 } else { 0.006 }).collect();
    let tau = about(&mut chance, &times, 0.04);
    (kinds, [length, tau])
}

#[test]
fn two_kinds_that_overlap_in_one_feature_are_two_groups() {
    let (kinds, features) = two_kinds();
    let proposed = group(&features, &GroupsAsked::default()).unwrap();
    assert_eq!(numbers(&proposed), kinds);
    assert_eq!(sizes(&proposed), [36, 24]);
    assert_eq!(numbers(&group(&features, &chosen(2)).unwrap()), kinds);
    let near = proposed.placed.iter().flatten().filter(|placed| placed.distance < 2.0).count();
    assert!(near > 50, "{near} of 60 within two spreads");
}

#[test]
fn the_feature_they_overlap_in_tells_one_group() {
    let (_, [length, _]) = two_kinds();
    assert_eq!(sizes(&group(&[length], &GroupsAsked::default()).unwrap()).len(), 1);
}

#[test]
fn a_burst_like_no_other_is_in_no_group() {
    let (mut kinds, [mut length, mut tau]) = two_kinds();
    length.values.push(0.3);
    tau.values.push(0.05);
    kinds.push(0);
    let groups = group(&[length, tau], &GroupsAsked::default()).unwrap();
    assert_eq!(numbers(&groups), kinds);
    assert_eq!(groups.lacking.get(), 0);
}

#[test]
fn a_burst_without_a_feature_is_in_no_group() {
    let (mut kinds, [length, mut tau]) = two_kinds();
    for (at, none) in [(7, f64::NAN), (20, 0.0)] {
        *tau.values.get_mut(at).unwrap() = none;
        *kinds.get_mut(at).unwrap() = 0;
    }
    let groups = group(&[length, tau], &GroupsAsked::default()).unwrap();
    assert_eq!(numbers(&groups), kinds);
    assert_eq!(groups.lacking.get(), 2);
}

#[test]
fn one_burst_and_none_make_no_group() {
    let one = Feature { compared: Compared::Size, values: vec![1.0] };
    let groups = group(&[one], &GroupsAsked::default()).unwrap();
    assert_eq!((groups.placed, groups.sizes), (vec![None], vec![]));
    let none = Feature { compared: Compared::Size, values: vec![] };
    for asked in [GroupsAsked::default(), chosen(3)] {
        assert_eq!(group(&[none.clone()], &asked).unwrap().placed, []);
    }
}

#[test]
fn equal_bursts_are_one_group_at_no_distance() {
    let same = Feature { compared: Compared::Size, values: vec![2.5; 12] };
    let groups = group(&[same], &GroupsAsked::default()).unwrap();
    assert_eq!(numbers(&groups), [1; 12]);
    assert!(groups.placed.iter().flatten().all(|placed| placed.distance < 1e-6));
}

#[test]
fn shapes_make_groups_of_their_own() {
    let mut chance = Chance::new(9);
    // one kind falls, the other rises
    let parts = (0..8).map(|part| {
        let height = |at: usize| {
            if at.is_multiple_of(2) {
                1.0 - part as f64 / 8.0
            } else {
                part as f64 / 8.0
            }
        };
        Feature {
            compared: Compared::Part,
            values: (0..40).map(|at| height(at) + 0.03 * chance.normal()).collect(),
        }
    });
    let groups = group(&parts.collect::<Vec<_>>(), &GroupsAsked::default()).unwrap();
    let kinds: Vec<u8> = (0..40).map(|at| at % 2 + 1).collect();
    assert_eq!(numbers(&groups), kinds, "of equal groups the one with the first burst is the first");
}

#[test]
fn more_groups_than_there_are_bursts_for_are_fewer() {
    let mut chance = Chance::new(3);
    let few = about(&mut chance, &[1.0, 1.0, 1.0, 9.0, 9.0, 9.0], 0.05);
    assert_eq!(numbers(&group(&[few], &chosen(5)).unwrap()), [1, 1, 1, 2, 2, 2]);
}

#[test]
fn many_bursts_are_grouped_by_a_part_of_them() {
    let of: Vec<f64> = (0..9000).map(|at| if at % 3 == 0 { 1.0 } else { 3.0 }).collect();
    let length = about(&mut Chance::new(21), &of, 0.05);
    let groups = group(&[length], &GroupsAsked::default()).unwrap();
    assert_eq!(groups.sizes.len(), 2);
    let right = numbers(&groups)
        .iter()
        .zip(&of)
        .filter(|(number, of)| **number == if **of > 2.0 { 1 } else { 2 })
        .count();
    assert!(right > 8900, "{right} of 9000");
}

#[test]
fn the_same_bursts_give_the_same_bits() {
    let (_, features) = two_kinds();
    let bits = || -> Vec<Option<u64>> {
        let groups = group(&features, &GroupsAsked::default()).unwrap();
        groups.placed.iter().map(|placed| placed.map(|placed| placed.distance.to_bits())).collect()
    };
    assert_eq!(bits(), bits());
}

#[test]
fn what_cannot_be_compared_is_refused() {
    let of = |values: &[f64]| Feature { compared: Compared::Size, values: values.to_vec() };
    assert_eq!(group(&[], &GroupsAsked::default()), Err(GroupError::NoFeature));
    assert_eq!(group(&[of(&[1.0]), of(&[])], &GroupsAsked::default()), Err(GroupError::Uneven));
    let asked = GroupsAsked { reach: f64::NAN, ..GroupsAsked::default() };
    assert_eq!(group(&[of(&[1.0])], &asked), Err(GroupError::Reach));
}
