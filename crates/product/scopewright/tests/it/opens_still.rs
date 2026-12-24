//! A project opens as it stays (PLAT-8): from the first frame that shows its lanes on, their heads, heights, the tiles
//! and the timeline's window are those it settles on. The demo opens the same way (PLAT-60).

use egui::Shape;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_commands::Limits;
use wire_weaver::CallContext;

use crate::analysis::bursts;
use crate::keep::{until, while_drawn};
use crate::project_layout::{READ_TABLE, on_files, open_table, quit, timelines};
use crate::settled::TestSession;
use crate::tabs::{at, timeline_empty};
use crate::ui::{Settled, app_on};

/// Frames after the first one that shows the project: two seconds at 60 a second, past every glide.
const FRAMES: usize = 120;
/// What the head of each lane of a timeline holds.
const LANE: &str = "info on ";

/// What a frame shows of the project, to the point and the nanosecond.
#[derive(Debug, PartialEq)]
struct Seen {
    /// The session time at the start and end of the lanes.
    window: (i64, i64),
    /// Each lane by its name, with where its head's button is: a lane of another height moves those after it.
    lanes: Vec<(String, [i32; 2])>,
    /// The texts painted in the column of the lanes' heads, with where each is.
    heads: Vec<(String, [i32; 2])>,
    /// The widgets open, sorted.
    tiles: Vec<String>,
}

/// `pos` in whole points.
fn whole(pos: egui::Pos2) -> [i32; 2] {
    [pos.x.round() as i32, pos.y.round() as i32]
}

/// Puts the texts of `shape` into `texts`, with where each starts.
fn texts(shape: &Shape, into: &mut Vec<(String, [i32; 2])>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, into)),
        Shape::Text(text) => into.push((text.galley.text().to_owned(), whole(text.pos))),
        _ => {}
    }
}

/// What the last frame of `h` showed; `None` while its timeline shows no lane.
fn seen(h: &Harness<'static, Settled>) -> Option<Seen> {
    let (from, to) = sw_timeline_ui::shown_span(&h.ctx)?;
    let buttons: Vec<_> = h.query_all_by_label_contains(LANE).collect();
    let column = buttons.iter().map(|button| button.rect()).reduce(egui::Rect::union)?;
    let mut lanes: Vec<_> = buttons
        .iter()
        .map(|button| (button.accesskit_node().label().unwrap_or_default(), whole(button.rect().min)))
        .collect();
    lanes.sort();
    let mut heads = Vec::new();
    h.output().shapes.iter().for_each(|clipped| texts(&clipped.shape, &mut heads));
    // from the first lane's name to the end of the second line of the last one's head
    let rows = column.top() as i32 - 8..column.bottom() as i32 + 24;
    heads.retain(|(_, [x, y])| *x <= column.right() as i32 && rows.contains(y));
    heads.sort();
    let mut tiles: Vec<String> = h.state().app().shell().widgets().map(|widget| widget.base_title().to_owned()).collect();
    tiles.sort();
    Some(Seen { window: (from.raw(), to.raw()), lanes, heads, tiles })
}

/// Draws `h` until its timeline shows lanes, then on for [FRAMES], and checks that no frame shows another project than
/// the first one; what they show.
fn stays(h: &mut Harness<'static, Settled>) -> Seen {
    until(h, "the project's lanes", |h| !timeline_empty(h) && seen(h).is_some());
    let first = seen(h).expect("just seen");
    assert!(!first.lanes.is_empty() && !first.heads.is_empty(), "{first:?}");
    for frame in 1..=FRAMES {
        h.step();
        assert_eq!(seen(h).as_ref(), Some(&first), "frame {frame} after the first");
    }
    first
}

/// Whether `seen` shows all of `start` to `end` with at most a fifth of its length beside it.
fn check_fits(seen: &Seen, (start, end): (i64, i64)) {
    let ((from, to), length) = (seen.window, end - start);
    assert!(
        from <= start && end <= to && (to - from) - length <= length / 5,
        "{:?} is not around {start}..{end}",
        seen.window
    );
}

/// Where the runs of `session`'s window start and end together.
fn recorded(session: &TestSession) -> (i64, i64) {
    let (start, end) = session.commands().runs_span().expect("a closed run");
    (start.raw(), end.raw())
}

/// Sets the timeline to the width `label` names, by its width button, and waits until the window stands.
fn widen(h: &mut Harness<'static, Settled>, label: &str) {
    until(h, "the width button", |h| h.query_by_label_contains("view width").is_some());
    // a click on a button that moves with the layout misses it
    let place = |h: &Harness<'static, Settled>| h.get_by_label_contains("view width").rect();
    let was = std::cell::Cell::new(egui::Rect::NOTHING);
    until(h, "the width button at rest", |h| was.replace(place(h)) == place(h));
    h.get_by_label_contains("view width").click();
    until(h, "the widths", |h| h.query_by_label(label).is_some());
    // the menu finds its place in its first frames
    h.run_steps(3);
    h.get_by_label(label).click();
    h.run_steps(60);
    let (from, to) = sw_timeline_ui::shown_span(&h.ctx).expect("a timeline draws");
    assert!(to.raw() - from.raw() > 80_000_000_000_000, "a day or so shows: {from:?} to {to:?}");
}

