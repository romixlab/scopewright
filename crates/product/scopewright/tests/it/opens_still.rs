//! A project opens as it stays (PLAT-8): from the first frame that shows its lanes on, their heads, heights, the tiles
//! and the timeline's window are those it settles on. The demo opens the same way (PLAT-60).

use egui::Shape;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{SessionId, SessionTime};
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_commands::Limits;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;
use ww_si::Nanos;

use crate::analysis::bursts;
use crate::keep::{until, while_drawn};
use crate::project_layout::{READ_TABLE, on_files, open_table, quit, timelines};
use crate::settled::TestSession;
use crate::tabs::{at, current, focused, hum, timeline_empty};
use crate::ui::{Settled, app_on, app_started, layered};

/// Frames after the first one that shows the project: two seconds at 60 a second, past every glide.
const FRAMES: usize = 120;
/// The widths of the width menu the tests set, each by its label and its nanoseconds.
const MINUTE: (&str, i64) = ("1 min", 60_000_000_000);
const DAY: (&str, i64) = ("1 day", 86_400_000_000_000);
const WEEK: (&str, i64) = ("1 week", 604_800_000_000_000);
/// Where the sounds of a [long] project start: ten minutes apart, the middle one where the playhead stands.
const LONG: [(&str, SessionTime); 3] = [
    ("first.wav", SessionTime::new(Nanos::new(-600_000_000_000))),
    ("middle.wav", SessionTime::new(Nanos::new(0))),
    ("last.wav", SessionTime::new(Nanos::new(600_000_000_000))),
];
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

/// The session time at the start and end of the lanes.
fn window(h: &Harness<'static, Settled>) -> (i64, i64) {
    let (from, to) = sw_timeline_ui::shown_span(&h.ctx).expect("a timeline draws");
    (from.raw(), to.raw())
}

/// Where the runs of `session`'s window start and end together.
fn recorded(session: &TestSession) -> (i64, i64) {
    let (start, end) = session.commands().runs_span().expect("a closed run");
    (start.raw(), end.raw())
}

/// Sets the timeline to the width `label` names, `span` nanoseconds, by its width button, and waits until the window
/// stands.
fn set_width(h: &mut Harness<'static, Settled>, (label, span): (&str, i64)) {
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
    let (from, to) = window(h);
    assert!((to - from - span).abs() <= span / 5, "{label} or so shows: {from} to {to}");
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
    set_width(&mut h, WEEK);
    let seen = opens(&mut h, &session, &file);
    check_fits(&seen, recorded(&session));
}

/// The sounds of [LONG] in the project in front, saved to `file` in the window `h` over `session`.
fn long(h: &mut Harness<'static, Settled>, session: &TestSession, file: &Path) {
    for (sound, start) in LONG {
        hum(session, &file.with_extension(sound), start);
    }
    while_drawn(h, session.served().session().project().save_as(&CallContext::local(), at(file))).expect("saved");
    until(h, "the lanes of the saved project", |h| !timeline_empty(h) && seen(h).is_some());
}

/// Checks that a project saved while its timeline showed `width` opens on all of its recordings, and stays there.
fn opens_whole_after(width: (&str, i64)) {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("bench.wwt");
    let session = TestSession::on_files("roman", [1; 16], root.path().to_owned(), Limits::default()).expect("an untitled project");
    let mut h = app_on(session.clone());
    long(&mut h, &session, &file);
    set_width(&mut h, width);
    let ((from, to), (start, end)) = (window(&h), recorded(&session));
    assert!(from < 0 && 0 < to, "around the middle sound: {from} to {to}");
    assert_eq!(start < from && to < end, width == MINUTE, "{from} to {to} of {start} to {end}");
    while_drawn(&mut h, session.served().session().project().save(&CallContext::local())).expect("saved again");
    quit(h, session);

    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    let seen = opens(&mut h, &session, &file);
    check_fits(&seen, recorded(&session));
}

/// A window of a minute in the middle of the recordings, as a live one leaves it, does not come back.
#[test]
fn a_project_saved_at_a_minute_of_its_recordings_opens_on_all_of_them() {
    opens_whole_after(MINUTE);
}

