//! The rows of a captured lane bear the names of their channels, each capture its own, the place it triggered on is a line
//! across them, and a person renames a row from the lane's menu (LA-4).

use crate::session::TestSession;
use crate::sound::person_at_held;
use crate::spectrogram::{choose, choose_far, open_menu};
use crate::{State, harness, settle};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_signal_view::{ROW_GAP_PX, WIRE_ROW_MAX_PX};
use std::num::{NonZeroU16, NonZeroU32};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{History as _, Session as _};
use sw_api_types::TrackId;
use sw_capture::eventfull_store::{BankOptions, EventsWriter};
use sw_capture::{Capture, EventsTrack, SeriesTrack, Tick, TickSpan, Ticks, TrackHints};
use sw_items::logic::{LOGIC_MARK_LABEL, LOGIC_MARK_PATH, LogicLineOwned, LogicMarkOwned, LogicTakeOwned, LogicWayOwned, LogicWhatOwned};
use sw_timeline_ui::{ROW_NAME, ROW_NAME_SET, ROW_RENAME, TRIGGER_LABEL};
use sw_track_defs::{BankSignalShape, BankTrack};
use wire_weaver::CallContext;
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
use ww_si::{Count, Hertz, Index, Magnitude, Nanos};
use ww_tape::Element;
use ww_tape::bank::SignalLevels;

/// Samples a second of every capture here.
const RATE: u32 = 1_000;
/// A capture lasts this long, on the session's clock.
const SECOND_NS: i64 = 1_000_000_000;

fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("a short text")
}

fn mark(writer: &mut EventsWriter, (start, end): (i64, i64), what: LogicWhatOwned) {
    let mark = LogicMarkOwned { start: Nanos::new(start), end: Nanos::new(end), what };
    let payload = mark.to_ww_bytes_owned().expect("the mark encodes");
    writer.push(Tick(start), Tick(end), 0, &payload).expect("written");
}

/// How the levels of a capture are stored.
#[derive(Debug, Clone, Copy)]
enum Form {
    Bits,
    Bank,
}

/// The levels of the two channels at the sample `k`.
fn levels_at(k: u32) -> [bool; 2] {
    [k / 250 % 2 == 0, k / 50 % 2 == 1]
}

/// Adds the lane of a capture from `at` to `capture`, as a bank of signals with these `names`.
pub(crate) fn bank(capture: &mut Capture, at: i64, names: [&str; 2]) -> TrackId {
    let wire = |name| BankSignalShape {
        scope: &[],
        name,
        width: NonZeroU16::MIN,
        levels: SignalLevels::Two,
    };
    let shape = BankTrack {
        label: "logic:0-1",
        dimensions: &[("device", "la0")],
        signals: &names.map(wire),
        early: Ticks(1_000_000),
    };
    let from = (Tick(at), BankOptions::default());
    let (lane, mut bank) = capture.add_bank(&shape, from, TrackHints::default()).expect("a track");
    let mut last = [None; 2];
    for k in 0..RATE {
        let tick = Tick(at + i64::from(k) * 1_000_000);
        for ((signal, level), last) in (0..).zip(levels_at(k)).zip(&mut last) {
            if last.replace(level) != Some(level) {
                bank.push_word(signal, tick, u64::from(level)).expect("in order");
            }
        }
    }
    bank.advance(Tick(at + SECOND_NS)).expect("in order");
    lane
}

/// Adds the lane of a capture from `at` to `capture`, as a series of bits.
fn bits(capture: &mut Capture, at: i64) -> TrackId {
    let shape = SeriesTrack {
        label: "logic:0-1",
        dimensions: &[("device", "la0")],
        channels: NonZeroU16::new(2).expect("not 0"),
        element: Element::Bool,
        rate: NonZeroU32::new(RATE).expect("not 0"),
        scale: Magnitude::ONE,
    };
    let (lane, mut series) = capture.add_series(&shape, Tick(at), TrackHints::default()).expect("a track");
    let levels: Vec<bool> = (0..RATE).flat_map(levels_at).collect();
    series.push_samples(&levels).expect("written");
    lane
}

