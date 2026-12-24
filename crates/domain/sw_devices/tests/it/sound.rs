//! Sound cards beside the hub's devices: listed, opened as a mount, and reached by a recording (DEV-19).

use eventfull_audio_in::{
    Captured, ChangeKind, ChannelSetupOwned, Container, CountersOwned, FakeEndpoint, FakeInput, Format, Gain, InputKind, MissingOwned,
    NoBackend, NoticeOwned, ProbeCause, ProbeOwned, Probed, RefusalOwned, Remote, SetupOwned, UMC202HD_ID,
};
use exact_units::Fixed;
use futures_lite::future::block_on;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sw_api::sw_api_types::PRODUCT_MAX;
use sw_api::sw_devices_api::LOCATION_MAX;
use sw_devices::{Found, HubPort, Listing, NoDevices, PortError, Presence, Route, SOUND_KEY_PREFIX, Sound, SoundError, SoundPort};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use wire_weaver::slot::MountBackend;

/// Item ids of `AudioInputApi`, in its order.
const FORMAT: u32 = 4;
const SETUP: u32 = 6;

fn port(endpoint: FakeEndpoint) -> SoundPort<FakeInput> {
    SoundPort::new(Arc::new(NoDevices), Arc::new(FakeInput::new(endpoint)))
}

fn umc_key() -> String {
    format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")
}

fn listed(port: &SoundPort<FakeInput>) -> Found {
    let listing = block_on(port.devices()).expect("lists");
    listing.found.into_iter().find(|found| found.key == umc_key()).expect("the endpoint is listed")
}

fn at_192k() -> Option<Format> {
    Some(Format::int(192_000, 2, Container::bounded(32), 24).with_mask(0x3))
}

/// Writes `value` to item `item` of the mount, as a client does.
fn write(mount: &Arc<dyn MountBackend>, item: u32, value: &impl SerializeShrinkWrapOwned) {
    let bytes = value.to_ww_bytes_owned().expect("encodes");
    block_on(mount.request(&CallContext::local(), &[item], PathOp::Write(bytes))).expect("written");
}

#[test]
fn an_endpoint_is_listed_as_a_device() {
    let found = listed(&port(FakeEndpoint::umc202hd()));

    assert_eq!(found.product, "UMC202HD 192k");
    assert_eq!(found.serial, UMC202HD_ID);
    assert_eq!(found.location.as_deref(), Some("Line (UMC202HD 192k)"));
    assert_eq!(found.firmware.as_deref(), Some("USB Audio Class 2 Device 10.0.26100.10248"));
    assert_eq!(found.presence, Presence::Present);
    assert!(found.api.as_deref().is_some_and(|api| api.starts_with("eventfull_audio_in@")), "{:?}", found.api);
}

#[test]
fn the_sources_name_the_backend_that_lists_the_sound_cards() {
    let listing = block_on(port(FakeEndpoint::umc202hd()).devices()).expect("lists");

    assert_eq!(listing.sources.sound, Sound::Listed { backend: "fake".to_owned(), remote: false });
}

#[test]
fn a_remote_session_s_sources_say_so() {
    let mut endpoint = FakeEndpoint::umc202hd();
    endpoint.endpoint.remote = Some(Remote::Session);

    let listing = block_on(port(endpoint).devices()).expect("lists");

    assert_eq!(listing.sources.sound, Sound::Listed { backend: "fake".to_owned(), remote: true });
}

#[test]
fn where_no_backend_serves_the_sound_cards_none_is_listed_and_the_sources_say_why() {
    let why = MissingOwned::NotBuilt {
        system: "Linux".to_owned(),
        through: "ALSA or PipeWire".to_owned(),
    };
    let port = SoundPort::new(Arc::new(NoDevices), Arc::new(NoBackend::new(why.clone())));

    let listing = block_on(port.devices()).expect("lists");

    assert!(listing.found.is_empty(), "{:?}", listing.found);
    assert_eq!(listing.sources.sound, Sound::Off(why.to_string()));
    let browser = SoundPort::new(Arc::new(NoDevices), Arc::new(NoBackend::new(MissingOwned::Browser)));
    let listing = block_on(browser.devices()).expect("lists");
    assert_eq!(listing.sources.sound, Sound::Off(MissingOwned::Browser.to_string()));
}

