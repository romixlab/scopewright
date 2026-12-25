//! Comments on an area and on a drawn shape through the gate (TL-364, TL-12): placed at the time they name, with their
//! picture and context after an undo, a save and an open.

use crate::edits::{on, text, time};
use crate::pictures::kept;
use crate::project::{at as path_at, wrong_state};
use crate::session::{cycle, name, refused};
use crate::{AGENT, Bench};
use std::sync::Arc;
use sw_agent::{Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_api::Scopewright as _;
use sw_api_types::eventfull_core::{Point, ShapeOwned};
use sw_api_types::{
    AreaId, AreaOwned, CursorId, EntryRef, Holds, LookupError, SessionId, SessionTime, ShapePieceOwned, TargetOwned, TileNumber, TimeFrom,
    TimeRange, TrackRef, WidgetContextOwned, cut_list, cut_text,
};
use sw_commands::{AreaHold, AreaShown};
use sw_items::area_note::AREA_PICTURE_MAX;
use sw_picture_api::PictureOwned;
use sw_session_api::{History as _, Project as _, Session as _, SessionError, ThreadQueryOwned, Threads as _};
use sw_view_api::View as _;
use wire_weaver::call::CallError;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// The tile of the bench's agent.
const TILE: TileId = TileId(5);

fn at(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

/// A PNG of `width` by `height` pixels that follow no pattern.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut state = 1_u32;
    let pixels = width as usize * height as usize * 3;
    let bytes: Vec<u8> = core::iter::repeat_with(|| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        state.to_be_bytes()[0]
    })
    .take(pixels)
    .collect();
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("a header");
    writer.write_image_data(&bytes).expect("written");
    writer.finish().expect("whole");
    file
}

/// Keeps an area over a table with the picture `png`, changed by `change`, as long as the answer lives.
fn drawn(bench: &Bench, png: Vec<u8>, change: impl FnOnce(&mut AreaOwned)) -> AreaHold {
    let model = kept(bench, 4);
    let mut area = model.kept().area.clone();
    area.widgets = cut_list([WidgetContextOwned {
        tile: Some(TileNumber(4)),
        kind: cut_text("event table"),
        title: cut_text("I2C1"),
        source: None,
        holds: Holds::Recorded,
        line: cut_text("3 rows"),
        fields: cut_list([]),
        cells: None,
    }]);
    change(&mut area);
    let picture = PictureOwned {
        png: MaxLen::new(png).expect("within a megabyte"),
        ..(*model.kept().picture).clone()
    };
    bench.commands.keep_area(area, Arc::new(picture)).expect("room for it")
}

/// `cx` comments on `targets`.
async fn comment(bench: &Bench, cx: &CallContext, targets: &[TargetOwned]) -> Result<EntryRef, CallError<SessionError>> {
    let tags = MaxLen::new(Vec::new()).expect("none");
    bench.served.session().threads().comment(cx, on(targets), text("a spike"), tags).await
}

fn target(hold: &AreaHold, at: Option<SessionTime>) -> TargetOwned {
    TargetOwned::Area { area: hold.id(), at }
}

/// What the comment `id` of the project shown is about.
async fn shown(bench: &Bench, id: EntryRef) -> Option<AreaShown> {
    bench.commands.area_shown(bench.commands.focused(), id).await.expect("the work starts")
}

/// The targets of every thread.
async fn threads(bench: &Bench) -> Vec<Vec<Option<TargetOwned>>> {
    let query = ThreadQueryOwned::default();
    let page = bench.served.session().threads().list(&Bench::person(), query, None, 50).await.expect("readable");
    page.threads.iter().map(|thread| thread.targets.to_vec()).collect()
}

/// A program that takes no line.
struct Silent;

impl Program for Silent {
    fn end(&self) {}

    fn paste(&self, _line: &str) -> Result<(), TellError> {
        Ok(())
    }
}

/// Seats the bench's agent in [TILE].
fn seated(bench: &Bench) -> Shown {
    let seat = Seat {
        tile: TILE,
        session: bench.commands.focused(),
        name: "Claude".to_owned(),
        preset: Preset::Claude,
        host: None,
    };
    let shown = bench.commands.agents().sit(seat.clone(), Token::new([5; 16])).expect("room");
    bench.commands.agents().started(TILE, Arc::new(Silent));
    bench.commands.take_seat(ConnectionId(AGENT.0), &seat).expect("its project is open");
    shown
}

#[tokio::test(start_paused = true)]
async fn a_comment_on_an_area_stands_at_its_time_with_its_picture_and_context() {
    let bench = Bench::new();
    let hold = drawn(&bench, png(8, 4), |_| ());
    let cx = Bench::person();
    let id = comment(&bench, &cx, &[target(&hold, Some(at(12_480)))]).await.expect("put");
    drop(hold);
    assert_eq!(threads(&bench).await, [vec![Some(time(12_480))]], "at the time named, whatever the area proposed");

    let about = shown(&bench, id).await.expect("it is on an area");
    assert_eq!((about.note.kind.as_str(), about.note.title.as_str()), ("event table", "I2C1"));
    assert!(about.note.context.contains("event table: I2C1\n3 rows"), "{}", about.note.context.as_str());
    assert_eq!(about.picture.as_ref().map(|picture| picture.size), Some([8, 4]));

    let session = bench.served.session();
    session.history().undo(&cx).await.expect("one entry");
    assert_eq!(shown(&bench, id).await, None);
    assert!(threads(&bench).await.is_empty(), "the comment went with it");
    session.history().redo(&cx).await.expect("the undo");
    assert_eq!(shown(&bench, id).await, Some(about), "back with its picture");
}

