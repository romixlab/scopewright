//! The Decoders panel in a session with one dongle.

use egui::vec2;
use sw_decode_ui::DecodersWidget;
use sw_panel_testkit::{Bench, shows, until};

#[test]
fn it_opens_in_a_session() {
    let bench = Bench::start();
    let mut h = bench.show(Box::new(DecodersWidget::default()), vec2(420.0, 400.0));
    until(&mut h, "the panel", |h| shows(h, "Decoders"));
}