/// Opens the project `file` in the window of `h` over `session`, the window drawing on meanwhile, and checks that it
/// [stays].
fn opens(h: &mut Harness<'static, Settled>, session: &TestSession, file: &Path) -> Seen {
    until(h, "the empty project", timeline_empty);
    block_on(session.served().session().open(&CallContext::local(), at(file))).expect("opened");
    stays(h)
}

/// Puts the first group of several tabs in `saved`, an arrangement, side by side; whether it held one.
fn split(saved: &mut serde_json::Value) -> bool {
    use serde_json::{Value, json};
    match saved {
        Value::Object(fields) => {
            let tabs = fields
                .get("Tabs")
                .and_then(|tabs| tabs["children"].as_array())
                .filter(|children| children.len() > 1);
            if let Some(children) = tabs.cloned() {
                *saved = json!({ "Linear": { "children": children, "dir": "Horizontal", "shares": { "shares": {} } } });
                return true;
            }
            fields.iter_mut().any(|(_, value)| split(value))
        }
        Value::Array(items) => items.iter_mut().any(split),
        _ => false,
    }
}

/// A project at `file` saved with a sound, a table of its bursts and the timeline beside the table.
fn saved_split(root: &Path, file: &Path) {
    let session = TestSession::on_files("roman", [1; 16], root.to_owned(), Limits::default()).expect("an untitled project");
    let output = bursts(&session, root);
    let mut h = app_on(session.clone());
    open_table(&session, output);
    until(&mut h, "the table reads its track", |h| h.query_by_label_contains(READ_TABLE).is_some());
    let mut tiles = h.state().app().shell().arrangement().expect("readable");
    assert!(split(&mut tiles), "the table is a tab over the timeline: {tiles}");
    h.state_mut().app_mut().shell_mut().arrange(tiles).expect("the same tiles, side by side");
    until(&mut h, "the lanes beside the table", |h| {
        seen(h).is_some() && h.query_by_label_contains(READ_TABLE).is_some()
    });
    while_drawn(&mut h, session.served().session().project().save_as(&CallContext::local(), at(file))).expect("saved");
    quit(h, session);
}

/// A sound with a result of it and a table beside the timeline, opened from an empty project.
#[test]
fn a_project_opens_with_its_lanes_heads_tiles_and_window_as_they_stay() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("tables.wwt");
    saved_split(root.path(), &file);
    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    let seen = opens(&mut h, &session, &file);
    check_fits(&seen, recorded(&session));
    assert_eq!(seen.lanes.len(), 3, "the comments, the sound and its bursts: {seen:?}");
    assert_eq!(seen.tiles.iter().filter(|tile| *tile == "Event table").count(), 1, "{seen:?}");
    assert_eq!(timelines(&h), 1);
}

/// The empty timeline stands on a week, the project is far shorter: it opens on its own span.
#[test]
fn a_project_opened_over_a_wide_empty_timeline_opens_on_its_span() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("tables.wwt");
    saved_split(root.path(), &file);
    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    widen(&mut h, "1 week");
    let seen = opens(&mut h, &session, &file);
    check_fits(&seen, recorded(&session));
}

/// A project kept at a window of a day over a recording of a second or so does not come back as a line.
#[test]
fn a_project_kept_as_a_line_in_a_wide_window_opens_on_its_span() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("wide.wwt");
    let session = TestSession::on_files("roman", [1; 16], root.path().to_owned(), Limits::default()).expect("an untitled project");
    bursts(&session, root.path());
    let mut h = app_on(session.clone());
    until(&mut h, "the lanes", |h| seen(h).is_some());
    // the timeline's place counts for the file only once it has one
    while_drawn(&mut h, session.served().session().project().save_as(&CallContext::local(), at(&file))).expect("saved");
    until(&mut h, "the lanes of the saved project", |h| seen(h).is_some());
    widen(&mut h, "1 day");
    while_drawn(&mut h, session.served().session().project().save(&CallContext::local())).expect("saved again");
    quit(h, session);

    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    let seen = opens(&mut h, &session, &file);
    check_fits(&seen, recorded(&session));
}

/// The demo opens on the span of its scenes, as any project does; its XY view opens in front of the timeline.
#[test]
fn the_demo_opens_with_its_lanes_and_window_as_they_stay() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    h.get_by_label("Try the demo").click();
    until(&mut h, "the XY view beside the timeline", |h| {
        h.state().app().shell().widgets().any(|widget| widget.base_title() == "XY view")
    });
    let rail = crate::ui::rail_button(&h, scopewright::pages::Page::Timeline.title()).rect();
    let title = scopewright::pages::Page::Timeline.title();
    let tab = h.query_all_by_label(title).find(|node| node.rect() != rail).expect("the timeline's tab");
    tab.click();
    until(&mut h, "the scenes' lanes", |h| seen(h).is_some());
    check_fits(&seen(&h).expect("just seen"), recorded(&session));
    h.run_steps(FRAMES);
    check_fits(&seen(&h).expect("the lanes still show"), recorded(&session));
}
