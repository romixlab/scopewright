//! The technical details and the trouble of a sound card in the Record panel, through `SoundParts` as the panel drives
//! it, over the real command API and eventfull's fake UMC202HD: every row is found by its label, what a control asks
//! reaches the card, and what changes nothing for a recording has no line.

use super::{AT_96K, Bench, ROLE, click, until, until_shown};
use egui::accesskit::Role;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::{FakeEndpoint, HolderOwned, Period};
use exact_units::Nanos;
use futures_lite::future::block_on;
use sw_api::sw_session_api::SourceInfoOwned;
use sw_audio_in::Act;
use sw_audio_in_ui::{PanelApi, SoundParts};
use sw_record_ui::{Input, InputParts as _};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};

/// The panel's width in the mock-ups, and a height that shows every row.
const NARROW: egui::Vec2 = vec2(344.0, 1600.0);

/// Every row of the details, by its label.
const ROWS: [&str; 21] = [
    "Block",
    "Block lengths",
    "Data lost",
    "Clock",
    "True rate",
    "Buffer",
    "Position",
    "Thread",
    "Counters",
    "Tried",
    "Channels",
    "Effects",
    "Shares clock",
    "Known quirks",
    "Held by",
    "Clock source",
    "Driver",
    "USB",
    "Port",
    "Serial",
    "Endpoint id",
];

/// The eight counters, by their labels.
const COUNTERS: [&str; 8] = [
    "Gaps flagged",
    "Samples lost",
    "Overruns",
    "Stalls",
    "Padding marks",
    "Events lost",
    "Silent blocks",
    "Time errors",
];

/// Why a control is off while the input records.
const RECORDS: &str = "this recording runs. Stop it first.";

/// The parts of the sound cards and the one input they draw.
pub(crate) struct Drawn {
    parts: SoundParts,
    source: SourceInfoOwned,
    off: Option<&'static str>,
}

/// The card's samples, as the session lists them.
fn source(bench: &Bench) -> SourceInfoOwned {
    let session = bench.api.session();
    let listed = block_on(session.sources().list(&bench.api.cx())).expect("the sources are listed");
    let mut listed = listed.into_inner().into_iter();
    listed
        .find(|info| info.source.role.0.as_str() == ROLE && info.source.path.as_str() == sw_audio_in::read::SAMPLES)
        .expect("the card's samples are an input")
}

/// The details of the card of `bench`, `off` saying why nothing changes now, drawn until the card was read.
pub(crate) fn details(bench: &Bench, off: Option<&'static str>) -> Harness<'static, Drawn> {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let drawn = Drawn {
        parts: SoundParts::new(PanelApi::asking_all_on(&bench.commands, runtime)),
        source: source(bench),
        off,
    };
    let ui = |drawn: &mut Drawn, ui: &mut egui::Ui| {
        drawn.parts.poll(ui.ctx(), &[&drawn.source]);
        let input = Input { source: &drawn.source, info: None, off: drawn.off };
        drawn.parts.question(ui, input);
        drawn.parts.details(ui, input);
    };
    let mut h = bench.settled(NARROW, manual, ui, drawn);
    until_shown(&mut h, "formats taken");
    // the first frames were laid out without the theme: a click would miss
    h.run_steps(2);
    h
}

/// Whether the control named `label` is off.
fn is_off(h: &Harness<'_, Drawn>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn each_row_of_the_details_is_found_by_its_label() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let h = details(&bench, None);
    for row in ROWS {
        assert!(h.query_all_by_label(row).next().is_some(), "the row {row:?} shows");
    }
    assert!(h.query_all_by_label("measured while recording").count() >= 4, "nothing was recorded yet");
    assert!(h.query_by_label("Known as").is_none(), "the panel says it for every input");
}

#[test]
fn a_recording_fills_the_counters() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    bench.act(Act::Format(Some(AT_96K)));
    bench.act(Act::Record);
    bench.until_card("blocks", |read| read.counters.as_ref().is_some_and(|counters| counters.frames.get() > 0));
    let mut h = details(&bench, Some(RECORDS));
    until_shown(&mut h, COUNTERS[0]);
    for counter in COUNTERS {
        assert!(h.query_all_by_label(counter).next().is_some(), "the counter {counter:?} shows");
    }
    for control in ["3 ms", "Other…", "Ask the device again", "Use another device as this input…"] {
        assert!(is_off(&h, control), "{control:?} is off while the card records");
    }
    bench.act(Act::Stop);
}

#[test]
fn the_block_length_chosen_reaches_the_card() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut h = details(&bench, None);
    h.get_by_role_and_label(Role::RadioButton, "3 ms").click();
    until(&mut h, "the shortest block", |_| bench.card().period == Period::Minimum);

    h.get_by_role_and_label(Role::RadioButton, "Other…").click();
    until_shown(&mut h, "Block length, ms");
    type_block(&mut h, "1");
    assert_eq!(bench.card().period, Period::Minimum, "1 ms is under what the device takes, so nothing is asked");

    // the refused text stays in the field until Escape there takes it back
    h.get_by_label("Block length, ms").click();
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    type_block(&mut h, "20");
    let own = Period::Asked { period: Nanos::new(20_000_000) };
    until(&mut h, "the block of 20 ms", |_| bench.card().period == own);
}

/// Types `ms` as an own block length and commits it.
fn type_block(h: &mut Harness<'_, Drawn>, ms: &str) {
    h.get_by_label("Block length, ms").click();
    h.run_steps(2);
    h.get_by_label("Block length, ms").type_text(ms);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(6);
}

#[test]
fn asking_the_device_again_probes_it() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let count = || bench.card().probed.map_or(0, |probed| probed.count.get());
    let before = count();
    let mut h = details(&bench, None);
    until(&mut h, "the button is on", |h| !is_off(h, "Ask the device again"));
    click(&mut h, "Ask the device again");
    until(&mut h, "probed again", |_| count() > before);
}

#[test]
fn another_device_becomes_this_input() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let mut h = details(&bench, None);
    until(&mut h, "the button is on", |h| !is_off(h, "Use another device as this input…"));
    click(&mut h, "Use another device as this input…");
    h.get_by_label_contains("IN 2 · ").click();
    until(&mut h, "bound to the other", |_| bench.card().probe.endpoint.name == "IN 2");
}

#[test]
fn a_card_that_pipewire_holds_shows_it_in_the_details_and_gives_no_line() {
    let mut endpoint = FakeEndpoint::umc202hd();
    endpoint.state.reserved = Some(HolderOwned {
        application: "PipeWire".to_owned(),
        device: "UMC202HD 192k".to_owned(),
        priority: -20,
        process: Some(1966),
        process_name: "wireplumber".to_owned(),
    });
    let bench = Bench::new(endpoint);
    let mut h = details(&bench, None);
    until_shown(&mut h, "PipeWire (wireplumber");
    let drawn = h.state();
    let input = Input { source: &drawn.source, info: None, off: None };
    assert_eq!(drawn.parts.trouble(input), [], "it lets go when a recording asks");
}
