//! The app's own modules, as every user of a module takes them.

use eventfull_step_api::StepModuleDyn;
use std::sync::{Arc, Mutex};
use sw_modules::{InUse, Listed, StartedBy};

#[test]
fn a_step_of_the_app_starts_from_the_list() {
    let in_use = InUse::own();
    let steps = &in_use.steps[0];
    assert!(!steps.is_program);
    assert!(steps.offers.iter().any(|step| step.id == "baseline"));
    let named = steps.offers.iter().flat_map(|step| &step.settings);
    for id in named {
        assert!(steps.groups.iter().any(|group| group.id == *id), "{id} is described");
    }
    assert!(steps.start().is_ok());
}

#[test]
fn a_start_is_the_persons_only_where_it_says_so() {
    let own = sw_steps::built_in();
    let shape = own.shape().expect("the module describes itself");
    let starts = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&starts);
    let program = Listed::program_for(shape, own.steps().steps.clone(), move |by, stopping| {
        told.lock().expect("no start panics").push((by, stopping()));
        Ok(Box::new(sw_steps::built_in()) as Box<dyn StepModuleDyn>)
    });
    assert!(program.is_program);
    assert!(!program.has_network);
    assert!(program.clone().with_network(true).clone().has_network);
    assert!(program.start().is_ok());
    assert!(program.start_for(StartedBy::Person, Arc::new(|| true)).is_ok());
    assert_eq!(*starts.lock().expect("no start panics"), [(StartedBy::Other, false), (StartedBy::Person, true)]);
}
