//! The audio input panel's calls on the real card (DEV-20): the UMC202HD through WASAPI exclusive, read, set to
//! 96 kHz, recorded and stopped through `sw_audio_in` as the panel does, its levels, counters and clock fit read back
//! while it records. Gain and mute are read only: they must be as they were after the take.
//!
//! It needs the card plugged in and silent on its output, so it is ignored; on the card's PC:
//! `cargo test -p scopewright --test it audio_panel -- --ignored --nocapture`, with `SW_RECORD_SECONDS` (20 by default).

use eventfull_audio_in::{Container, Format, StateOwned};
use eventfull_audio_wasapi::WasapiInput;
use futures_lite::future::block_on;
use scopewright::session::Session;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::RoleOwned;
use sw_api::sw_devices_api::Hub as _;
use sw_audio_in::{Act, Phase, Reach, Readings, words};
use sw_devices::{FakeHub, SoundPort};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The role the card is bound to.
const ROLE: &str = "umc";

/// What the UMC202HD delivers at 96 kHz: 24 valid bits in 32, two channels.
const AT_96K: Format = Format::int(96_000, 2, Container::bounded(32), 24).with_mask(0x3);

/// How long it records without `SW_RECORD_SECONDS`: past the clock fit's trust.
const SECONDS_DEFAULT: u64 = 20;

/// What the card's name holds.
const CARD: &str = "UMC202HD";

/// The card's gain and mute in words.
fn gain_and_mute(state: &StateOwned) -> String {
    let gain = state.volume.as_ref().map_or_else(
        || "no gain".to_owned(),
        |volume| {
            let channels: Vec<String> = volume.channels.iter().map(|gain| words::gain(*gain)).collect();
            format!("master {} dB, channels {} dB", words::gain(volume.master), channels.join(" / "))
        },
    );
    format!("{gain}, mute {:?}", state.mute)
}

/// The readings in one line.
fn line(readings: &Readings) -> String {
    let levels = readings.levels.as_ref().map_or_else(
        || "no levels".to_owned(),
        |levels| {
            let peaks: Vec<String> = levels.channels.iter().map(|channel| words::signed(f64::from(channel.peak.get()), 1)).collect();
            format!("peaks {} dBFS", peaks.join(" / "))
        },
    );
    let counters = readings.counters.as_ref().map_or_else(
        || "no counters".to_owned(),
        |counters| {
            format!(
                "{} frames, {} gaps, {} lost, {} overruns, queued {:?}",
                words::grouped(counters.frames.get()),
                counters.gaps.get(),
                counters.frames_lost.get(),
                counters.overruns.get(),
                counters.queued.map(|queued| queued.get())
            )
        },
    );
    let clock = readings.clock.as_ref().and_then(|clock| clock.estimate.as_ref()).map_or_else(
        || "no fit".to_owned(),
        |fit| {
            format!(
                "{} ppm ±{:.1}, {:.2} Hz, residual {} µs, trusted {}",
                words::signed(f64::from(fit.ppm.get()), 1),
                fit.ppm_error.get(),
                fit.rate.get(),
                fit.residual.get() / 1_000,
                fit.trusted
            )
        },
    );
    format!("{levels}; {counters}; clock {clock}")
}

#[test]
#[ignore = "records the UMC202HD: run on its PC"]
fn the_panel_records_the_umc202hd_at_96_khz_with_live_readings() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = Session::on_files("roman", [3; 16], root.path().to_owned(), sw_commands::Limits::default()).expect("a project");
    let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(WasapiInput::new()));
    session.commands().use_hub(Arc::new(port));
    let (served, cx) = (session.served(), CallContext::local());
    let devices = block_on(served.hub().devices(&cx)).expect("the devices").into_inner();
    let found = devices.iter().find(|device| device.product.contains(CARD)).expect("the UMC202HD is plugged in");
    let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
    block_on(served.hub().bind(&cx, role.clone(), found.key.clone())).expect("a found device");
    block_on(served.hub().connect(&cx, role)).expect("bound");

    let api = session.commands().caller();
    let card = || match block_on(sw_audio_in::read::card(api.clone(), ROLE.to_owned())).expect("reads") {
        Reach::Up(card) => *card,
        Reach::Absent => panic!("the card is connected"),
    };
    let act = |act: Act| block_on(sw_audio_in::act::act(api.clone(), ROLE.to_owned(), act)).expect("the card takes it");
    let readings = || block_on(sw_audio_in::read::readings(api.clone(), ROLE.to_owned())).expect("reads");

    let before = card();
    println!("before: {}; {} formats offered", gain_and_mute(&before.state), before.probe.formats.len());
    act(Act::Format(Some(AT_96K)));
    assert_eq!(card().format, Some(AT_96K), "the card keeps 96 kHz");
    act(Act::Record);

    let seconds = std::env::var("SW_RECORD_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(SECONDS_DEFAULT);
    let mut last = Readings::default();
    for second in 1..=seconds {
        std::thread::sleep(Duration::from_secs(1));
        last = readings().expect("a stream ran");
        let phase = Phase::of(&Reach::Up(Box::new(card())), Some(&last), false);
        println!("{second:>3} s {}: {}", phase.word(), line(&last));
        assert_eq!(phase, Phase::Recording, "the panel shows a recording");
    }
    act(Act::Stop);
    let stopped = readings().expect("the last stream's readings stay");
    println!("stopped: {}", line(&stopped));

    let after = card();
    println!("after: {}", gain_and_mute(&after.state));
    assert_eq!(after.state.volume, before.state.volume, "gain as it was");
    assert_eq!(after.state.mute, before.state.mute, "mute as it was");
    assert!(
        last.levels.is_some_and(|levels| levels.channels.len() == 2),
        "levels of both channels while it records"
    );
    let fit = last.clock.and_then(|clock| clock.estimate).expect("a clock fit while it records");
    assert!(fit.ppm.get().abs() < 1_000.0, "{} ppm", fit.ppm.get());
    let counters = stopped.counters.expect("the stream's counters");
    assert!(counters.stopped.is_some(), "the stream stopped");
    assert!(
        counters.frames.get() >= seconds * 96_000 * 9 / 10,
        "{} frames in {seconds} s",
        counters.frames.get()
    );
}
