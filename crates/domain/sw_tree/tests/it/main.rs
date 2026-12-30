//! The tree over the model of the fake Portwright. The requests to the device itself, through the session's gate, are
//! among the tests of `sw_commands`.

mod form;
mod model;
mod slots;

use std::sync::Arc;
use sw_fake_device::FakePortwright;
use wire_weaver::by_path::ByPath as _;
use ww_self::ApiBundleOwned;

/// The model of the fake device's API.
fn model() -> Arc<ApiBundleOwned> {
    FakePortwright::new().api().expect("the fake device has a model")
}
