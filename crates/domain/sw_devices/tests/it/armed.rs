//! The levels of a device that mounts `ww_arming::Arming`, found in the API the device itself sends (DEV-38).

use sw_devices::{Holder, Lifecycle, NotRead, ProtectedLevel, Protection, Way, lifecycle_path, protected_levels, protection};
use sw_hub_testkit::{ArmedDevice, ArmedKind};
use wire_weaver::by_path::ByPath as _;

/// Whether each level tells who has it.
fn tells(levels: &[ProtectedLevel]) -> Vec<bool> {
    levels.iter().map(|level| matches!(level.way, Way::Arming { tells: true, .. })).collect()
}

#[test]
fn an_armed_level_is_found_with_its_rule_and_safe_values() {
    let device = ArmedDevice::start(ArmedKind::Telling);
    let model = device.api().api().expect("the device describes itself");
    let levels = protected_levels(&model);
    let rules: Vec<_> = levels.iter().map(|level| (level.name(), level.rule())).collect();
    let expected = [
        ("motor", "needs a program, 500 ms"),
        ("axis[]", "needs a program, 1 s"),
        ("fan", "works without a program too, 2 s"),
    ];
    assert_eq!(rules, expected.map(|(name, rule)| (name, rule.to_owned())));
    assert!(levels[0].about().contains("may ask for up to 2 s"), "{}", levels[0].about());
    let safe: Vec<_> = levels[0].safe.iter().map(|output| (output.name.as_str(), output.values())).collect();
    assert_eq!(safe[0], ("enabled", "false".to_owned()));
    assert_eq!(safe[1].0, "brake");
    assert_eq!(tells(&levels), [true; 3]);
    assert_eq!(protection(&model), Protection::Declared);
    assert_eq!(lifecycle_path(&model), None, "it has no level that tells of holds");
}

#[test]
fn a_level_that_leaves_its_state_out_is_never_without_a_program() {
    let device = ArmedDevice::start(ArmedKind::Silent);
    let model = device.api().api().expect("the device describes itself");
    let levels = protected_levels(&model);
    assert_eq!(tells(&levels), [false; 3]);
    let now = Lifecycle::default().levels_now(&levels, &model, &NotRead::default());
    assert!(now.iter().all(|level| level.holder == Holder::NotTold));
    assert_eq!(now[1].words().text, "The device does not tell who holds axis[].");
}

#[test]
fn a_state_that_is_not_read_says_so_with_its_reason() {
    let device = ArmedDevice::start(ArmedKind::Telling);
    let model = device.api().api().expect("the device describes itself");
    let levels = protected_levels(&model);
    let not_read = NotRead {
        missing: vec![("motor.arming.state", "the device refused")],
        failed: None,
    };
    let state = Lifecycle::default();
    let now = state.levels_now(&levels, &model, &not_read);
    let said: Vec<_> = now.iter().map(|level| level.words().text).collect();
    assert_eq!(
        said,
        [
            "Who holds motor is not known: the device refused",
            "Who holds axis[] is not read yet.",
            "Who holds fan is not read yet."
        ]
    );
}
