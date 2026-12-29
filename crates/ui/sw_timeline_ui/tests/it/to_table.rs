//! Make a table (DATA-7): a right-click on a selection over a sound offers its samples, a histogram and a spectrum as a table of
//! the project, over the selected span alone.

use crate::comments::drag;
use crate::session::TestSession;
use crate::sound::{RATE, SECONDS, opened_in, person_at_held};
use crate::span::right_click;
use crate::spectrogram::{choose, crackling, on_disk};
use crate::{State, harness_of, settle};
use egui::pos2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_view::status::LaneState;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, EntryKindOwned};
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, TrackId};
use sw_commands::{Commands, Limits, SettledTasks};
use sw_settings::MemoryFull;
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// Against a hang only: a table of a few seconds takes well under a second.
const WAIT: Duration = Duration::from_secs(60);

/// The rows of the table called `name`, once it is made.
fn rows_of(h: &mut Harness<'_, State>, commands: &Commands, name: &str) -> u64 {
    let at = DataRefOwned {
        place: DataPlaceOwned::Project,
        path: DataPathOwned(MaxLen::new(format!("data/{name}")).expect("a short path")),
    };
    let started = Instant::now();
    while commands.captures().store().path_value(&at.path.0).is_none() {
        assert!(started.elapsed() < WAIT, "no {name}: {:?}", h.state().panel.error());
        h.step();
    }
    let served = commands.clone().served();
    let read = futures_lite::future::block_on(served.data().describe(&CallContext::local(), at, None));
    match read.expect("described").info.kind {
        EntryKindOwned::Table { rows, .. } => rows.get(),
        other => panic!("not a table: {other:?}"),
    }
}

/// Selects the middle fifth of the lane of `sound` and opens the menu of the selection.
fn open_selection(h: &mut Harness<'_, State>, sound: TrackId) {
    let lane = h.state().panel.lane_rect(sound).expect("the sound's lane");
    let x = |f: f32| lane.left() + lane.width() * f;
    drag(h, pos2(x(0.4), lane.center().y), pos2(x(0.6), lane.center().y));
    open_menu_again(h, sound);
}

/// Opens the menu of the selection that is there: a drag from its edge would move the edge.
fn open_menu_again(h: &mut Harness<'_, State>, sound: TrackId) {
    let lane = h.state().panel.lane_rect(sound).expect("the sound's lane");
    right_click(h, lane.center());
}

#[test]
fn a_selection_over_a_sound_becomes_tables_of_its_span() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = on_disk(dir.path());
    commands.answer_disk_left(Count::new(u64::MAX));
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    let name = commands.captures().lane_name(sound).expect("the lane has a name");
    open_selection(&mut h, sound);
    choose(&mut h, "Make a table \u{23f5}");
    assert!(h.query_by_label("Events").is_none(), "a sound has no events");
    choose(&mut h, "Samples");
    let rows = rows_of(&mut h, &commands, &format!("{name} samples"));
    assert!(0 < rows && rows < u64::from(RATE * SECONDS), "the span alone: {rows} rows");
    assert_eq!(h.state().panel.error(), None);

    open_menu_again(&mut h, sound);
    choose(&mut h, "Make a table \u{23f5}");
    choose(&mut h, "Histogram");
    assert_eq!(rows_of(&mut h, &commands, &format!("{name} histogram")), 100);
}

/// A session that drops its oldest data keeps no table, and the panel says so.
#[test]
fn a_table_that_the_session_refuses_is_told() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (actors, clock) = person_at_held();
    let tasks = Arc::new(SettledTasks::new());
    let limits = Limits { memory_full: MemoryFull::DropOldest, ..Limits::default() };
    let commands = Commands::within(actors, clock, tasks.clone(), [7; 16], limits).expect("a session");
    let session = TestSession::settled(commands, tasks);
    let sound = opened_in(&session, dir.path(), RATE, &crackling());
    let mut h = harness_of(session, TimelinePanel::default());
    settle(&mut h);
    open_selection(&mut h, sound);
    choose(&mut h, "Make a table \u{23f5}");
    choose(&mut h, "Samples");
    settle(&mut h);
    let state = h.state().panel.lane_state(sound);
    let is_told = matches!(state, Some(LaneState::Failed { reason }) if reason.starts_with("Make a table failed: "));
    assert!(is_told, "the lane says why: {state:?}");
}
