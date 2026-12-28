//! The frame of the tile over the fake bus: every state a bus can be in, and a register read from a bus that was off.

use crate::{BUS, Bench, CHIP, ROLE, at};
use egui::vec2;
use egui_kittest::Harness;
use sw_api::sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
use sw_device_panels::PanelApi;
use sw_fake_device::{I2cLine, I2cStep};
use sw_i2c::Reply;
use sw_i2c::control::{self, BusAnswer, BusRequest, FREE_PULSES, SPEED_PRESET};
use sw_i2c_ui::{Answered, BusState, BusTile, TileBus};
use sw_panel_testkit::{until, until_some};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ww_api::prelude::MaxLen;
use ww_i2c::I2cAddress;
use ww_si::Bytes;

/// The tile of [BUS], settled, its bus off with a level of 3.3 V.
fn tile(bench: &Bench) -> Harness<'static, BusTile> {
    let bus = &bench.device.i2cs()[0];
    bus.start_off();
    bus.set_level(3_300);
    open(bench)
}

fn open(bench: &Bench) -> Harness<'static, BusTile> {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let pins = PanelApi::on(&bench.commands, runtime.clone());
    let tile = BusTile::new(bench.api.clone().promises(runtime), pins, ROLE, BUS).expect("a bus");
    let mut h = sw_ui_testkit::settled(vec2(760.0, 400.0), manual, BusTile::ui, tile);
    // the project's files are read on a thread of their own
    until_bus(&mut h, "the bus and its file", |bus| bus.state() != BusState::Reading);
    h
}

/// Draws until `done` holds for the bus of the tile.
fn until_bus(h: &mut Harness<'_, BusTile>, what: &str, done: impl Fn(&TileBus) -> bool) {
    until(h, what, |h| done(h.state().bus()));
}

/// Asks for `request` and draws until its answer came.
fn ask(h: &mut Harness<'_, BusTile>, request: BusRequest) -> Answered {
    let ticket = h.state_mut().bus_mut().ask(request).expect("room for one");
    until_bus(h, "the answer", |bus| bus.answer(ticket).is_some());
    h.state().bus().answer(ticket).expect("it came").clone()
}

fn state(h: &Harness<'_, BusTile>) -> BusState {
    h.state().bus().state()
}

fn turn_on() -> BusRequest {
    BusRequest::Configure(control::on(SPEED_PRESET, None))
}

/// The register `0x75` of [CHIP].
fn register() -> BusRequest {
    let write = MaxLen::new(vec![0x75]).expect("one byte");
    BusRequest::Send(I2cTransactionOwned {
        name: MaxLen::default(),
        addr: I2cAddress::seven(CHIP).expect("7-bit"),
        kind: I2cTransactionKindOwned::WriteRead { write, len: Bytes::new(1) },
    })
}

#[test]
fn a_bus_that_was_off_is_turned_on_scanned_and_read() {
    let bench = Bench::new();
    let mut h = tile(&bench);
    assert_eq!(state(&h), BusState::Off { takes_from: None });
    assert_eq!(bench.device.i2cs()[0].steps(), [], "opening the tile asks nothing of the bus");

    let on = ask(&mut h, turn_on());
    let Ok(BusAnswer::Configured(config)) = on.answer else {
        panic!("{on:?}")
    };
    assert_eq!(control::speed(&config), Some(SPEED_PRESET));
    assert_eq!(state(&h), BusState::On { config: Some(config) });

    ask(&mut h, BusRequest::Scan);
    let found: Vec<_> = h.state().bus().found().expect("a scan").to_vec();
    assert_eq!(found, [0x08, CHIP].map(|address| I2cAddress::seven(address).expect("7-bit")));

    let read = ask(&mut h, register());
    assert!(matches!(&read.answer, Ok(BusAnswer::Reply(Reply::Done(data))) if data == &[0x71]), "{read:?}");

    ask(&mut h, BusRequest::Configure(control::off()));
    assert_eq!(state(&h), BusState::Off { takes_from: None });
}

#[test]
fn each_cause_that_keeps_a_bus_off_is_a_state_of_its_own() {
    let bench = Bench::new();
    let mut h = tile(&bench);
    let bus = &bench.device.i2cs()[0];

    bus.set_level(0);
    ask(&mut h, turn_on());
    assert_eq!(state(&h), BusState::NoLevel);

    bus.set_level(3_300);
    bus.hold(true);
    ask(&mut h, turn_on());
    assert!(matches!(state(&h), BusState::Held { by } if by.contains("uart[0]")));

    bus.hold(false);
    ask(&mut h, register());
    assert_eq!(state(&h), BusState::Off { takes_from: None }, "a send to a bus that is off");
}

#[test]
fn clock_pulses_free_a_chip_and_not_a_short() {
    let bench = Bench::new();
    let mut h = tile(&bench);
    let bus = &bench.device.i2cs()[0];
    ask(&mut h, turn_on());

    bus.stick(I2cLine::Sda, true);
    ask(&mut h, register());
    assert_eq!(state(&h), BusState::Stuck { scl_low: false, sda_low: true });
    ask(&mut h, BusRequest::Free(FREE_PULSES));
    assert!(state(&h).is_on());

    bus.stick(I2cLine::Scl, false);
    ask(&mut h, BusRequest::Free(FREE_PULSES));
    assert_eq!(state(&h).why_not().as_deref(), Some("SCL is held low"));
    assert_eq!(bus.steps().last(), Some(&I2cStep::Free));
}

#[test]
fn what_is_kept_of_a_bus_is_there_in_the_next_tile() {
    let bench = Bench::new();
    let mut h = open(&bench);
    let named = |file: &mut sw_i2c::bench::BusFile| "gyro".clone_into(&mut file.chip_mut(at(CHIP)).name);
    h.state_mut().bus_mut().change_file(named).expect("the file is read");
    until_bus(&mut h, "the file kept", |bus| !bus.is_file_unkept());
    assert_eq!(h.state().bus().file_failure(), None);

    let other = open(&bench);
    let file = other.state().bus().file().expect("a file").clone();
    assert_eq!(file.chip(at(CHIP)).map(|chip| chip.name.as_str()), Some("gyro"));
}

#[test]
fn a_register_map_of_the_library_comes_whole() {
    let bench = Bench::new();
    let mut h = open(&bench);
    let id = h.state_mut().bus_mut().chips_at(at(0x08));
    assert_eq!(id, None, "asked for the first time");
    let chips = until_some(&mut h, "the chips", |h| h.state_mut().bus_mut().chips_at(at(0x08))).expect("chips");
    let id = chips[0].map.as_ref().expect("a chip with a map").to_string();
    assert_eq!(h.state_mut().bus_mut().map(&id), None, "asked for the first time");
    let map = until_some(&mut h, "the map", |h| h.state_mut().bus_mut().map(&id)).expect("a map");
    let built_in = sw_regmap::ChipMap::from(sw_regmap::MAPS[0]);
    assert_eq!((map.registers.clone(), map.check.clone()), (built_in.registers.clone(), built_in.check));
    for register in &map.registers {
        let group = |map: &sw_regmap::ChipMap| map.groups.iter().find(|group| group.holds(register)).map(|group| group.name.clone());
        assert_eq!(group(&map), group(&sw_regmap::ChipMap::from(sw_regmap::MAPS[0])), "{}", register.name);
    }
}
