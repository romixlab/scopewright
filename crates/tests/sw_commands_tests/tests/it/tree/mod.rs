//! The device view's requests over the fake Portwright, reached by its role through the session's gate as the view
//! reaches a device. They need this crate, which `sw_tree`'s own tests can't take: it depends on `sw_tree`.

mod device;
mod following;
mod termination;

use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api::sw_api_types::RoleOwned;
use sw_commands::Commands;
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_tree::Api;
use sw_tree::device::Target;
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath as _;
use wire_weaver::ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;

/// The role the fake hub names the first device by.
const ROLE: &str = "portwright0";

/// The model of the fake device's API.
fn model() -> Arc<ApiBundleOwned> {
    FakePortwright::new().api().expect("the fake device has a model")
}

/// What is asked under `role`; the fake Portwright's API has no hash, so no tag.
fn target(role: &str) -> Target {
    Target { role: role.to_owned(), loaded: None, tag: None }
}

/// A session of the person with one fake Portwright found, connected under [ROLE] when `connected`; the device too.
fn bench(connected: bool) -> (Api, Arc<FakePortwright>) {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
    let hub = FakeHub::new();
    let device = Arc::new(FakePortwright::new());
    hub.plug("portwright", "0A1B", device.clone());
    commands.use_hub(Arc::new(hub));
    let api: Api = commands.caller();
    if connected {
        let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
        futures_lite::future::block_on(api.hub().connect(&CallContext::local(), role)).expect("found");
    }
    (api, device)
}
