//! An events lane's menu offers Analyse ▸ Table and Histogram: each opens a widget of the layout bound to the track
//! (TL-18, TL-19). The widget shares the timeline's view context: a click on a row selects its event, the row under the
//! pointer is the hovered event, and a drag across the histogram's bars highlights their events. On a bursts lane and
//! on a UART's decoded `rx` lane alike.

use crate::bursts::with_bursts;
use crate::record::Bench;
use crate::spectrogram::{choose_far, open_menu};
use crate::{HELD_AT_NS, Side, State, harness, settle};
use egui::{Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use eventfull_view::Shared;
use eventfull_view::table::Column;
use std::sync::atomic::Ordering;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api::sw_layouts_api::Layouts as _;
use sw_api_types::{RunId, TrackId, TrackRef};
use sw_capture_api::Capture as _;
use sw_commands::Commands;
use sw_timeline_ui::{EVENT_HISTOGRAM, EVENT_TABLE, EventTableWidget, HistogramWidget};
use wire_weaver::CallContext;
use ww_si::Second;

/// Against a hang only: the command that opens a widget is polled each frame and answers within a few.
const FRAMES_MAX: usize = 64;

/// Opens `entry` of the Analyse menu of the lane of `track`, waits until the layout holds a widget of `kind` bound to
/// it, and checks that kind spawns the widget titled `title`.
fn opened(h: &mut Harness<'_, State>, commands: &Commands, (track, entry): (TrackRef, &str), (kind, title): (&str, &str)) {
    let path = [entry];
    opened_from(h, commands, (track.track, &path), (kind, title), &WidgetSourceOwned::Track(track));
}

/// Opens the entry at the end of `path` in the menu of the lane of `track`, waits until the layout holds a widget of
/// `kind` bound to `source`, and checks that kind spawns the widget titled `title`.
pub(crate) fn opened_from(
    h: &mut Harness<'_, State>,
    commands: &Commands,
    (track, path): (TrackId, &[&str]),
    (kind, title): (&str, &str),
    source: &WidgetSourceOwned,
) {
    commands.set_widget_kinds(sw_panels::widget_kinds().map(|known| known.kind.to_owned()));
    open_menu(h, track);
    for entry in path {
        choose_far(h, entry);
    }
    widget_opened(h, commands, (kind, title), source);
}

/// Steps until the layout holds a widget of `kind` bound to `source`, and checks that kind spawns the widget titled
/// `title`.
pub(crate) fn widget_opened(h: &mut Harness<'_, State>, commands: &Commands, (kind, title): (&str, &str), source: &WidgetSourceOwned) {
    let served = commands.clone().served();
    for _ in 0..FRAMES_MAX {
        h.step();
        let widgets = futures_lite::future::block_on(served.layouts().widgets(&CallContext::local())).expect("listed");
        if let Some(widget) = widgets.iter().find(|widget| widget.kind.as_str() == kind) {
            assert_eq!(widget.source.as_ref(), Some(source), "bound to what the lane's menu named");
            let known = sw_panels::widget_kind(kind).expect("a kind the app has");
            assert_eq!((known.spawn)(widget.source.as_ref()).base_title(), title);
            return;
        }
    }
    panic!("no {kind} was opened: {:?}", h.state().panel.error());
}

/// Puts `side` beside the timeline and steps until it read every event.
pub(crate) fn beside(h: &mut Harness<'_, State>, mut side: Side) {
    side.widget().init(&h.state().cx);
    h.state_mut().side = Some(side);
    for _ in 0..FRAMES_MAX {
        h.step();
        let whole = match &h.state().side {
            Some(Side::Table(table)) => table.whole(),
            Some(Side::Histogram(histogram)) => histogram.whole(),
            Some(Side::Timeline(timeline)) => timeline.settled(),
            Some(Side::Xy(xy)) => xy.path().is_some(),
            Some(Side::Spectrum(spectrum)) => !spectrum.computing(),
            Some(Side::DemoXy(xy)) => xy.points().is_some(),
            None => false,
        };
        if whole && h.state().panel.settled() {
            h.run_steps(2);
            return;
        }
    }
    panic!("the widget did not read its track");
}

fn table<'h>(h: &'h Harness<'_, State>) -> &'h EventTableWidget {
    match &h.state().side {
        Some(Side::Table(table)) => table,
        _ => panic!("a table beside the timeline"),
    }
}

fn histogram<'h>(h: &'h Harness<'_, State>) -> &'h HistogramWidget {
    match &h.state().side {
        Some(Side::Histogram(histogram)) => histogram,
        _ => panic!("a histogram beside the timeline"),
    }
}

/// What the views of the window share now.
pub(crate) fn shared(h: &Harness<'_, State>, commands: &Commands) -> Shared {
    sw_timeline_ui::view_context(&h.ctx, commands.captures().clock().key()).get().1
}

/// The middle of the cell that shows row `r`'s start.
fn row_at(h: &Harness<'_, State>, r: usize) -> Pos2 {
    let mut start = String::new();
    table(h).table().expect("a table").cell(r, Column::Start, &mut start);
    h.get_by_label(&start).rect().center()
}

/// A click of the primary button at `at`.
pub(crate) fn click(h: &mut Harness<'_, State>, at: Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(2);
}

/// Checks the table of `track`: `rows` rows with field `field`, a click on the second selects its event, and the
/// row under the pointer is the event hovered.
fn table_links(h: &mut Harness<'_, State>, commands: &Commands, track: TrackRef, (rows, field): (usize, &str)) {
    assert_eq!(table(h).error(), None);
    let shown = table(h).table().expect("a table");
    assert_eq!((shown.len(), shown.events()), (rows, rows as u64), "a row per event");
    assert!(shown.field(field).is_some(), "the decoder's field {field}");
    let second = shown.row(1).expect("a second row").item;
    assert_eq!((second.run, second.track), (track.run, track.track));

    click(h, row_at(h, 1));
    assert_eq!(shared(h, commands).selection.items().first(), Some(&second), "the row's event selected");
    let third = table(h).table().and_then(|t| t.row(2)).expect("a third row").item;
    h.event(egui::Event::PointerMoved(row_at(h, 2)));
    h.run_steps(2);
    assert_eq!(shared(h, commands).hover.map(|hover| hover.item), Some(third), "the row under the pointer");
}

#[test]
fn analyse_table_lists_the_bursts_a_row_each_and_shares_the_selection_and_hover() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, _, bursts) = with_bursts(dir.path());
    opened(&mut h, &commands, (bursts.output, "Table"), (EVENT_TABLE, "Event table"));
    beside(&mut h, Side::Table(Box::new(EventTableWidget::on(bursts.output))));
    table_links(&mut h, &commands, bursts.output, (4, "peak"));
    h.snapshot_options("table_of_bursts", &sw_ui_testkit::snapshot_options());
}