#[test]
fn names_longer_than_the_device_list_holds_are_clipped_with_a_mark() {
    let mut endpoint = FakeEndpoint::umc202hd();
    endpoint.endpoint.device = "Creative Live! Cam Sync 1080p V2 Audio".to_owned();
    endpoint.endpoint.name = "Набор микрофонов (Creative Live! Cam Sync 1080p V2 Audio)".to_owned();

    let found = listed(&port(endpoint));

    assert_eq!(found.product, "Creative Live! Cam Sync 1080p…");
    assert!(found.product.len() <= PRODUCT_MAX);
    assert_eq!(found.location.as_deref(), Some("Набор микрофонов (Creative Live! Cam Sync 1080…"));
    assert!(found.location.as_ref().is_some_and(|location| location.len() <= LOCATION_MAX));
    assert_eq!(found.serial, UMC202HD_ID, "an id is never clipped");
}

#[test]
fn an_unplugged_endpoint_is_gone() {
    let mut endpoint = FakeEndpoint::umc202hd();
    endpoint.endpoint.presence = eventfull_audio_in::Presence::Unplugged;

    assert_eq!(listed(&port(endpoint)).presence, Presence::Gone);
}

#[test]
fn an_opened_endpoint_is_reached_by_a_recording_until_closed() {
    let port = port(FakeEndpoint::umc202hd());
    let key = umc_key();
    assert!(port.sound(&key).is_none(), "closed");

    let mount = block_on(port.open(&key)).expect("opens");
    assert!(mount.api().is_some(), "the generic view reads its model");
    let found = listed(&port);
    assert_eq!((found.presence, found.route), (Presence::Open, Some(Route::Direct)));
    assert!(port.sound(&key).is_some(), "open");

    block_on(port.close(&key)).expect("closes");
    assert!(port.sound(&key).is_none(), "closed again");
    assert_eq!(listed(&port).presence, Presence::Present);
}

#[test]
fn followers_hear_the_endpoints_with_the_hubs_devices() {
    let port = port(FakeEndpoint::umc202hd());
    let heard: Arc<Mutex<Vec<Option<Listing>>>> = Arc::default();
    let into = Arc::clone(&heard);
    port.follow(Arc::new(move |listing| into.lock().expect("unpoisoned").push(listing.cloned())));

    block_on(port.open(&umc_key())).expect("opens");

    let heard = heard.lock().expect("unpoisoned");
    let presences: Vec<_> = heard.iter().flatten().flat_map(|listing| &listing.found).map(|found| found.presence).collect();
    assert_eq!(presences, [Presence::Present, Presence::Open]);
}

#[test]
fn other_keys_go_to_the_hub() {
    let port = port(FakeEndpoint::umc202hd());

    assert!(matches!(block_on(port.open("usb:1209:0001:7")), Err(PortError::UnknownDevice)));
    assert!(matches!(block_on(port.open("sound:nothing")), Err(PortError::UnknownDevice)));
}

#[test]
fn a_sound_card_neither_blinks_nor_moves() {
    let port = port(FakeEndpoint::umc202hd());

    let blink = block_on(port.identify(&umc_key()));
    assert!(matches!(blink, Err(PortError::Hub(_))), "{blink:?}");
    assert!(matches!(block_on(port.move_to(&umc_key(), Route::Hub)), Err(PortError::Move { .. })));
}

#[test]
fn a_recording_opens_at_the_format_set_with_the_setup_kept() {
    let port = port(FakeEndpoint::umc202hd());
    let mount = block_on(port.open(&umc_key())).expect("opens");
    let setup = SetupOwned {
        channels: vec![ChannelSetupOwned {
            input: InputKind::Instrument,
            gain: Some(Gain::try_new(20.0).expect("finite")),
            phantom: Some(false),
            pad: None,
            note: "pickup".to_owned(),
        }],
    };
    write(&mount, FORMAT, &at_192k());
    write(&mount, SETUP, &setup);

    let opened = port.sound(&umc_key()).expect("open").open().expect("opens at 192 kHz");

    assert_eq!(Some(opened.stream.info().format), at_192k());
    assert_eq!(opened.source.setup, Some(setup));
    assert_eq!(opened.source.endpoint.id, UMC202HD_ID);
}

/// A card with one channel noted as `note`.
fn noted(note: &str) -> SetupOwned {
    let channel = ChannelSetupOwned {
        input: InputKind::Instrument,
        gain: None,
        phantom: None,
        pad: None,
        note: note.to_owned(),
    };
    SetupOwned { channels: vec![channel] }
}

