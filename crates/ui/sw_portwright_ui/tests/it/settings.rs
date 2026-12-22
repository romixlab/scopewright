//! The Settings panel on the mock dongle.

use egui::vec2;
use sw_panel_testkit::{Bench, shows, until};

#[test]
fn it_opens_on_the_dongle() {
    let bench = Bench::start();
    let mut h = bench.open("portwright-settings", "device.settings", vec2(420.0, 400.0));
    until(&mut h, "the dongle to be read", |h| shows(h, "Settings: live"));
}
