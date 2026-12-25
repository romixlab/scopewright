//! What a panel learns of the properties it follows on Portwright's own mock.

use super::ROLE;
use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use portwright_api::TargetLevel;
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_commands::Commands;
use sw_mock_portwright::MockPortwright;
use sw_mock_portwright::mock::Supply;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_tree::{Api, Change, Device, Live, Model, Plan, Value, live};
use wire_weaver::call::{Error, ItemStream};
use ww_si::{Millis, Volt};

/// VIO and what the last search for the target's level found.
#[derive(Debug, Default)]
struct Vio {
    level: Option<Volt>,
    target: Option<TargetLevel>,
}

impl Model for Vio {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().follow("vio", &["level", "target"], Millis::new(1)))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            "vio.level" => self.level = Some(value.read()?),
            _ => self.target = Some(value.read()?),
        }
        Ok(())
    }
}

/// The changes of [Vio] on `mock`, connected under [ROLE].
fn followed(mock: &MockPortwright) -> ItemStream<Change> {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
    commands.mount(ROLE, mock.api()).expect("the role is free");
    let api: Api = commands.caller();
    let device = block_on(Device::reach(api, ROLE.to_owned())).expect("reads").expect("connected");
    Box::pin(live::changes::<Vio>(device).map(Ok))
}

/// Takes `changes` into `live` until `done` holds; panics when they stop before.
#[track_caller]
fn until(mock: &MockPortwright, changes: &mut ItemStream<Change>, live: &mut Live<Vio>, done: impl Fn(&Live<Vio>) -> bool) {
    while !done(live) {
        live.take(mock.next(changes));
    }
}

#[test]
fn a_followed_item_the_firmware_does_not_serve_is_missing_until_it_does() {
    let mock = MockPortwright::start();
    mock.with(|state| {
        state.vio_supply = Supply::Fixed;
        state.vio_mv = 3_300;
    });
    let (mut changes, mut live) = (followed(&mock), Live::default());
    until(&mock, &mut changes, &mut live, |live| live.missing("vio.target").is_some());
    until(&mock, &mut changes, &mut live, |live| live.model.level.is_some());
    assert_eq!(live.missing("vio.level"), None, "it is served");

    mock.with(|state| state.vio_supply = Supply::Dac);
    until(&mock, &mut changes, &mut live, |live| live.model.target.is_some());
    assert_eq!(live.all_missing().count(), 0);
}
