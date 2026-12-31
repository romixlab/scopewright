//! The Decoders panel in a session with one dongle and one decoder, which refuses every item it is fed.

use egui::{Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use portwright_api::{PdEventOwned, PdPort, PdRecordOwned};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, NotAnItem, Output, Port, no_params};
use sw_decode_ui::DecodersWidget;
use sw_panel_testkit::{Bench, Opened, ROLE, shows, snapshot_options, texts, until};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Second};

const SIZE: Vec2 = vec2(460.0, 420.0);

/// The controls of the decoder, by their labels.
const SOURCE: &str = "Source of records for Refuser";
const ATTACH: &str = "Attach Refuser";

/// The frames a list takes to scroll to an entry.
const SCROLL_STEPS: usize = 30;

struct Refuser;

impl Decoder for Refuser {
    fn feed(&mut self, _input: Input<'_>, _out: &mut dyn Output) -> Result<(), NotAnItem> {
        Err(NotAnItem)
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}
}

fn make(_params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
    Ok(Box::new(Refuser))
}

static INPUTS: [Port; 1] = [Port::linked("records", ItemType::linked("portwright_api", "PdRecord"))];
static OUTPUTS: [Port; 1] = [Port::linked("nothing", ItemType::of(&sw_items::ITEMS, "Text"))];

static REFUSER: DecoderKind =
    DecoderKind::linked(About::linked(("refuser", "Refuser"), "Reads no item.", (&INPUTS, &OUTPUTS)), no_params, make);
sw_panels::inventory::submit!(sw_decode::Linked(&REFUSER));

fn opened(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.show(Box::new(DecodersWidget::default()), SIZE);
    until(&mut h, "the decoder", |h| shows(h, ATTACH));
    h
}

fn is_disabled(h: &Harness<'_, Opened>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// Picks the dongle's PD records as the decoder's source: they stand past the end of what the open list shows.
fn choose(h: &mut Harness<'_, Opened>) {
    let records = format!("{ROLE} pd_log");
    h.get_by_label(SOURCE).click();
    until(h, "the sources", |h| h.query_by_label(&records).is_some());
    h.get_by_label(&records).scroll_to_me();
    h.run_steps(SCROLL_STEPS);
    h.get_by_label(&records).click();
    until(h, "a source chosen", |h| !is_disabled(h, ATTACH));
}

/// Chooses the decoder's source and attaches it.
fn attach(h: &mut Harness<'_, Opened>) {
    choose(h);
    h.get_by_label(ATTACH).click();
    until(h, "the decoder attached", |h| shows(h, "is attached as decoder-"));
}

/// Records the dongle's PD records, of which one comes; the mock sends it to a stream opened after it was fed.
fn record(bench: &Bench) {
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new(ROLE.to_owned()).expect("a short role")),
        path: MaxLen::new("pd_log".to_owned()).expect("a short path"),
    };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one source")),
        onto: RecordOntoOwned::Gathering,
    };
    let served = bench.commands.clone().served();
    let switched = PdRecordOwned {
        time: Second::milli(1_u32),
        port: PdPort::Plug,
        event: PdEventOwned::Vbus { on: true },
    };
    bench.mock.feed("pd_log", None, &switched);
    futures_lite::future::block_on(served.capture().record(&CallContext::local(), spec)).expect("it records");
}

#[test]
fn it_opens_in_a_session() {
    let bench = Bench::start();
    let mut h = opened(&bench);
    assert!(shows(&h, "Reads no item."), "{:?}", texts(&h));
    h.snapshot_options("decoders", &snapshot_options());
}

#[test]
fn a_decoder_without_its_source_cannot_be_attached() {
    let bench = Bench::start();
    let h = opened(&bench);
    assert!(is_disabled(&h, ATTACH), "no source is chosen");
}

#[test]
fn a_decoder_attached_waits_for_a_recording_until_it_is_detached() {
    let bench = Bench::start();
    let mut h = opened(&bench);
    attach(&mut h);
    until(&mut h, "the attachment", |h| shows(h, "waits for its sources"));

    let detach = texts(&h)
        .into_iter()
        .find(|text| text.starts_with("Detach decoder-"))
        .expect("the button that detaches it");
    h.get_by_label(&detach).click();
    until(&mut h, "the end of it", |h| shows(h, "is detached") && !shows(h, &detach));
    assert!(shows(&h, "None yet"), "{:?}", texts(&h));
}

#[test]
fn items_a_decoder_cannot_read_are_counted_while_it_follows() {
    let bench = Bench::start();
    let mut h = opened(&bench);
    record(&bench);
    attach(&mut h);
    until(&mut h, "the count of what was not read", |h| shows(h, "following live, 1 item not read"));
}

#[test]
fn an_output_of_other_items_is_offered_but_cannot_be_chosen() {
    let bench = Bench::start();
    let mut h = opened(&bench);
    attach(&mut h);
    until(&mut h, "the attachment", |h| shows(h, "waits for its sources"));
    h.get_by_label(SOURCE).click();
    let output = |h: &Harness<'_, Opened>| texts(h).into_iter().find(|text| text.starts_with("decoder-") && text.ends_with(" nothing"));
    until(&mut h, "the output of the decoder", |h| output(h).is_some());
    let output = output(&h).expect("it is there");
    assert!(is_disabled(&h, &output), "the decoder reads no text");
}

#[test]
fn a_source_taken_away_can_no_longer_be_attached() {
    let bench = Bench::start();
    let mut h = opened(&bench);
    choose(&mut h);
    bench.unplug();
    until(&mut h, "the source gone", |h| is_disabled(h, ATTACH));
}

#[test]
fn without_a_source_the_panel_says_why_none_can_be_chosen() {
    let bench = Bench::start();
    bench.unplug();
    let mut h = opened(&bench);
    h.get_by_label(SOURCE).click();
    until(&mut h, "the reason", |h| shows(h, "No sources: connect a device"));
}