/// What the column `name` of the table shown measures, as its head tells it.
fn about(h: &Harness<'_, State>, name: &str) -> String {
    let shown = table(h).table().expect("a table");
    let head = shown.columns().filter_map(|c| shown.head(c)).find(|head| head.name == name).expect("the column");
    head.about.to_owned()
}

#[test]
fn a_column_head_of_the_bursts_table_says_what_it_measures_under_the_pointer() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, _, bursts) = with_bursts(dir.path());
    opened(&mut h, &commands, (bursts.output, "Table"), (EVENT_TABLE, "Event table"));
    beside(&mut h, Side::Table(Box::new(EventTableWidget::on(bursts.output))));
    for name in ["start", "duration", "gap", "peak", "rise", "energy", "centroid", "ratio", "cut"] {
        assert!(!about(&h, name).is_empty(), "{name} has no description");
    }
    let energy = about(&h, "energy");
    assert!(h.query_by_label(&energy).is_none(), "hidden until the pointer rests on the head");
    let at = h.get_by_label("energy").rect().center();
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(90);
    assert!(h.query_by_label(&energy).is_some(), "the description under the pointer");
}

#[test]
fn analyse_table_lists_the_decoded_chunks_of_a_uart_with_their_text() {
    let (bench, rx) = uart_lines();
    let mut h = harness(bench.commands.clone());
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    settle(&mut h);
    opened(&mut h, &bench.commands, (rx, "Table"), (EVENT_TABLE, "Event table"));
    beside(&mut h, Side::Table(Box::new(EventTableWidget::on(rx))));
    table_links(&mut h, &bench.commands, rx, (3, "text"));
    h.snapshot_options("table_of_uart", &sw_ui_testkit::snapshot_options());
}

