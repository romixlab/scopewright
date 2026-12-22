//! The GPIO panel on Portwright's mock.

mod gpio;

// The panel is found by the kind this crate submits.
use sw_gpio_ui as _;

// For the tests to come; each `as _` goes once a test names the crate.
use egui_kittest as _;
use sw_mock_portwright as _;
