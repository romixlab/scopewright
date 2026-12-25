//! A project's close takes its tiles with it (PLAT-73): those of the other projects stay.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RunId, TrackId, TrackRef};
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_timeline_ui::EventTableWidget;
use wire_weaver::CallContext;

use crate::analysis::bursts;
use crate::keep::until;
use crate::project_layout::{on_files, open_table, saved_with_a_table, tables, tables_held, timelines};
use crate::tabs::{at, current, focused};
use crate::ui::{Settled, app_on};

/// How many tiles show the devices, over the desks of all projects.
fn device_lists(h: &Harness<'static, Settled>) -> usize {
    h.state().app().shell().widgets().filter(|widget| sw_devices_ui::is_devices(*widget)).count()
}

#[test]
fn a_closed_project_s_tiles_close_and_the_others_stay() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("tables.wwt");
    saved_with_a_table(root.path(), &file);
    let session = on_files(root.path());
    let scratch = tempfile::tempdir().expect("a folder for the other project's clip");
    let output = bursts(&session, scratch.path());
    let mut h = app_on(session.clone());
    open_table(&session, output);
    h.state_mut().app_mut().shell_mut().open_widget(Box::new(sw_devices_ui::DevicesWidget::default()));
    let untitled = current(&session);
    until(&mut h, "the untitled project's table", |h| tables(h) == [untitled.to_string()]);
    let before = (timelines(&h), device_lists(&h));
    let area = session.served().session();
    block_on(area.open(&CallContext::local(), at(&file))).expect("opened");
    until(&mut h, "a table of each", |h| tables(h).len() == 2);

    block_on(area.project().close(&CallContext::local())).expect("saved, nothing to ask");
    until(&mut h, "the other project in front", |h| focused(h, sw_commands::UNTITLED));
    h.run_steps(4);
    assert_eq!(tables_held(&h), 1, "the closed project's table went");
    assert_eq!(tables(&h), [untitled.to_string()], "the other project's stays");
    assert_eq!((timelines(&h), device_lists(&h)), before, "so do its timeline and its device list");
}

#[test]
fn the_only_project_s_tiles_close_with_it() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("tables.wwt");
    saved_with_a_table(root.path(), &file);
    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    let area = session.served().session();
    let opened = block_on(area.open(&CallContext::local(), at(&file))).expect("opened");
    until(&mut h, "the project's table", |h| tables(h) == [opened.to_string()]);

    block_on(area.project().close(&CallContext::local())).expect("saved, nothing to ask");
    until(&mut h, "an untitled project in its place", |h| focused(h, sw_commands::UNTITLED));
    h.run_steps(4);
    assert_eq!(current(&session), opened, "the session goes on");
    assert_eq!(tables_held(&h), 0, "the closed project's table went");
    assert_eq!(timelines(&h), 1, "the timeline stays");
}

#[test]
fn a_tile_of_a_project_not_open_says_so() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    let elsewhere = TrackRef { run: RunId { record: [9; 16], nonce: 1 }, track: TrackId(1) };
    // as a saved layout brings it: a command opens no view on such a track
    h.state_mut().app_mut().shell_mut().open_widget(Box::new(EventTableWidget::on(elsewhere)));
    until(&mut h, "the reason in the tile", |h| {
        h.query_all_by_label_contains("is in no open project").next().is_some()
    });
}