/// Drags across the histogram's bars from left to right, a frame a step.
fn drag_across(h: &mut Harness<'_, State>) {
    let plot = histogram(h).plot_rect().expect("the bars were drawn");
    let (from, to) = (pos2(plot.left() + 2.0, plot.center().y), pos2(plot.right() - 2.0, plot.center().y));
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    for step in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, step as f32 / 8.0)));
        h.step();
    }
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(2);
}

/// Checks the histogram of `track`: it offers `choices`, counts the first of them over `values` events, turns to
/// log-log on a tick, and a drag across every bar highlights the events on the timeline.
fn histogram_links(h: &mut Harness<'_, State>, commands: &Commands, track: TrackRef, (choices, values): (&[&str], usize)) {
    assert_eq!(histogram(h).error(), None);
    assert_eq!(histogram(h).choices(), choices);
    assert_eq!(histogram(h).counted(), choices.first().copied());
    assert_eq!(histogram(h).values(), values);
    h.get_by_label("Log-log").click();
    h.run_steps(2);
    assert!(histogram(h).is_log_log(), "log bins and heights");
    drag_across(h);
    let highlight = shared(h, commands).highlight.expect("the bars' events highlighted");
    assert_eq!((highlight.run, highlight.track), (track.run, track.track));
    assert!(!highlight.ordinals().is_empty(), "{highlight:?}");
}

#[test]
fn analyse_histogram_counts_a_quantity_of_the_bursts_and_highlights_a_range_of_bars() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, _, bursts) = with_bursts(dir.path());
    opened(&mut h, &commands, (bursts.output, "Histogram"), (EVENT_HISTOGRAM, "Histogram"));
    beside(&mut h, Side::Histogram(Box::new(HistogramWidget::on(bursts.output))));
    let choices = ["peak", "rise", "energy", "centroid", "ratio", "duration", "gap"];
    histogram_links(&mut h, &commands, bursts.output, (&choices, 4));
    h.snapshot_options("histogram_of_bursts", &sw_ui_testkit::snapshot_options());
}

#[test]
fn analyse_histogram_counts_the_lengths_of_a_uarts_chunks() {
    let (bench, rx) = uart_lines();
    let mut h = harness(bench.commands.clone());
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    settle(&mut h);
    opened(&mut h, &bench.commands, (rx, "Histogram"), (EVENT_HISTOGRAM, "Histogram"));
    beside(&mut h, Side::Histogram(Box::new(HistogramWidget::on(rx))));
    histogram_links(&mut h, &bench.commands, rx, (&["bytes", "duration", "gap"], 3));
    h.snapshot_options("histogram_of_uart", &sw_ui_testkit::snapshot_options());
}

/// A recording of a UART's `rx` that received three lines, at 1 s, 1.2 s and 3 s, then stopped; its `rx` track.
fn uart_lines() -> (Bench, TrackRef) {
    let (bench, rx) = uart_recording();
    stop(&bench);
    (bench, rx)
}

/// A recording of a UART's `rx` that received three lines, at 1 s, 1.2 s and 3 s, and goes on; its `rx` track.
pub(crate) fn uart_recording() -> (Bench, TrackRef) {
    let bench = Bench::new();
    let tape = bench.record(&["uart[0].rx"]);
    for (nth, at) in [1_000_000, 1_200_000, 3_000_000].into_iter().enumerate() {
        receive(&bench, tape, (nth, at));
    }
    let (tracks, _) = bench.tracks(tape);
    let rx: TrackId = *tracks.first().expect("the rx track");
    (bench, TrackRef { run: tape, track: rx })
}

/// The UART receives line `nth` at `at` µs of session time, recorded on `tape`.
pub(crate) fn receive(bench: &Bench, tape: RunId, (nth, at): (usize, u32)) {
    let text = format!("line {nth}\r\n");
    bench.send(tape, i64::from(at) * 1_000, |pw0| pw0.uarts()[0].receive(Second::micro(at), text.as_bytes()));
}

/// Stops the recording of `bench`.
pub(crate) fn stop(bench: &Bench) {
    let served = bench.commands.clone().served();
    bench
        .run(async { served.capture().stop(&CallContext::local(), None).await })
        .expect("a recording runs");
}