/// Writes a capture of a second from `at` in the form `form`, whose channels have `names`, as an analyzer's is written; it
/// triggered in its middle. The track of its lane.
fn captured(commands: &TestSession, form: Form, (nonce, at): (u64, i64), names: [&str; 2]) -> TrackId {
    let captures = commands.captures();
    let mut capture = captures.begin(nonce).expect("a run");
    let lane = match form {
        Form::Bits => bits(&mut capture, at),
        Form::Bank => bank(&mut capture, at, [""; 2]),
    };
    let shape = EventsTrack {
        label: LOGIC_MARK_LABEL,
        dimensions: &[("analyzer", "logic"), ("device", "la0")],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: LOGIC_MARK_PATH,
        item_wire: sw_items::WIRE,
        spans: true,
    };
    let (marks, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    let line = |(channel, name): (u8, &str)| LogicLineOwned { channel: Index::new(channel), name: text(name) };
    let take = LogicTakeOwned {
        way: LogicWayOwned::Capture {
            samples: Count::new(RATE),
            pre_trigger: Count::new(RATE / 2),
            trigger: text("D0 falls"),
        },
        lines: MaxLen::new((0..).zip(names).map(line).collect()).expect("two lines"),
        rate_asked: Hertz::kilo(1_u32),
        rate: Hertz::kilo(1_u32),
        threshold: None,
        samples: Count::new(u64::from(RATE)),
        ended: None,
    };
    mark(&mut writer, (at, at + SECOND_NS), LogicWhatOwned::Taken(take));
    mark(&mut writer, (at + SECOND_NS / 2, at + SECOND_NS / 2), LogicWhatOwned::Triggered);
    drop(writer);
    let run = capture.id();
    capture.close().expect("closed");
    let span = TickSpan::new(Tick(at), Tick(at + SECOND_NS)).expect("in order");
    captures.show_over(run, &[lane, marks], (captures.clock().key(), span)).expect("shown");
    lane
}

/// A window with the captures of `names`, stored as `form`, one after the other on one lane; the session and the lane's track.
fn window(form: Form, names: &[[&str; 2]]) -> (Harness<'static, State>, TestSession, TrackId) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let lanes: Vec<TrackId> = (1..)
        .zip(names)
        .map(|(nonce, names)| {
            let nth = i64::try_from(nonce).expect("few captures") - 1;
            captured(&commands, form, (nonce, nth * SECOND_NS), *names)
        })
        .collect();
    let lane = lanes[0];
    assert!(lanes.iter().all(|one| *one == lane), "they share the lane");
    let mut h = harness(commands.clone());
    settle(&mut h);
    h.run_steps(3);
    assert_eq!(h.state().panel.error(), None);
    (h, commands, lane)
}

/// The middle of the line of each trigger, in the order of time.
/// The points from the start of the lane of a bank to that of its row `row`. Each row is as high as a wire needs, so the
/// rows end far above the edge of a high lane.
fn row_start(row: u8) -> f32 {
    (WIRE_ROW_MAX_PX + ROW_GAP_PX) as f32 * f32::from(row)
}

fn triggers(h: &Harness<'_, State>) -> Vec<Pos2> {
    let mut lines: Vec<Pos2> = h
        .query_all_by_label_contains(&format!("{TRIGGER_LABEL} at"))
        .map(|node| node.rect().center())
        .collect();
    lines.sort_by(|a, b| a.x.total_cmp(&b.x));
    lines
}

fn rows(h: &Harness<'_, State>, lane: TrackId) -> Vec<String> {
    h.state().panel.row_names(lane)
}

/// Opens the editor of the row whose entry in the menu of `lane` is `entry`, and sets `name` with Enter.
fn rename(h: &mut Harness<'_, State>, (lane, entry): (TrackId, &str), name: &str) {
    open_menu(h, lane);
    choose_far(h, &format!("{ROW_RENAME} ⏵"));
    choose(h, entry);
    h.run_steps(2);
    let field = h.get_by_role_and_label(Role::TextInput, ROW_NAME);
    assert!(field.is_focused(), "the name has the keys");
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.step();
    if name.is_empty() {
        h.key_press(Key::Delete);
    } else {
        h.event(Event::Text(name.to_owned()));
    }
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(6);
    assert!(h.query_by_label(ROW_NAME_SET).is_none(), "set, and the editor is gone");
}

/// The rows of a capture stored as `form` have their names, and the line of its trigger is across them.
fn bears_names(form: Form) -> Harness<'static, State> {
    let (h, _commands, lane) = window(form, &[["CS", ""]]);
    assert_eq!(rows(&h, lane), ["CS", "1"], "the number of a channel without a name");
    let at = triggers(&h);
    assert_eq!(at.len(), 1, "one line for the trigger");
    let body = h.state().panel.lane_rect(lane).expect("the lane is on screen");
    assert!(body.contains(at[0]), "across the rows of the lane: {at:?} in {body:?}");
    h
}

#[test]
fn the_rows_of_a_capture_bear_the_names_of_its_channels() {
    let mut h = bears_names(Form::Bits);
    h.snapshot_options("logic_rows", &sw_ui_testkit::snapshot_options());
    let at = triggers(&h);
    h.hover_at(at[0]);
    h.run_steps(60);
    assert!(h.query_by_label_contains("waited for: D0 falls").is_some(), "the line tells what it is");
}

#[test]
fn the_rows_of_a_bank_bear_the_names_of_its_channels() {
    bears_names(Form::Bank);
}