/// A window of a day, where the recordings are a mere line, does not come back either.
#[test]
fn a_project_saved_as_a_line_in_a_wide_window_opens_on_its_span() {
    opens_whole_after(DAY);
}

/// Brings session `id`, named `name`, to the front, its lanes drawn.
fn switch(h: &mut Harness<'static, Settled>, session: &TestSession, (id, name): (SessionId, &str)) {
    block_on(session.served().session().attach(&CallContext::local(), id)).expect("open");
    until(h, "the project in front", |h| focused(h, name) && !timeline_empty(h));
    h.run_steps(4);
}

/// Each open project keeps its window over a switch of tabs and a move to a window of its own and back; closed and
/// opened again, it shows all of its recordings.
#[test]
fn an_open_project_keeps_its_window_until_it_is_closed() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(root.path());
    let area = session.served().session();
    let mut h = app_on(session.clone());
    long(&mut h, &session, &root.path().join("bench.wwt"));
    let bench = current(&session);
    set_width(&mut h, MINUTE);
    let left = window(&h);
    let name = MaxLen::new("notes".to_owned()).expect("short");
    let notes = block_on(area.new(&CallContext::local(), name)).expect("a new session");
    until(&mut h, "the new project in front", |h| focused(h, "notes"));
    long(&mut h, &session, &root.path().join("notes.wwt"));
    assert_ne!(window(&h), left, "the notes stand on their own");

    switch(&mut h, &session, (bench, "bench"));
    assert_eq!(window(&h), left, "after a switch of tabs");
    h.state_mut().app_mut().move_out(bench, None);
    until(&mut h, "the bench in its window", |h| h.state().app().windowed() == [bench]);
    h.run_steps(4);
    h.state_mut().app_mut().move_back(bench);
    until(&mut h, "the bench back", |h| {
        h.state().app().windowed().is_empty() && focused(h, "bench") && !timeline_empty(h)
    });
    switch(&mut h, &session, (notes, "notes"));
    switch(&mut h, &session, (bench, "bench"));
    assert_eq!(window(&h), left, "after a move to its own window and back");

    while_drawn(&mut h, area.project().save(&CallContext::local())).expect("saved");
    block_on(area.project().close(&CallContext::local())).expect("saved, nothing to ask");
    until(&mut h, "the notes in front", |h| focused(h, "notes"));
    block_on(area.open(&CallContext::local(), at(&root.path().join("bench.wwt")))).expect("opened");
    until(&mut h, "the bench opened again", |h| focused(h, "bench") && !timeline_empty(h));
    h.run_steps(4);
    check_fits(&seen(&h).expect("its lanes"), recorded(&session));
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

/// Opens the demo with its tour as scripts or without; the frames until its lanes show, and what they show then.
fn demo_frames(script_tour: &str) -> (usize, Seen) {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_started(session.clone(), layered(&[("start.script_tour", script_tour)]));
    block_on(session.served().session().demo(&CallContext::local(), None)).expect("the demo opens");
    let frames = std::cell::Cell::new(0);
    until(&mut h, "the scenes' lanes", |h| {
        frames.set(frames.get() + 1);
        // the last frame may still show the empty project the demo takes the place of
        !timeline_empty(h) && seen(h).is_some()
    });
    let first = seen(&h).expect("just seen");
    check_fits(&first, recorded(&session));
    h.run_steps(FRAMES);
    let last = seen(&h).expect("the lanes still show");
    assert_eq!(last.window, first.window, "the window stands");
    (frames.get(), last)
}

/// The scripts of the tour cost no frame at the opening (SCR-13), and none of them starts before play.
#[test]
fn the_demo_with_its_tour_opens_in_no_more_frames() {
    let ((plain, _), (toured, seen)) = (demo_frames("false"), demo_frames("true"));
    assert!(toured <= plain, "{toured} frames with the tour, {plain} without");
    assert!(!seen.lanes.is_empty(), "{seen:?}");
}
