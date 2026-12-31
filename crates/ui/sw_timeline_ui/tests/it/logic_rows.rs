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
use std::num::{NonZeroU16, NonZeroU32};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{History as _, Session as _};
use sw_api_types::TrackId;
use sw_capture::eventfull_store::EventsWriter;
use sw_capture::{EventsTrack, SeriesTrack, Tick, TickSpan, TrackHints};
use sw_items::logic::{LOGIC_MARK_LABEL, LOGIC_MARK_PATH, LogicLineOwned, LogicMarkOwned, LogicTakeOwned, LogicWayOwned, LogicWhatOwned};
use sw_timeline_ui::{ROW_NAME, ROW_NAME_SET, ROW_RENAME, TRIGGER_LABEL};
use wire_weaver::CallContext;
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
use ww_si::{Count, Hertz, Index, Magnitude, Nanos};
use ww_tape::Element;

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

/// Writes a capture of a second from `at`, whose channels have `names`, as an analyzer's is written; it triggered in its
/// middle. The track of its lane.
fn captured(commands: &TestSession, (nonce, at): (u64, i64), names: [&str; 2]) -> TrackId {
    let captures = commands.captures();
    let mut capture = captures.begin(nonce).expect("a run");
    let shape = SeriesTrack {
        label: "logic:0-1",
        dimensions: &[("device", "la0")],
        channels: NonZeroU16::new(2).expect("not 0"),
        element: Element::Bool,
        rate: NonZeroU32::new(RATE).expect("not 0"),
        scale: Magnitude::ONE,
    };
    let (lane, mut series) = capture.add_series(&shape, Tick(at), TrackHints::default()).expect("a track");
    let levels: Vec<bool> = (0..RATE).flat_map(|k| [k / 250 % 2 == 0, k / 50 % 2 == 1]).collect();
    series.push_samples(&levels).expect("written");
    drop(series);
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

/// A window with the captures of `names` one after the other on one lane; the session and the lane's track.
fn window(names: &[[&str; 2]]) -> (Harness<'static, State>, TestSession, TrackId) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let lanes: Vec<TrackId> = (1..)
        .zip(names)
        .map(|(nonce, names)| {
            let nth = i64::try_from(nonce).expect("few captures") - 1;
            captured(&commands, (nonce, nth * SECOND_NS), *names)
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

#[test]
fn the_rows_of_a_capture_bear_the_names_of_its_channels() {
    let (mut h, _commands, lane) = window(&[["CS", ""]]);
    assert_eq!(rows(&h, lane), ["CS", "1"], "the number of a channel without a name");
    let at = triggers(&h);
    assert_eq!(at.len(), 1, "one line for the trigger");
    let body = h.state().panel.lane_rect(lane).expect("the lane is on screen");
    assert!(body.contains(at[0]), "across the rows of the lane: {at:?} in {body:?}");
    h.snapshot_options("logic_rows", &sw_ui_testkit::snapshot_options());

    h.hover_at(at[0]);
    h.run_steps(60);
    assert!(h.query_by_label_contains("waited for: D0 falls").is_some(), "the line tells what it is");
}

#[test]
fn captures_on_one_lane_each_name_the_rows_under_the_pointer() {
    let (mut h, _commands, lane) = window(&[["CS", "SCK"], ["TX", "RX"]]);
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
fn a_row_is_renamed_from_the_menu_and_an_undo_takes_it_back() {
    let (mut h, commands, lane) = window(&[["CS", "SCK"]]);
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