/// The lane is higher than its rows: what is drawn at a row is not spread over the whole lane.
#[test]
fn the_trigger_and_the_editor_of_a_bank_are_at_its_rows() {
    let (mut h, _commands, lane) = window(Form::Bank, &[["CS", "SCK"]]);
    let body = h.state().panel.lane_rect(lane).expect("the lane is on screen");
    assert!(body.height() > row_start(4), "room below the two rows: {body:?}");
    let line = h.get_by_label_contains(&format!("{TRIGGER_LABEL} at")).rect();
    let end = body.top() + row_start(2);
    assert!(line.bottom() <= end, "the line {line:?} ends with the rows, at {end}");
    open_menu(&mut h, lane);
    choose_far(&mut h, &format!("{ROW_RENAME} ⏵"));
    choose(&mut h, "SCK (channel 1)");
    h.run_steps(2);
    let field = h.get_by_role_and_label(Role::TextInput, ROW_NAME).rect();
    let row = body.top() + row_start(1);
    assert!((row..row + row_start(1)).contains(&field.top()), "the editor {field:?} opens at its row, at {row}");
}

/// A window with the bank of a file, whose signals have `names` and which no analyzer captured; the bank's track.
fn imported(names: [&str; 2]) -> (Harness<'static, State>, TrackId) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let captures = commands.captures();
    let mut capture = captures.begin(1).expect("a run");
    let lane = bank(&mut capture, 0, names);
    let run = capture.id();
    capture.close().expect("closed");
    let span = TickSpan::new(Tick(0), Tick(SECOND_NS)).expect("in order");
    captures.show_over(run, &[lane], (captures.clock().key(), span)).expect("shown");
    let mut h = harness(commands);
    settle(&mut h);
    h.run_steps(3);
    assert_eq!(h.state().panel.error(), None);
    (h, lane)
}

/// A file that was read has the names in the bank itself, also where no mark says them.
#[test]
fn the_rows_of_an_imported_bank_bear_the_names_of_its_signals() {
    let (mut h, lane) = imported(["CLK", ""]);
    assert_eq!(rows(&h, lane), ["CLK", "[1]"]);
    rename(&mut h, (lane, "CLK (channel 0)"), "clock");
    assert_eq!(rows(&h, lane), ["clock", "[1]"]);
}

/// With the pointer on the row `row` of the bank of a file, the key of the edge before goes to `edges`, in ms.
fn goes_back(row: u8, edges: [i64; 2]) {
    let (mut h, lane) = imported(["CLK", "D"]);
    let body = h.state().panel.lane_rect(lane).expect("the lane is on screen");
    // in the middle of the row, at three quarters of the time
    let middle = row_start(row) + WIRE_ROW_MAX_PX as f32 / 2.0;
    let at = Pos2::new(body.left() + body.width() * 0.75, body.top() + middle);
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
    let cursor = |h: &Harness<'_, State>| h.state().panel.cursor().expect("a click sets the cursor").0;
    assert!(cursor(&h) >= SECOND_NS, "behind the last edge");
    for edge in edges {
        h.key_press(Key::OpenBracket);
        h.run_steps(60);
        assert_eq!(cursor(&h), edge * 1_000_000, "the edge before in row {row}");
    }
}

/// The first channel changes at each quarter of the second, the other one every 50 ms.
#[test]
fn the_keys_go_from_edge_to_edge_of_a_row_of_an_imported_bank() {
    goes_back(0, [750, 500]);
    goes_back(1, [950, 900]);
}

fn names_under_the_pointer(form: Form) {
    let (mut h, _commands, lane) = window(form, &[["CS", "SCK"], ["TX", "RX"]]);
    assert_eq!(rows(&h, lane), ["TX", "RX"], "the last one, with the pointer on none");
    let at = triggers(&h);
    assert_eq!(at.len(), 2, "a line for each trigger");
    for (at, names) in at.into_iter().zip([["CS", "SCK"], ["TX", "RX"]]) {
        h.hover_at(at);
        h.run_steps(3);
        assert_eq!(rows(&h, lane), names, "the capture under the pointer");
    }
}

#[test]
fn captures_on_one_lane_each_name_the_rows_under_the_pointer() {
    names_under_the_pointer(Form::Bits);
}

#[test]
fn banks_of_captures_share_a_lane_and_each_names_its_rows() {
    names_under_the_pointer(Form::Bank);
}

fn renamed_and_undone(form: Form) {
    let (mut h, commands, lane) = window(form, &[["CS", "SCK"]]);
    rename(&mut h, (lane, "SCK (channel 1)"), "flash clock");
    assert_eq!(rows(&h, lane), ["CS", "flash clock"]);
    let served = commands.clone().served();
    futures_lite::future::block_on(served.session().history().undo(&CallContext::local())).expect("one step");
    h.run_steps(3);
    assert_eq!(rows(&h, lane), ["CS", "SCK"], "undone");

    rename(&mut h, (lane, "SCK (channel 1)"), "clock");
    rename(&mut h, (lane, "clock (channel 1)"), "");
    assert_eq!(rows(&h, lane), ["CS", "SCK"], "an empty name gives the capture's back");
}

#[test]
fn a_row_is_renamed_from_the_menu_and_an_undo_takes_it_back() {
    renamed_and_undone(Form::Bits);
}

#[test]
fn a_row_of_a_bank_is_renamed_from_the_menu_and_an_undo_takes_it_back() {
    renamed_and_undone(Form::Bank);
}
