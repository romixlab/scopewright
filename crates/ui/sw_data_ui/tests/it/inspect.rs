//! What the Inspector's place tells of the entry picked, from made answers and from a real table.

use crate::bench::{PAGE, api_on, settled};
use crate::made;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::{Arc, Mutex};
use sw_api::sw_api_types::{DataPathOwned, SessionTime, TimeRange};
use sw_api::sw_data_api::{
    CellKindOwned, ColumnNameOwned, ColumnRoleOwned, Data as _, DataCellOwned, NewCellsOwned, NewColumnOwned, NewDatasetOwned, NewRowOwned,
    NewShapeOwned,
};
use sw_commands::SettledTasks;
use sw_data_ui::{DataPanel, DataWish, TimelineWish};
use ve_basics::calls::im_promise::Spec;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

fn click(h: &mut Harness<'_, DataPanel>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(6);
}

#[test]
fn the_table_picked_is_told_under_each_heading() {
    let mut h = settled(PAGE, |api| DataPanel::reading(api, made::answers(made::entries(), 0), made::details()));
    click(&mut h, "sweeps/efficiency, 401 rows, stale");
    for says in [
        "85 \u{b0}C",
        "B3",
        "0.01 to 12 A",
        "41.25 to 93.2 %",
        "12 rows lie outside a limit",
        "Imported from sweep.csv",
        "1 of the 1 entries it was made from changed since",
        "2025-12-20 00:00:00 UTC",
        "Second run, after the fan was fixed.",
    ] {
        assert!(h.query_by_label(says).is_some(), "it does not say: {says}");
    }
    assert_eq!(h.query_all_by_label("Go back").count(), 1, "the current version needs no way back");
}

#[test]
fn a_table_made_from_a_track_shows_its_span_and_is_made_again_once_stale() {
    let at = |seconds: i64| SessionTime::new(Nanos::new(seconds * 1_000_000_000));
    let range = TimeRange { start: at(2), end: at(5) };
    let asked: Arc<Mutex<Vec<DataPathOwned>>> = Arc::default();
    let seen = Arc::clone(&asked);
    let mut h = settled(PAGE, |api| {
        let panel = DataPanel::reading(api, made::answers(made::entries(), 0), made::derived(range));
        panel.making_again(Arc::new(move |path| {
            seen.lock().expect("no test panicked").push(path.clone());
            None
        }))
    });
    click(&mut h, "sweeps/efficiency, 401 rows, stale");
    h.get_by_label(&format!("{} to {}", sw_panels::clock::text(range.start), sw_panels::clock::text(range.end)));
    click(&mut h, "Show the span");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::OnTimeline(TimelineWish::Span(range))));
    assert_eq!(h.state_mut().take_wish(), None, "one click, one wish");

    // it lies under the lower edge of the page
    h.get_by_label("Make it again").scroll_to_me();
    h.run_steps(6);
    click(&mut h, "Make it again");
    let paths: Vec<String> = asked.lock().expect("no test panicked").iter().map(|path| path.0.to_string()).collect();
    assert_eq!(paths, ["data/sweeps/efficiency"]);
    h.get_by_label_contains("does not say what it was made from");
}

