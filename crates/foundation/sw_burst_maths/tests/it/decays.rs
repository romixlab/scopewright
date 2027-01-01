//! The decay and the ring of one burst.

use crate::made::{Chance, burst, noisy};
use sw_burst_maths::{Decay, Measured, NoDecay, Term, Terms, measure};

/// The burst `values` measured on noise of `spread` and a level of 0.7.
fn measured(values: &[f64], spread: f64, terms: Terms) -> Measured {
    let mut chance = Chance::new(11);
    let quiet = noisy(&[0.0; 400], &mut chance, (spread, 0.7));
    measure(&quiet, &noisy(values, &mut chance, (spread, 0.7)), terms).unwrap()
}

fn decay(values: &[f64], spread: f64, terms: Terms) -> Decay {
    measured(values, spread, terms).decay.unwrap()
}

/// The time found is the one made, within `share` of it and within five errors.
fn is_near(found: Term, tau: f64, share: f64) {
    let off = (found.tau - tau).abs();
    assert!(off <= share * tau, "{found:?} for {tau}");
    assert!(off <= 5.0 * found.tau_error + 1e-3 * tau, "{found:?} for {tau}");
}

#[test]
fn a_ring_has_the_time_and_the_frequency_it_was_made_with() {
    let values = burst(1500, Some(0.05), |t| (-t / 300.0).exp());
    let all = measured(&values, 0.02, Terms::One);
    let found = all.decay.unwrap();
    is_near(found.first, 300.0, 0.03);
    assert!((found.first.height - 1.0).abs() < 0.05, "{found:?}");
    assert!(found.quality > 0.98, "{found:?}");
    assert_eq!(found.second, None);
    assert!((all.ring.unwrap() - 0.05).abs() < 2e-4, "{all:?}");
    assert!((all.level - 0.7).abs() < 0.01, "{all:?}");
}

#[test]
fn a_pulse_without_a_ring_decays_too() {
    let all = measured(&burst(1500, None, |t| (-t / 300.0).exp()), 0.02, Terms::One);
    is_near(all.decay.unwrap().first, 300.0, 0.05);
    assert_eq!(all.ring, None);
}

#[test]
fn much_noise_makes_the_error_greater_and_not_the_time_wrong() {
    let values = burst(1500, Some(0.05), |t| (-t / 300.0).exp());
    let [clean, rough] = [0.02, 0.1].map(|spread| decay(&values, spread, Terms::One).first);
    assert!((rough.tau - 300.0).abs() < 45.0, "{rough:?}");
    assert!(rough.tau_error > 2.0 * clean.tau_error, "{rough:?} {clean:?}");
}

#[test]
fn a_short_decay_before_a_long_rest_is_found() {
    let values = burst(20_000, Some(0.11), |t| (-t / 90.0).exp());
    is_near(decay(&values, 0.01, Terms::One).first, 90.0, 0.05);
}

#[test]
fn a_rise_before_the_peak_does_not_count() {
    let values = burst(1200, None, |t| if t < 100.0 { t / 100.0 } else { ((100.0 - t) / 200.0).exp() });
    let all = measured(&values, 0.005, Terms::One);
    assert!((all.rise - 100.0).abs() < 6.0, "{all:?}");
    is_near(all.decay.unwrap().first, 200.0, 0.05);
}

#[test]
fn two_exponentials_are_told_from_one() {
    let two = burst(1500, Some(0.05), |t| 0.7 * (-t / 60.0).exp() + 0.3 * (-t / 500.0).exp());
    let found = decay(&two, 0.005, Terms::UpToTwo);
    is_near(found.first, 60.0, 0.1);
    is_near(found.second.unwrap(), 500.0, 0.1);
    assert_eq!(decay(&two, 0.005, Terms::One).second, None, "not asked for");
    let one = burst(1500, Some(0.05), |t| (-t / 300.0).exp());
    assert_eq!(decay(&one, 0.02, Terms::UpToTwo).second, None);
}

#[test]
fn a_burst_that_does_not_decay_says_why() {
    let why = |values: &[f64], spread| measured(values, spread, Terms::UpToTwo).decay.unwrap_err();
    assert_eq!(why(&burst(1500, Some(0.05), |_| 1.0), 0.02), NoDecay::Steady);
    assert_eq!(why(&burst(1500, None, |_| 1.0), 0.02), NoDecay::Steady);
    assert_eq!(why(&burst(2, None, |_| 1.0), 0.02), NoDecay::Short);
    assert_eq!(why(&[0.0; 300], 0.0), NoDecay::Silent);
    let stops = burst(1500, Some(0.05), |t| if t < 1200.0 { 1.0 } else { 0.0 });
    assert_eq!(why(&stops, 0.02), NoDecay::Irregular);
    let steady = measured(&burst(1500, Some(0.05), |_| 1.0), 0.02, Terms::One);
    assert!((steady.ring.unwrap() - 0.05).abs() < 2e-4, "a steady tone rings all the same");
}

#[test]
fn the_shape_and_the_squares_are_those_of_the_samples() {
    let all = measure(&[], &[0.0, 0.0, 1.0, -2.0, 2.0, 1.0, 0.0, 0.0], Terms::One).unwrap();
    assert_eq!(all.shape, Some([0.0, 0.0, 0.5, 1.0, 1.0, 0.5, 0.0, 0.0]));
    assert_eq!((all.peak, all.rise, all.squares), (2.0, 3.0, 10.0));
    assert_eq!(all.decay, Err(NoDecay::Short));
}

#[test]
fn no_samples_and_no_numbers_are_no_burst() {
    assert_eq!(measure(&[], &[], Terms::One), None);
    assert_eq!(measure(&[], &[1.0, f64::NAN], Terms::One), None);
    assert_eq!(measure(&[f64::INFINITY], &[1.0], Terms::One), None);
}

#[test]
fn huge_and_tiny_numbers_are_no_trouble() {
    for height in [1e-30, 1e30] {
        let values = burst(600, Some(0.1), |t| height * (-t / 100.0).exp());
        let found = measure(&[], &values, Terms::UpToTwo).unwrap().decay.unwrap();
        assert!((found.first.tau - 100.0).abs() < 5.0, "{found:?}");
    }
}
