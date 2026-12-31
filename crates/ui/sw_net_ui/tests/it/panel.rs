//! The panel under a person's hands: scrolling on, the keyboard, names completed, fields and their bytes.

use crate::{capture, opened};
use egui::accesskit::Toggled;
use egui::{Key, OutputCommand, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_net_ui::PACKETS_VIEW;
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, texts, until, until_some};

/// Packets of the long capture: five pages.
const LONG: u32 = 1_000;

/// The panel on a capture of datagrams to `ports`, once its first packets show.
pub(crate) fn panel(bench: &Bench, ports: impl Iterator<Item = u8>) -> Harness<'static, Opened> {
    // no worker lies beside a test
    bench.commands.use_importer(sw_data::import::Importer::in_place());
    let source = WidgetSourceOwned::Track(opened(bench, &capture(ports)));
    let kind = sw_panels::widget_kind(PACKETS_VIEW).expect("the kind is linked");
    let mut h = bench.show((kind.spawn)(Some(&source)), vec2(1_200.0, 800.0));
    until(&mut h, "the packets", |h| shows(h, "Packet 1"));
    h
}

/// Writes `text` into the empty field of the filter.
pub(crate) fn write(h: &mut Harness<'_, Opened>, text: &str) {
    let field = h.get_by_label("Packet filter");
    field.click();
    field.type_text(text);
}

#[test]
fn the_list_reads_on_to_the_last_packet_and_lays_out_the_rows_in_sight() {
    let bench = Bench::start();
    let mut h = panel(&bench, (0..LONG).map(|_| 53));
    let laid_out = texts(&h).iter().filter(|line| line.starts_with("Packet ")).count();
    assert!(laid_out < 100, "{laid_out} rows");

    h.get_by_label("1").click();
    until_some(&mut h, "every page", |h| {
        h.key_press(Key::End);
        shows(h, "1000 of 1000 packets pass.").then_some(())
    });
    h.key_press(Key::End);
    until(&mut h, "the last packet", |h| shows(h, "Packet 1000"));
    until(&mut h, "its fields", |h| shows(h, "Number: 1000"));
}

/// The session begins now, long after the packets came; what the list says of their times does not depend on it.
#[test]
fn the_times_count_from_the_first_packet_of_the_capture_under_a_filter_too() {
    let bench = Bench::start();
    let mut h = panel(&bench, [53, 80].into_iter());
    let is_there = |h: &Harness<'_, Opened>, text: &str| texts(h).iter().any(|line| line == text);
    assert!(is_there(&h, "0.000000") && is_there(&h, "0.000001"), "{:?}", texts(&h));
    write(&mut h, "udp.port == 80");
    h.key_press(Key::Enter);
    until(&mut h, "the one that passes", |h| shows(h, "1 of 2 packets pass."));
    assert!(is_there(&h, "0.000001") && !is_there(&h, "0.000000"), "{:?}", texts(&h));
    h.get_by_label("Packet 2").hover();
    until(&mut h, "its date", |h| shows(h, "2026-12-17 13:25:00.000001000 UTC"));
}

#[test]
fn an_arrow_key_selects_the_next_packet() {
    let bench = Bench::start();
    let mut h = panel(&bench, [53, 80].into_iter());
    h.get_by_label("1").click();
    until(&mut h, "the first packet", |h| shows(h, "Destination port: 53"));
    h.key_press(Key::ArrowDown);
    until(&mut h, "the second packet", |h| shows(h, "Destination port: 80"));
}

#[test]
fn a_filter_entered_after_another_is_the_one_that_shows() {
    let bench = Bench::start();
    let mut h = panel(&bench, [53, 80].into_iter());
    write(&mut h, "udp.port == 53");
    h.key_press(Key::Enter);
    h.step();
    let field = h.get_by_label("Packet filter");
    field.click();
    for _ in 0.."53".len() {
        h.key_press(Key::Backspace);
    }
    h.get_by_label("Packet filter").type_text("80");
    h.key_press(Key::Enter);
    until(&mut h, "the one that passes", |h| {
        shows(h, "1 of 2 packets pass.") && shows(h, "5000 > 80, 4 B") && !shows(h, "5000 > 53, 4 B")
    });
    for _ in 0..20 {
        h.step();
        assert!(!shows(&h, "5000 > 53, 4 B"), "no late answer for the first filter");
    }
}

#[test]
fn a_name_begun_is_completed_by_tab_and_enter_applies_the_filter() {
    let bench = Bench::start();
    let mut h = panel(&bench, [53, 80].into_iter());
    write(&mut h, "udp.dst");
    until(&mut h, "the name offered", |h| texts(h).iter().any(|line| line == "udp.dstport"));
    h.key_press(Key::Tab);
    until(&mut h, "the name written", |h| shows(h, "Packet filter: udp.dstport"));
    h.get_by_label("Packet filter").type_text(" == 80");
    h.key_press(Key::Enter);
    until(&mut h, "the one that passes", |h| shows(h, "5000 > 80, 4 B") && !shows(h, "5000 > 53, 4 B"));
}

#[test]
fn a_field_is_copied_as_a_filter() {
    let bench = Bench::start();
    let mut h = panel(&bench, [53, 80].into_iter());
    h.get_by_label("2").click();
    until(&mut h, "the packet", |h| shows(h, "Destination port: 80"));
    h.get_by_label("Destination port: 80").scroll_to_me();
    h.run_steps(20);
    h.get_by_label("Destination port: 80").click_secondary();
    until(&mut h, "the menu", |h| shows(h, "Copy udp.dstport == 80") && shows(h, "Copy udp.port == 80"));
    h.get_by_label("Copy udp.port == 80").click();
    let copied = until_some(&mut h, "the text copied", |h| {
        h.output().platform_output.commands.iter().find_map(|command| match command {
            OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
    });
    assert_eq!(copied, "udp.port == 80");
}

/// The bytes from 32 on are the end of the IP header, the UDP header at 34 and the data at 42. The middle of the line is in the
/// byte 41, the second of the checksum of UDP, which is the last checksum of the tree.
#[test]
fn a_click_on_a_byte_selects_its_field() {
    let bench = Bench::start();
    let mut h = panel(&bench, [53, 80].into_iter());
    h.get_by_label("2").click();
    until(&mut h, "the bytes", |h| shows(h, "0020  "));
    h.get_by_label_contains("0020  ").click();
    h.run_steps(4);
    let sums: Vec<_> = h.query_all_by_label_contains("Checksum:").map(|row| row.accesskit_node().toggled()).collect();
    assert_eq!(sums.last(), Some(&Some(Toggled::True)), "{sums:?}");
    h.run_steps(20);
    h.snapshot_options("packets_byte_selected", &snapshot_options());
}

#[test]
fn what_is_wrong_in_a_filter_is_marked_and_said() {
    let bench = Bench::start();
    let mut h = panel(&bench, [53, 80].into_iter());
    write(&mut h, "udp.prot == 1");
    until(&mut h, "what is wrong", |h| shows(h, "no field is called udp.prot"));
    h.run_steps(4);
    h.snapshot_options("packets_filter_wrong", &snapshot_options());
}
