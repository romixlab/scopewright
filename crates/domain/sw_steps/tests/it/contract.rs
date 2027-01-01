//! Every step keeps the contract.

use crate::made::region;
use eventfull_step_module::module_api::GroupValueOwned;
use eventfull_step_module::tables::{DrawnBand, DrawnBandsOwned};
use eventfull_step_module::{Group, value};
use eventfull_table_testkit::check_steps_but;
use exact_units::{Count, Fixed};
use sw_steps::{
    BandShape, BaselineMethod, BaselineSettingsOwned, Between, CombineSettings, CutSettingsOwned, DecaySettings, FindSettings,
    FitSettingsOwned, GroupsBy, GroupsSettings, KnownSettingsOwned, NormaliseSettingsOwned, NormaliseTo, ResampleSettings,
    RippleSettingsOwned, SmoothSettings, SpikeDirection, SpikesSettings, built_in,
};

/// One scan is none to combine, and bursts without a size are none to group.
const NEED_MORE: [&str; 2] = ["combine", "groups"];

fn bytes<G: Group>(group: &G) -> GroupValueOwned {
    value(group).expect("it has bytes")
}

/// Asks for the band at 1350.
fn known() -> KnownSettingsOwned {
    let band = DrawnBand { place: 1350.0, width: 50.0, height: None };
    KnownSettingsOwned {
        band: DrawnBandsOwned { unit: "1/cm".into(), bands: vec![band] },
        ..KnownSettingsOwned::default()
    }
}

fn ripple() -> RippleSettingsOwned {
    RippleSettingsOwned { shortest: 40.0, longest: 120.0, ..RippleSettingsOwned::default() }
}

#[test]
fn the_steps_keep_the_contract_with_what_they_must_be_given() {
    let given = [
        bytes(&ripple()),
        bytes(&CutSettingsOwned { kept: region(1200.0, 1800.0) }),
        bytes(&ResampleSettings { step: 7.0, between: Between::Straight }),
        bytes(&known()),
    ];
    check_steps_but(&built_in(), &given, &NEED_MORE);
}

#[test]
fn the_steps_keep_the_contract_with_their_other_choices() {
    let start = DrawnBandsOwned {
        unit: "1/cm".into(),
        bands: vec![
            DrawnBand { place: 1350.0, width: 50.0, height: None },
            DrawnBand { place: 1750.0, width: 80.0, height: Some(500.0) },
        ],
    };
    let given = [
        bytes(&SpikesSettings {
            width: Count::<_, u16, _>::bounded(1),
            direction: SpikeDirection::Both,
            ..SpikesSettings::default()
        }),
        bytes(&CombineSettings { level: None, strength: true, ..CombineSettings::default() }),
        bytes(&BaselineSettingsOwned {
            method: BaselineMethod::PolynomialUnder,
            left_out: region(1250.0, 1450.0),
            ..BaselineSettingsOwned::default()
        }),
        bytes(&SmoothSettings {
            derivative: Fixed::<_, _, u8, _>::bounded(2),
            ..SmoothSettings::default()
        }),
        bytes(&RippleSettingsOwned { region: region(1000.0, 2000.0), drift: 0.3, ..ripple() }),
        bytes(&NormaliseSettingsOwned { to: NormaliseTo::Area, region: region(1200.0, 1500.0) }),
        bytes(&CutSettingsOwned { kept: region(1200.0, 1800.0) }),
        bytes(&ResampleSettings { step: 3.0, between: Between::Cubic }),
        bytes(&FindSettings { shoulders: true, ..FindSettings::default() }),
        bytes(&FitSettingsOwned {
            start,
            shape: BandShape::PseudoVoigt,
            moves_most: Some(50.0),
            width_most: Some(300.0),
            bands_table: true,
            ..FitSettingsOwned::default()
        }),
        bytes(&DecaySettings { second: true, shape: true }),
        bytes(&GroupsSettings {
            by: GroupsBy::Both,
            groups: Some(Count::<_, u8, _>::bounded(2)),
            ..GroupsSettings::default()
        }),
        bytes(&KnownSettingsOwned { left_out: region(1600.0, 1900.0), noise: Some(5.0), ..known() }),
    ];
    check_steps_but(&built_in(), &given, &NEED_MORE);
}

#[test]
fn every_step_says_when_it_misleads() {
    for info in built_in().steps().steps {
        assert!(info.about.contains("misleads"), "{}: {}", info.id, info.about);
    }
}
