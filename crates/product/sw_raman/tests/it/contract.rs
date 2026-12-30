//! The module keeps the contract of steps, in the process of a test and as a program.

use crate::made::laser;
use eventfull_step_module::value;
use eventfull_table_testkit::{check_steps, check_steps_program};
use std::path::Path;
use sw_raman::{AxisSettings, NamesSettings, RatioSettings, SiliconSettings, TubeRelation, TubesSettings, module};

/// Only the step that turns wavelengths into shifts must be given something: the laser.
#[test]
fn the_steps_keep_the_contract() {
    check_steps(&module(), &[laser(514.5)]);
}

#[test]
fn the_steps_keep_the_contract_with_their_other_choices() {
    let given = [
        Ok(laser(633.0)),
        value(&AxisSettings { offset: Some(-1.5) }),
        value(&NamesSettings { nanotubes: true }),
        value(&RatioSettings { d: Some(1350.0), g: Some(1600.0) }),
        value(&SiliconSettings { reference: 520.45, reach: 5.0 }),
        value(&TubesSettings { relation: TubeRelation::Own, ..TubesSettings::default() }),
    ];
    check_steps(&module(), &given.map(|given| given.expect("it has bytes")));
}

#[test]
fn the_program_keeps_the_contract() {
    check_steps_program(Path::new(env!("CARGO_BIN_EXE_sw_raman")), &[laser(514.5)]);
}

#[test]
fn every_step_says_when_it_misleads() {
    for step in module().steps().steps {
        assert!(step.about.contains("misleads"), "{}: {}", step.id, step.about);
        assert!(step.about.len() <= 300, "{}: {} bytes", step.id, step.about.len());
    }
}
