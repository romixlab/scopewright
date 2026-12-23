//! The Tracks controls under a source of several channels (TL-296): what a click there sets, and why one is off.

use crate::{Bench, disabled, until};
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::{Container, FakeEndpoint, FakeInput, Format, UMC202HD_ID};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned};
use sw_api::sw_devices_api::Hub as _;
use sw_api::sw_session_api::{SourceTakesOwned, TakeOnto, TakeSpread};
use sw_audio_in::Act;
use sw_devices::{FakeHub, SOUND_KEY_PREFIX, SoundPort};
use sw_panels::{NEW_TRACKS, SAME_TRACKS, TRACK_EACH, TRACKS};
use sw_session_ui::{RECORD, SourcesPanel};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The role the card is bound to.
const ROLE: &str = "mic0";

/// A panel tall enough for every source of both devices, so a click lands.
const TALL: [f32; 2] = [320.0, 1200.0];

/// A sound card of two channels bound to [ROLE] beside the bench's Portwright.
fn with_card(bench: &Bench) {
    let input = FakeInput::new(FakeEndpoint::umc202hd());
    bench.commands.use_hub(Arc::new(SoundPort::new(Arc::new(FakeHub::new()), Arc::new(input))));
    let api = sw_api::Caller::local(bench.served.clone());
    let (cx, role) = (CallContext::local(), RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short")));
    let key = DeviceKeyOwned(MaxLen::new(format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")).expect("short"));
    block_on(api.hub().bind(&cx, role.clone(), key)).expect("the card is found");
    block_on(api.hub().connect(&cx, role)).expect("bound");
}

/// Sets the card's format, as its own page does.
fn set_format(bench: &Bench) {
    let format = Format::int(96_000, 2, Container::bounded(32), 24).with_mask(0x3);
    let api = sw_api::Caller::local(bench.served.clone());
    block_on(sw_audio_in::act::act(api, ROLE.to_owned(), Act::Format(Some(format)))).expect("the card takes it");
}

/// What the session tells of the card's takes.
fn takes(bench: &Bench) -> SourceTakesOwned {
    bench.sources().into_iter().find_map(|source| source.takes).expect("the card's samples")
}

/// Whether the panel shows the choice labelled `label` as the picked one. A click on a choice it still shows as picked
/// changes nothing, so a test waits for this before the next click.
fn picked(h: &Harness<'_, SourcesPanel>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().toggled() == Some(Toggled::True)
}

#[test]
fn a_click_lays_out_the_sources_next_recording() {
    let bench = Bench::new();
    with_card(&bench);
    set_format(&bench);
    let mut h = bench.harness_of(TALL);
    until(&mut h, "the card's controls", |h| h.query_by_label(TRACKS).is_some());

    h.get_by_label("2").click();
    until(&mut h, "channel 2 off", |_| takes(&bench).layout.off.iter().map(|off| off.get()).eq([1]));
    until(&mut h, "the last channel on stays on", |h| disabled(h, "1"));
    h.get_by_label(TRACK_EACH).click();
    until(&mut h, "a track each", |h| {
        takes(&bench).layout.spread == TakeSpread::Apart && picked(h, TRACK_EACH)
    });
    h.get_by_label(NEW_TRACKS).click();
    until(&mut h, "new tracks", |h| takes(&bench).layout.onto == TakeOnto::New && picked(h, NEW_TRACKS));
    h.get_by_label(SAME_TRACKS).click();
    until(&mut h, "the same tracks", |h| takes(&bench).layout.onto == TakeOnto::Last && picked(h, SAME_TRACKS));
}

#[test]
fn a_source_without_a_format_asks_for_one() {
    let bench = Bench::new();
    with_card(&bench);
    let mut h = bench.harness_of(TALL);

    until(&mut h, "what is missing", |h| h.query_by_label("set a format first").is_some());
}

#[test]
fn the_controls_are_off_while_the_source_records() {
    let bench = Bench::new();
    with_card(&bench);
    set_format(&bench);
    let mut h = bench.harness_of(TALL);
    until(&mut h, "the card's controls", |h| h.query_by_label(TRACKS).is_some());
    assert!(!disabled(&h, TRACK_EACH));

    h.get_by_label("samples").click();
    h.run_steps(2);
    h.get_by_label(RECORD).click();
    until(&mut h, "the card records", |h| h.query_by_label("rec").is_some());

    for control in ["1", TRACK_EACH, NEW_TRACKS] {
        assert!(disabled(&h, control), "{control} waits for the stop");
    }
}