/// The form stands above the details, so with them scrolled down it opened out of sight.
#[test]
fn a_form_opened_from_far_down_comes_into_sight_with_the_cursor_in_its_field() {
    let low = egui::vec2(PAGE.x, 360.0);
    let mut h = settled(low, |api| DataPanel::reading(api, made::answers(made::entries(), 0), made::details()));
    click(&mut h, "sweeps/efficiency, 401 rows, stale");
    h.get_by_label("Second run, after the fan was fixed.").scroll_to_me();
    h.run_steps(30);
    let heading = |h: &Harness<'_, DataPanel>| h.get_by_label("Actions").rect().top();
    assert!(heading(&h) < 0.0, "the details are scrolled down past the actions");

    // wherever the button stands
    h.get_by_label("Rename or move").click_accesskit();
    h.run_steps(30);
    // its caption has the same name and stands before it
    let field = h.get_all_by_label("New name").last().expect("the field");
    let page = egui::Rect::from_min_size(egui::Pos2::ZERO, low);
    assert!(page.contains_rect(field.rect()), "the field is in sight: {:?}", field.rect());
    assert!(field.is_focused(), "the cursor is in it");
    h.event(egui::Event::Text("-2".to_owned()));
    h.run_steps(4);
    let field = h.get_all_by_label("New name").last().expect("the field");
    assert_eq!(
        field.accesskit_node().value().as_deref(),
        Some("sweeps/efficiency-2"),
        "typed at the end of the name"
    );

    h.get_by_label("Second run, after the fan was fixed.").scroll_to_me();
    h.run_steps(30);
    assert!(heading(&h) < 0.0, "it scrolls once, and leaves the person free to scroll on");
    h.get_by_label("Write a note").click_accesskit();
    h.run_steps(30);
    let why = h.get_by_label("Save or cancel what is typed here first").rect();
    assert!(page.contains_rect(why), "why nothing opened is in sight: {why:?}");
}

/// A script is told no conditions and no columns, and why.
#[test]
fn a_script_says_where_the_rest_of_it_is() {
    let mut h = settled(PAGE, |api| DataPanel::reading(api, made::answers(made::entries(), 0), made::details()));
    click(&mut h, "burn-in, program");
    h.get_by_label("The script's own tile has them");
    assert_eq!(h.query_all_by_label("Only tables and grids have them").count(), 2);
}

/// A table with one column of `values`, in the place of what lies there.
fn put(h: &mut Harness<'_, DataPanel>, api: &sw_data_ui::Api, values: &'static [f64]) {
    let path = || DataPathOwned(MaxLen::new("data/gain".to_owned()).expect("short"));
    let made = sw_panels::run(api, Spec::command("test.put"), move |caller| async move {
        let (data, cx) = (caller.data(), caller.cx());
        let column = NewColumnOwned {
            name: ColumnNameOwned(MaxLen::new("gain".to_owned()).expect("short")),
            unit: MaxLen::new("dB".to_owned()).expect("short"),
            kind: CellKindOwned::Number,
            role: ColumnRoleOwned::Measured,
        };
        let new = NewDatasetOwned {
            path: path(),
            shape: NewShapeOwned::Table { columns: MaxLen::new(vec![column]).expect("few") },
            conditions: MaxLen::default(),
            note: MaxLen::default(),
            replace: true,
        };
        data.create(&cx, new).await?;
        let row = |value: &f64| NewRowOwned {
            cells: MaxLen::new(vec![DataCellOwned::Number(*value)]).expect("few"),
        };
        let rows = MaxLen::new(values.iter().map(row).collect()).expect("few");
        data.append(&cx, path(), None, NewCellsOwned::Rows(rows)).await?;
        data.finish(&cx, path()).await?;
        Ok(())
    });
    h.run_steps(12);
    drop(made);
}

#[test]
fn a_real_table_goes_back_to_an_older_version() {
    let tasks = Arc::new(SettledTasks::new());
    let (api, manual) = api_on(tasks.clone());
    let mut h = sw_ui_testkit::settled_with(PAGE, (manual, tasks), DataPanel::ui, DataPanel::new(api.clone()));
    ve_theme::setup(&h.ctx);
    put(&mut h, &api, &[1.0, 2.0]);
    put(&mut h, &api, &[7.0, 9.0, 8.0]);
    click(&mut h, "gain, 3 rows");
    h.get_by_label("7 to 9 dB");
    click(&mut h, "Go back");
    h.run_steps(6);
    h.get_by_label("1 to 2 dB");
    h.get_by_label("gain, 2 rows");
    assert_eq!(h.query_all_by_label("Go back").count(), 2, "the way back is a version of its own");
}
