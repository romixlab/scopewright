//! The app's own modules, as every user of a module takes them.

use sw_programs::InUse;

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