#[tokio::test(start_paused = true)]
async fn the_picture_is_there_after_a_save_and_an_open() {
    let folder = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = folder.path().join("bench.wwt");
    let bench = Bench::on_files();
    let hold = drawn(&bench, png(8, 4), |_| ());
    let cx = Bench::person();
    let id = comment(&bench, &cx, &[target(&hold, Some(at(10)))]).await.expect("put");
    let about = shown(&bench, id).await;
    assert!(about.as_ref().is_some_and(|about| about.picture.is_some()));
    bench.served.session().project().save_as(&cx, path_at(&file)).await.expect("saved");
    assert_eq!(shown(&bench, id).await, about, "in the saved project");
    drop((hold, bench));

    let bench = Bench::on_files();
    bench.served.session().open(&cx, path_at(&file)).await.expect("opened");
    assert_eq!(shown(&bench, id).await, about, "in the project opened again");
}

#[tokio::test(start_paused = true)]
async fn a_picture_too_big_to_keep_is_made_smaller() {
    let bench = Bench::new();
    let big = png(500, 300);
    assert!(big.len() > AREA_PICTURE_MAX);
    let hold = drawn(&bench, big, |_| ());
    let id = comment(&bench, &Bench::person(), &[target(&hold, Some(at(10)))]).await.expect("put");
    let picture = shown(&bench, id).await.and_then(|about| about.picture).expect("it reads");
    assert!(picture.size[0] < 500 && picture.size[0] > 200, "{picture:?}");
}

#[tokio::test(start_paused = true)]
async fn no_comment_is_placed_without_its_time() {
    let bench = Bench::new();
    let hold = drawn(&bench, png(8, 4), |_| ());
    let cx = Bench::person();
    assert!(wrong_argument(&comment(&bench, &cx, &[target(&hold, None)]).await), "the time is the person's");
    assert!(
        wrong_argument(&comment(&bench, &cx, &[time(1), target(&hold, Some(at(10)))]).await),
        "an area stands alone"
    );
    assert!(threads(&bench).await.is_empty());
}

/// Whether `reply` is refused for an argument.
fn wrong_argument<T>(reply: &Result<T, CallError<SessionError>>) -> bool {
    matches!(reply, Err(CallError::Common(_)))
}

