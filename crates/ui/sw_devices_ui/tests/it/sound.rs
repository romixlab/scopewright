//! The sound cards of this PC on the Devices page (DEV-19): the `sound` source on or off with its reason, the cards
//! listed in a group of their own, and while none is listed, why, and the button that opens the audio input panel
//! (DEV-20). The reasons are those of Linux and
//! of the web build.

use super::{click, panel, session_on};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_audio_in::{FakeEndpoint, FakeInput, MissingOwned, NoBackend, Remote};
use std::sync::Arc;
use sw_devices::{FakeHub, NoDevices, SoundPort};
use sw_devices_ui::DevicesPanel;

/// Why Linux lists no sound card.
fn linux() -> MissingOwned {
    MissingOwned::NotBuilt {
        system: "Linux".to_owned(),
        through: "ALSA or PipeWire".to_owned(),
    }
}

/// Hovers `label` until `text` shows; whether it did.
fn says_on_hover(h: &mut Harness<'_, DevicesPanel>, label: &str, text: &str) -> bool {
    h.get_by_label(label).hover();
    h.run_steps(60);
    h.query_by_label_contains(text).is_some()
}

#[test]
fn on_linux_the_sound_source_is_off_and_says_why() {
    let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(NoBackend::new(linux())));
    let mut h = panel(&session_on(Arc::new(port)));
    let why = linux().to_string();

    h.get_by_label("Sound cards");
    h.get_by_label(&format!("No sound card is listed: {why}."));
    assert!(says_on_hover(&mut h, "sound", &format!("Sound cards are not listed: {why}")), "the badge says why");
    h.snapshot_options("sound_off_linux", &sw_ui_testkit::snapshot_options());
}

#[test]
fn in_a_browser_every_source_is_off_and_the_sound_cards_say_why() {
    let port = SoundPort::new(Arc::new(NoDevices), Arc::new(NoBackend::new(MissingOwned::Browser)));
    let h = panel(&session_on(Arc::new(port)));

    h.get_by_label(&format!("No sound card is listed: {}.", MissingOwned::Browser));
    h.get_by_label("Audio input…");
}

#[test]
fn audio_input_opens_the_panel_of_a_free_audio_role_without_a_card() {
    let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(NoBackend::new(linux())));
    let commands = session_on(Arc::new(port));
    commands.set_widget_kinds([sw_panels::AUDIO_INPUT.to_owned()]);
    let mut h = panel(&commands);

    click(&mut h, "Audio input…");

    let api = commands.caller();
    let widgets = futures_lite::future::block_on(api.layouts().widgets(&wire_weaver::CallContext::local())).expect("read");
    let opened: Vec<_> = widgets
        .into_inner()
        .into_iter()
        .map(|widget| {
            let role = sw_panels::device_source(widget.source.as_ref()).map(|source| source.role.0.as_str().to_owned());
            (widget.kind.as_str().to_owned(), role)
        })
        .collect();
    assert_eq!(opened, [(sw_panels::AUDIO_INPUT.to_owned(), Some("audio0".to_owned()))]);
}

#[test]
fn a_listed_sound_card_sits_in_the_sound_cards_group() {
    let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(FakeInput::new(FakeEndpoint::umc202hd())));
    let mut h = panel(&session_on(Arc::new(port)));

    h.get_by_label("UMC202HD 192k");
    h.get_by_label("Sound cards (1)");
    assert!(h.query_by_label_contains("Found (").is_none(), "no other device is found");
    assert!(h.query_by_label("Audio input…").is_none(), "the card's own row leads to its panel");
    assert!(says_on_hover(&mut h, "sound", "opened through fake"), "the badge names the backend");
}

#[test]
fn a_remote_session_s_sound_cards_say_so() {
    let mut endpoint = FakeEndpoint::umc202hd();
    endpoint.endpoint.remote = Some(Remote::Session);
    let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(FakeInput::new(endpoint)));
    let h = panel(&session_on(Arc::new(port)));

    h.get_by_label("UMC202HD 192k");
    h.get_by_label_contains("Remote Desktop connection");
}

#[test]
fn a_session_without_a_port_to_the_sound_cards_says_so() {
    let mut h = panel(&session_on(Arc::new(FakeHub::new())));
    assert!(
        says_on_hover(&mut h, "sound", "Sound cards are not listed: this session was opened without a port"),
        "the badge says why"
    );
}
