//! A UART's received chunks draw as spans on its `rx` lane (UART-2), labelled by their text; a chunk whose end the
//! device did not measure spans its bytes a character apart on the line the person set.

use crate::record::Bench;
use crate::{HELD_AT_NS, harness, settle};
use egui_kittest::kittest::Queryable as _;
use eventfull_view::Texts;
use std::sync::atomic::Ordering;
use sw_api::Scopewright as _;
use sw_capture::END_ESTIMATED;
use sw_uart::port::{Method, configure_args, port};
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath as _;
use ww_si::Baud;
use ww_uart::{Second, UartConfig};

/// The item id of `uart[]` in the fake's root.
const UART_ITEM: u32 = 7;
/// The text of the chunk whose end the device did not measure.
const ESTIMATED: &[u8] = b"boot: sensors up, link ok, battery 3.91 V, charger idle, 2 cells balanced, log at 0x0800";
/// The text of the chunk whose end the device measured.
const MEASURED: &[u8] = b"ready\r\n";

/// Sets `uart[0]` of pw0 to 1 200 Bd through the session, so each character takes 8.3 ms.
fn slow_line(bench: &Bench) {
    let model = bench.device.api().expect("the fake has a model");
    let uart = port(&model, &[UART_ITEM, 0]).expect("a UART");
    let path = uart.path(Method::Configure).to_vec();
    let config = UartConfig {
        baud_rate: Baud::base(1_200u32),
        ..sw_uart::line::default_config()
    };
    let args = configure_args(&config).expect("the line encodes");
    let served = bench.commands.clone().served();
    let cx = CallContext::local();
    bench.run(async {
        let slot = served.devices(&cx, bench.index).await.expect("pw0 is there");
        slot.call(&cx, &path, args).await.expect("the port takes the line");
    });
}

/// The labels the timeline's decoders give each item of the one track of the run `tape`, with its flags.
fn labelled(bench: &Bench, tape: sw_api_types::RunId) -> Vec<(Vec<String>, u32)> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let (id, track) = snapshot.runs.get(&tape).expect("the tape is written").tracks.iter().next().expect("one track");
    let held = store.read_run(tape).expect("the tape reads");
    let def = held.events.described().track_by_id(*id).expect("the track is described");
    let decoder = bench.commands.item_decoders().for_track(&def.items);
    let items = track.items(None, store.cache()).expect("the track reads").items;
    let label = |payload: &[u8], flags: u32| {
        let mut texts = Texts::default();
        let start = texts.list_start();
        decoder.labels(payload, flags, &mut texts);
        texts.list(texts.list_since(start)).map(str::to_owned).collect::<Vec<_>>()
    };
    items.iter().map(|item| (label(&item.payload, item.flags), item.flags)).collect()
}

#[test]
fn received_chunks_draw_as_spans_labelled_by_their_text() {
    let bench = Bench::new();
    slow_line(&bench);
    let tape = bench.record(&["uart[0].rx"]);
    let uart = &bench.device.uarts()[0];
    bench.send(tape, 1_000_000_000, |_| uart.receive(Second::micro(1_000_000_u32), ESTIMATED));
    bench.send(tape, 3_000_000_000, |_| {
        uart.receive_until(Second::micro(3_000_000_u32), Second::micro(4_800_000_u32), MEASURED);
    });
    let labels = labelled(&bench, tape);
    let ends: Vec<_> = labels
        .iter()
        .map(|(labels, flags)| (labels[0].as_str(), labels[labels.len() - 1].as_str(), *flags))
        .collect();
    let clipped = "boot: sensors up, link ok, battery 3.91 V, charger idle, 2 cells…";
    let expected = [(clipped, "88 B", END_ESTIMATED), ("ready\\r\\n", "7 B", 0)];
    assert_eq!(ends, expected, "the chunk's own decoder labels it");
    let cut = ["ready\\r…", "ready…", "read…", "rea…", "re…", "r…"];
    assert_eq!(labels[1].0[1..7], cut, "its text stays as long as some of it fits");

    let mut h = harness(bench.commands.clone());
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    let (tracks, _) = bench.tracks(tape);
    assert!(h.state().panel.lane_rect(tracks[0]).is_some(), "the rx lane is on screen");
    let head = h.get_by_label("UART bytes").rect();
    let lane = h.state().panel.lane_rect(tracks[0]).expect("on screen");
    assert!(lane.y_range().contains(head.center().y), "TL-320: its head says what the lane holds");
    h.snapshot_options("uart_rx_track", &sw_ui_testkit::snapshot_options());
}

#[test]
fn the_corner_switch_steps_the_lane_heads_to_a_strip_and_back() {
    let bench = Bench::new();
    let tape = bench.record(&["uart[0].rx"]);
    bench.send(tape, 1_000_000_000, |_| bench.device.uarts()[0].receive(Second::micro(1_000_000_u32), MEASURED));
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    let (tracks, _) = bench.tracks(tape);
    let start = |h: &egui_kittest::Harness<'_, crate::State>| h.state().panel.lane_rect(tracks[0]).expect("on screen").left();
    let full = start(&h);
    h.get_by_label("Lane heads: full").click();
    settle(&mut h);
    let names = start(&h);
    h.get_by_label("Lane heads: names").click();
    settle(&mut h);
    let icons = start(&h);
    h.get_by_label("Lane heads: icons").click();
    settle(&mut h);
    assert!(icons < names && names < full, "each step gives the lanes more room: {full}, {names}, {icons}");
    assert_eq!(start(&h), full, "the third click brings the full heads back");
    h.get_by_label("Lane heads: full");
}