#[tokio::test(start_paused = true)]
async fn an_area_that_is_gone_or_of_another_project_takes_no_comment() {
    let bench = Bench::new();
    let cx = Bench::person();
    let unknown = Some(SessionError::Lookup { lookup: LookupError::UnknownItem });
    let gone = TargetOwned::Area { area: AreaId(99), at: Some(at(10)) };
    assert_eq!(refused(comment(&bench, &cx, &[gone]).await), unknown);

    let none = drawn(&bench, png(8, 4), |area| area.project = None);
    assert!(wrong_state(&comment(&bench, &cx, &[target(&none, Some(at(10)))]).await), "no project keeps it");
    let first = drawn(&bench, png(8, 4), |_| ());
    // a project with something in it stays open beside the next
    comment(&bench, &cx, &[time(1)]).await.expect("put");
    bench.served.session().new(&cx, name("bench B")).await.expect("room for one more");
    assert!(
        wrong_state(&comment(&bench, &cx, &[target(&first, Some(at(10)))]).await),
        "it is the first project's"
    );
    assert!(threads(&bench).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_agent_comments_on_an_area_given_to_it_alone() {
    let bench = Bench::new();
    let _seat = seated(&bench);
    let hold = drawn(&bench, png(8, 4), |_| ());
    let cx = Bench::agent();
    let unknown = Some(SessionError::Lookup { lookup: LookupError::UnknownItem });
    assert_eq!(refused(comment(&bench, &cx, &[target(&hold, Some(at(10)))]).await), unknown);
    bench.commands.give_area(hold.id(), TILE).expect("the agent runs");
    let id = comment(&bench, &cx, &[target(&hold, Some(at(10)))]).await.expect("its own now");
    assert!(shown(&bench, id).await.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_picture_with_a_side_no_graphics_card_takes_is_shown_smaller() {
    let bench = Bench::new();
    let hold = drawn(&bench, png(16_384, 4), |_| ());
    let id = comment(&bench, &Bench::person(), &[target(&hold, Some(at(10)))]).await.expect("put");
    let picture = shown(&bench, id).await.expect("on an area").picture.expect("it reads");
    assert_eq!(picture.size, [2048, 1]);
}

#[tokio::test(start_paused = true)]
async fn a_comment_on_no_area_is_about_none() {
    let bench = Bench::new();
    let id = comment(&bench, &Bench::person(), &[time(1)]).await.expect("put");
    assert_eq!(shown(&bench, id).await, None);
    assert_eq!(bench.commands.area_shown(SessionId(99), id).await.expect("nothing to read"), None);
}

#[tokio::test(start_paused = true)]
async fn the_times_offered_are_the_drawings_the_cursors_and_the_middle_of_the_timeline() {
    let bench = Bench::new();
    let hold = drawn(&bench, png(8, 4), |_| ());
    let area = &hold.kept().area;
    assert!(bench.commands.proposed_times(area, None).is_empty(), "nothing showed a time yet");
    let (view, cx) = (bench.served.view(), Bench::person());
    let range = TimeRange::new(at(100), at(300)).expect("a range");
    view.show(&cx, range, None).await.expect("shown");
    view.set_cursor(&cx, CursorId::Playhead, Some(at(120))).await.expect("placed");
    let offered = |area: &AreaOwned| -> Vec<_> {
        let times = bench.commands.proposed_times(area, None);
        times.iter().map(|time| (time.from, time.at)).collect()
    };
    assert_eq!(offered(area), [(TimeFrom::Cursor, at(120)), (TimeFrom::Shown, at(200))]);
    let told = sw_api_types::ProposedTime { at: at(150), from: TimeFrom::Told };
    let told = drawn(&bench, png(8, 4), |area| area.time = Some(told));
    assert_eq!(offered(&told.kept().area)[0], (TimeFrom::Told, at(150)), "what the tile told comes first");
    let none = drawn(&bench, png(8, 4), |area| area.project = None);
    assert!(offered(&none.kept().area).is_empty(), "an area of no project has no timeline");
}

#[tokio::test(start_paused = true)]
async fn a_timeline_that_moves_by_itself_offers_where_it_stands_now() {
    let bench = Bench::new();
    let hold = drawn(&bench, png(8, 4), |_| ());
    let (view, cx) = (bench.served.view(), Bench::person());
    let range = |start, end| TimeRange::new(at(start), at(end)).expect("a range");
    view.show(&cx, range(100, 300), None).await.expect("shown");
    view.set_cursor(&cx, CursorId::Playhead, Some(at(120))).await.expect("placed");
    let offered = |moving| -> Vec<_> {
        let times = bench.commands.proposed_times(&hold.kept().area, Some(moving));
        times.iter().map(|time| (time.from, time.at)).collect()
    };
    let now = range(800, 1000);
    assert_eq!(offered((None, now)), [(TimeFrom::Shown, at(900))], "not where it was before it moved");
    assert_eq!(offered((Some(at(990)), now)), [(TimeFrom::Cursor, at(990)), (TimeFrom::Shown, at(900))]);
}

#[tokio::test(start_paused = true)]
async fn a_comment_on_a_shape_keeps_its_outline() {
    let bench = Bench::new();
    let run = cycle(&bench).await.run;
    let track = bench.commands.who_lane(Bench::person_id()).expect("the person acted");
    let track = TrackRef { run, track };
    let piece = |start, end| ShapePieceOwned {
        track,
        range: TimeRange { start: at(start), end: at(end) },
        shape: ShapeOwned::Lasso(vec![Point { x: 0, y: 0 }, Point { x: 9, y: 0 }, Point { x: 9, y: 9 }]),
        values: None,
    };
    let shape = TargetOwned::Shape(cut_list([piece(10, 20), piece(30, 40)]));
    let cx = Bench::person();
    let root = comment(&bench, &cx, &[shape]).await.expect("put");
    let on: Vec<_> = threads(&bench).await.concat();
    assert_eq!(on.len(), 2, "a target for each piece: {on:?}");
    let items = bench.commands.captures().store().project().user_items();
    let outlines: Vec<_> = items.iter().filter(|(item, _)| item.parent == Some(root)).map(|(item, _)| item).collect();
    assert_eq!(outlines.len(), 2);
    assert!(
        outlines.iter().all(|item| item.payload.ty.path == "Drawing" && item.anchors.len() == 1),
        "{outlines:?}"
    );
    bench.served.session().history().undo(&cx).await.expect("one entry");
    assert!(threads(&bench).await.is_empty());

    let flat = TargetOwned::Shape(cut_list([piece(10, 10)]));
    assert!(wrong_argument(&comment(&bench, &cx, &[flat]).await), "an instant holds no outline");
}

#[tokio::test(start_paused = true)]
async fn the_context_names_the_lanes_under_the_area() {
    let bench = Bench::new();
    let hold = drawn(&bench, png(8, 4), |area| area.widgets_left_out = Count::new(2));
    let id = comment(&bench, &Bench::person(), &[target(&hold, Some(at(10)))]).await.expect("put");
    let about = shown(&bench, id).await.expect("it is on an area");
    let context = about.note.context.as_str();
    assert!(context.starts_with("Lanes: ch 1, ch 2 and 3 more\n"), "{context}");
    assert!(context.ends_with("2 more widgets were not kept"), "{context}");
}