#[test]
fn a_card_starts_with_the_setup_kept_of_it_and_each_other_one_is_told_once() {
    let told = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&told);
    let kept = [(UMC202HD_ID.to_owned(), noted("bridge"))].into();
    let port = port(FakeEndpoint::umc202hd())
        .with_set_ups(kept, move |id, setup| heard.lock().expect("no test panicked").push((id.to_owned(), setup.clone())));
    let mount = block_on(port.open(&umc_key())).expect("opens");
    let sound = port.sound(&umc_key()).expect("open");
    assert_eq!(sound.setup(), noted("bridge"), "as it was kept");

    write(&mount, SETUP, &noted("bridge"));
    write(&mount, SETUP, &noted("neck"));
    write(&mount, SETUP, &noted("neck"));

    assert_eq!(sound.setup(), noted("neck"));
    assert_eq!(*told.lock().expect("no test panicked"), [(UMC202HD_ID.to_owned(), noted("neck"))]);
}

#[test]
fn a_rate_the_same_devices_output_holds_keeps_a_recording_from_starting() {
    let port = port(FakeEndpoint::umc202hd().while_playing(Fixed::new(48_000), 4711));
    let mount = block_on(port.open(&umc_key())).expect("opens");
    write(&mount, FORMAT, &at_192k());

    let sound = port.sound(&umc_key()).expect("open");
    let refused = sound.open();

    let Err(SoundError::Blocked(blocking)) = refused else {
        panic!("blocked: {:?}", refused.err())
    };
    assert!(matches!(blocking.as_slice(), [NoticeOwned::NotTaken { .. }]), "{blocking:?}");
    let told = sound.notices().expect("checks");
    assert!(
        told.iter().any(|notice| matches!(notice, NoticeOwned::SameDevice { .. })),
        "why it is not taken: {told:?}"
    );
}

/// Item ids of `AudioInputApi`'s probe and readings, in its order.
const PROBE: u32 = 1;
const COUNTERS: u32 = 11;
const PROBED: u32 = 14;

/// Longest a test waits for the follow thread: far past its settle time and any load.
const WAIT_MAX: Duration = Duration::from_secs(60);

/// What the method `item` of the mount answers, called without arguments.
fn answer<T: DeserializeShrinkWrapOwned>(mount: &Arc<dyn MountBackend>, item: u32) -> T {
    let answer = block_on(mount.request(&CallContext::local(), &[item], PathOp::Call(Vec::new()))).expect("answers");
    let PathAnswer::Bytes(bytes) = answer else {
        panic!("item {item} answers bytes")
    };
    Result::<T, RefusalOwned>::from_ww_bytes_owned(&bytes).expect("decodes").expect("answered")
}

/// Waits until `done`, at most [WAIT_MAX].
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT_MAX;
    while !done() {
        assert!(Instant::now() < deadline, "{what}: not within {WAIT_MAX:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_recording_is_measured_for_every_client_as_it_is_read() {
    let port = port(FakeEndpoint::umc202hd());
    let mount = block_on(port.open(&umc_key())).expect("opens");
    write(&mount, FORMAT, &at_192k());
    assert_eq!(answer::<Option<CountersOwned>>(&mount, COUNTERS), None, "nothing recorded yet");

    let mut opened = port.sound(&umc_key()).expect("open").open().expect("opens");
    opened.stream.start().expect("starts");
    let mut blocks = 0;
    while blocks < 5 {
        if let Some(Captured::Block(_)) = opened.stream.next(Duration::ZERO).expect("reads") {
            blocks += 1;
        }
    }

    let counters = answer::<Option<CountersOwned>>(&mount, COUNTERS).expect("counted");
    assert_eq!(counters.blocks.get(), 5);
}

#[test]
fn an_opened_endpoint_is_probed_again_on_a_change_the_system_tells() {
    let input = Arc::new(FakeInput::new(FakeEndpoint::umc202hd()));
    let port = SoundPort::new(Arc::new(NoDevices), Arc::clone(&input));
    let mount = block_on(port.open(&umc_key())).expect("opens");
    assert_eq!(answer::<Option<Probed>>(&mount, PROBED), None, "probed when first asked");
    answer::<ProbeOwned>(&mount, PROBE);
    let first = answer::<Option<Probed>>(&mount, PROBED).expect("probed");
    assert_eq!((first.count.get(), first.cause), (1, ProbeCause::First));
    assert_eq!(input.watches(), 1);

    input.tell_change(UMC202HD_ID, ChangeKind::Device);

    until("probed again", || {
        answer::<Option<Probed>>(&mount, PROBED).is_some_and(|probed| probed.count.get() == 2)
    });
    let again = answer::<Option<Probed>>(&mount, PROBED).expect("probed");
    assert_eq!(again.cause, ProbeCause::Changed { kind: ChangeKind::Device });
    drop((mount, port));
    assert_eq!(input.watches(), 0, "the port's end ends the watch");
}
