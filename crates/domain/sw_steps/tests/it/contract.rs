//! Every step keeps the contract.

use eventfull_table_testkit::check_steps;

#[test]
fn the_apps_own_steps_keep_the_contract() {
    check_steps(&sw_steps::built_in(), &[]);
}
