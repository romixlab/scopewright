//! Films of a tile, an area and the window, through the real app (PLAT-82): what a person films is read back from its file.
//! The tiles are plain colours, so a picture with a neighbour on it tells itself.

use egui::{Color32, Rect, Role, Sense, TextEdit, WidgetInfo};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_export_video::{Movie, MovieFrame};
use std::fs::File;
use std::time::Duration;
use sw_actors::{Connection, Joining};
use sw_agent_ui::AgentWidget;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{
    ActorKind, AreaId, AreaOwned, AreaPoint, AreaTool, BlankedWhy, Face, PictureAboutOwned, SessionTime, TileNumber, cut_list, cut_text,
};
use sw_api::sw_layouts_api::{Layouts as _, TileShare, TileStepOwned, Tiles as _, WidgetPlace};
use sw_api::sw_picture_api::video::{ClipEnd, ClipId, ClipInfoOwned, ClipSpan, ClipStateOwned, Filming, VideoError, Videos as _};
use sw_api::sw_picture_api::{PictureError, PictureOwned, PictureSize, Pictures as _, SubjectOwned};
use sw_video::Looks;
use ve_widget::Widget;
use ve_widget::context::Context;
use wire_weaver::call::CallError;
use wire_weaver::prelude::MaxLen;
use wire_weaver::{CallContext, ConnectionId};
use ww_si::{Bytes, Count, Millis, Nanos, Percent};

use crate::keep::{FRAMES_MAX, step_on, until, while_drawn};
use crate::lasso::{run_script, screens};
use crate::project_layout::on_files;
use crate::settled::TestSession;
use crate::tabs::{SOUND_LANE, hum};
use crate::ui::{Settled, app_on, app_started, layered};

pub(crate) type App = Harness<'static, Settled>;

/// Ten frames a second, small: the harness draws four in a second of its own clock.
pub(crate) const HOW: Filming = Filming {
    longest: None,
    rate: Count::new(10),
    scale: Percent::new(50),
    pointer: false,
    sound: false,
};

/// How far the pictures of a film are apart as these tests look at them.
const LOOK: Duration = Duration::from_millis(100);

/// The pictures that wait at most between the window and the file: those of the reel and those of the film's thread.
const WAITING_MAX: u32 = 10;

/// How far a step of the harness moves the app's clock.
const STEP: Duration = Duration::from_millis(250);

/// How far a colour may be off after the encoder.
const OFF_MAX: u8 = 40;

/// The connection of the agent.
const AGENT: u32 = 1;

pub(crate) const RED: Color32 = Color32::from_rgb(200, 30, 30);
pub(crate) const BLUE: Color32 = Color32::from_rgb(30, 30, 200);
/// What is blanked.
pub(crate) const GREY: Color32 = Color32::from_rgb(110, 110, 118);

/// What the red tile is called where its place is looked up.
pub(crate) const RED_PAINT: &str = "Red paint";

/// What a test's tile shows.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Shows {
    Red,
    Blue,
    /// Red with a password in its middle.
    Password,
}

/// A tile of one colour. A dot in its corner changes in each frame, so each is a new picture.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Paint {
    shows: Shows,
    typed: String,
    frame: u8,
    is_still: bool,
}

impl Paint {
    pub(crate) fn new(shows: Shows) -> Box<dyn Widget> {
        Box::new(Self { shows, typed: "a secret".to_owned(), frame: 0, is_still: false })
    }

    /// A red one that draws the same picture again and again.
    pub(crate) fn still() -> Box<dyn Widget> {
        Box::new(Self {
            shows: Shows::Red,
            typed: String::new(),
            frame: 0,
            is_still: true,
        })
    }
}

#[typetag::serde]
impl Widget for Paint {
    fn init(&mut self, _cx: &Context) {}

    fn moved(&mut self, _ctx: &egui::Context) {}

    fn base_title(&self) -> &'static str {
        match self.shows {
            Shows::Red => "Red",
            Shows::Blue => "Blue",
            Shows::Password => "Password",
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
        let all = ui.max_rect();
        let colour = if self.shows == Shows::Blue { BLUE } else { RED };
        if self.shows == Shows::Red {
            let paint = ui.interact(all, ui.scope_id().with("paint"), Sense::hover());
            paint.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, RED_PAINT));
        }
        ui.painter().rect_filled(all, 0.0, colour);
        if !self.is_still {
            self.frame = self.frame.wrapping_add(16);
        }
        let dot = Rect::from_min_size(all.min, egui::vec2(16.0, 16.0));
        ui.painter().rect_filled(dot, 0.0, Color32::from_rgb(200, self.frame, 30));
        if self.shows == Shows::Password {
            let field = Rect::from_center_size(all.center(), all.size() * 0.5);
            ui.put(field, TextEdit::singleline(&mut self.typed).password(true));
        }
    }
}

/// The app with a red tile beside a blue one: their numbers.
fn app(folder: &std::path::Path) -> (TestSession, App, [TileNumber; 2]) {
    let session = on_files(folder);
    let mut h = app_on(session.clone());
    let tiles = side_by_side(&mut h, &session);
    (session, h, tiles)
}

/// Opens a red tile and a blue one beside it; their numbers.
fn side_by_side(h: &mut App, session: &TestSession) -> [TileNumber; 2] {
    let red = open(h, session, Paint::new(Shows::Red));
    let blue = open(h, session, Paint::new(Shows::Blue));
    arrange(h, session, put(blue, WidgetPlace::Beside, red));
    arrange(h, session, TileStepOwned::Front(red));
    [red, blue]
}

/// The numbers of the open tiles.
fn tiles(h: &mut App, session: &TestSession) -> Vec<TileNumber> {
    let cx = CallContext::local();
    let tiles = while_drawn(h, session.served().picture().tiles(&cx)).expect("the app answers");
    tiles.iter().map(|tile| tile.tile).collect()
}

/// Opens `widget`; its tile.
pub(crate) fn open(h: &mut App, session: &TestSession, widget: Box<dyn Widget>) -> TileNumber {
    let before = tiles(h, session);
    h.state_mut().app_mut().shell_mut().open_widget(widget);
    h.run_steps(4);
    let new = tiles(h, session).into_iter().find(|tile| !before.contains(tile));
    new.expect("it is open")
}

/// The step that puts `tile` to a side of `at`, over half of its room.
pub(crate) fn put(tile: TileNumber, place: WidgetPlace, at: TileNumber) -> TileStepOwned {
    TileStepOwned::Move { tile, place, at, share: None }
}

/// The step that gives `tile` `percent` of its split.
pub(crate) fn share(tile: TileNumber, percent: u8) -> TileStepOwned {
    let shares = vec![TileShare { tile, share: Percent::new(percent) }];
    TileStepOwned::Shares { shares: MaxLen::new(shares).expect("one") }
}

pub(crate) fn arrange(h: &mut App, session: &TestSession, step: TileStepOwned) {
    let cx = CallContext::local();
    let area = session.served().layouts();
    while_drawn(h, area.tiles().arrange(&cx, MaxLen::new(vec![step]).expect("one"))).expect("the tiles are there");
}

/// The caller of `cx` begins a film of `what`.
pub(crate) fn film_as(h: &mut App, session: &TestSession, cx: &CallContext, (what, how): (SubjectOwned, Filming)) -> ClipId {
    let served = session.served();
    let picture = served.picture();
    let begun = while_drawn(h, picture.video().start(cx, what.clone(), how));
    begun.unwrap_or_else(|why| panic!("{what:?}: {why:?}"))
}

/// The person begins a film of `tile`.
fn film(h: &mut App, session: &TestSession, tile: TileNumber) -> ClipId {
    film_as(h, session, &CallContext::local(), (SubjectOwned::Tile(tile), HOW))
}

/// The person stops `clip`; how it stands then.
pub(crate) fn stop(h: &mut App, session: &TestSession, clip: ClipId) -> ClipInfoOwned {
    let cx = CallContext::local();
    let served = session.served();
    let picture = served.picture();
    match while_drawn(h, picture.video().stop(&cx, clip)) {
        Err(CallError::Api(VideoError::NotReady)) => {
            // the file goes to the disk whole, which a busy one takes its time for
            let is_on = |state: &ClipStateOwned| matches!(state, ClipStateOwned::Filming | ClipStateOwned::Paused);
            film_until(h, session, clip, ("its file is whole", |film| !is_on(&film.state)))
        }
        stopped => stopped.expect("it is the person's to stop"),
    }
}

pub(crate) fn info(session: &TestSession, clip: ClipId) -> ClipInfoOwned {
    session.commands().clips().one(Looks::Person, clip).expect("it is in the list")
}

/// Draws until `shown` holds for the film of `clip`, which it returns. How long that takes is the matter of the threads that
/// make the film; one that ended without it fails at once.
pub(crate) fn film_until(
    h: &mut App,
    session: &TestSession,
    clip: ClipId,
    (what, shown): (&str, impl Fn(&ClipInfoOwned) -> bool),
) -> ClipInfoOwned {
    let mut frames = 0;
    loop {
        let film = info(session, clip);
        if shown(&film) {
            return film;
        }
        let is_made = matches!(film.state, ClipStateOwned::Filming | ClipStateOwned::Paused | ClipStateOwned::Rendering(_));
        assert!(is_made, "{what}: the film ended before that: {film:?}");
        step_on(h, &mut frames);
        if frames > FRAMES_MAX {
            // a film writes to the disk for each second of its time: the app's clock may not run away from a slow disk
            std::thread::sleep(STEP);
        }
    }
}

/// Waits until `clip` has `frames` more frames than now.
pub(crate) fn go_on(h: &mut App, session: &TestSession, clip: ClipId, frames: u32) {
    let now = info(session, clip).frames.get();
    film_until(h, session, clip, ("more frames", |film| film.frames.get() >= now + frames));
}

/// The time of the harness, in seconds.
fn now(h: &App) -> f64 {
    h.ctx.input(|input| input.time)
}

/// The pictures of the film of `clip`, one each [LOOK].
pub(crate) fn pictures(session: &TestSession, clip: ClipId) -> Vec<MovieFrame> {
    let path = session.commands().clips().file(Looks::Person, clip).expect("its file");
    let mut movie = Movie::open(File::open(path).expect("it is there")).expect("a whole film");
    let count = (movie.length().as_nanos() / LOOK.as_nanos()).max(1);
    let count = u32::try_from(count).expect("a short film");
    (0..count).map(|n| movie.frame(LOOK * n).expect("it reads")).collect()
}

/// The part of `frame` that is `colour`, 0 to 1.
pub(crate) fn part(frame: &MovieFrame, colour: Color32) -> f64 {
    part_of(&frame.rgba, colour)
}

/// The part of the pixels `rgba` that is `colour`, 0 to 1.
pub(crate) fn part_of(rgba: &[u8], colour: Color32) -> f64 {
    let [r, g, b, _] = colour.to_array();
    let is_near = |pixel: &&[u8]| pixel.iter().zip([r, g, b]).all(|(is, should)| is.abs_diff(should) <= OFF_MAX);
    let pixels = rgba.len() / 4;
    rgba.chunks_exact(4).filter(is_near).count() as f64 / pixels.max(1) as f64
}

/// No picture of `clip` shows the blue tile, and each shows the red one.
fn is_red_alone(session: &TestSession, clip: ClipId) {
    for (n, frame) in pictures(session, clip).iter().enumerate() {
        assert!(part(frame, BLUE) < 0.001, "picture {n} shows its neighbour: {}", part(frame, BLUE));
        assert!(part(frame, RED) > 0.1, "picture {n} shows the tile: {}", part(frame, RED));
    }
}

/// The first agent that runs joins `session`; its calls.
pub(crate) fn agent(session: &TestSession) -> CallContext {
    let commands = session.commands();
    let joining = Joining {
        name: "agent",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let seat = commands.agents().seats().first().expect("it runs").clone();
    commands.actors().join(Connection(AGENT), &joining, commands.now()).expect("the agent joins");
    commands.take_seat(ConnectionId(AGENT), &seat).expect("its project is open");
    CallContext::local().with_connection(ConnectionId(AGENT))
}

/// Keeps an area drawn around `outline` on no widget that tells anything.
pub(crate) fn area(session: &TestSession, outline: Rect) -> sw_commands::AreaHold {
    let corners = [
        outline.left_top(),
        outline.right_top(),
        outline.right_bottom(),
        outline.left_bottom(),
    ];
    let about = PictureAboutOwned {
        title: cut_text("Red"),
        widgets: cut_list([]),
        widgets_left_out: Count::new(0),
        timelines: cut_list([]),
        blanked: cut_list([]),
    };
    let size = PictureSize {
        width: 1,
        height: 1,
        scale: Percent::new(100),
        length: Bytes::new(0),
    };
    let area = AreaOwned {
        id: AreaId(0),
        project: Some(session.commands().focused()),
        tool: AreaTool::Rectangle,
        outline: cut_list(corners.map(|at| AreaPoint { x: at.x, y: at.y })),
        about: about.clone(),
        widgets: cut_list([]),
        widgets_left_out: Count::new(0),
        time: None,
    };
    let picture = std::sync::Arc::new(PictureOwned { size, about, png: cut_list([]) });
    session.commands().keep_area(area, picture).expect("room for it")
}

/// PLAT-82: the person stops a film in a window too narrow for the rest of its bottom bar.
#[test]
fn a_film_is_stopped_in_a_narrow_window() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [red, _]) = app(folder.path());
    let clip = film(&mut h, &session, red);
    go_on(&mut h, &session, clip, 2);
    for width in [700.0, 420.0, 300.0] {
        h.set_size(egui::vec2(width, 600.0));
        h.run_steps(6);
        let stop = h.get_by_label("Stop the video of Red").rect();
        assert!(h.ctx.content_rect().contains_rect(stop), "in reach at {width}: {stop}");
    }
    h.get_by_label("Stop the video of Red").click();
    film_until(&mut h, &session, clip, ("it is saved", |film| matches!(film.state, ClipStateOwned::Ready(_))));
}

#[test]
fn a_tile_hidden_and_shown_again_leaves_no_gap() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [red, blue]) = app(folder.path());
    arrange(&mut h, &session, put(blue, WidgetPlace::Tab, red));
    arrange(&mut h, &session, TileStepOwned::Front(red));
    let began = now(&h);
    let clip = film(&mut h, &session, red);
    go_on(&mut h, &session, clip, 8);

    arrange(&mut h, &session, TileStepOwned::Front(blue));
    film_until(&mut h, &session, clip, ("it is paused", |film| film.state == ClipStateOwned::Paused));
    let hidden = now(&h);
    h.run_steps(40);
    let seconds = now(&h) - hidden;
    arrange(&mut h, &session, TileStepOwned::Front(red));
    film_until(&mut h, &session, clip, ("it goes on", |film| film.state == ClipStateOwned::Filming));
    go_on(&mut h, &session, clip, 8);

    let done = stop(&mut h, &session, clip);
    assert_eq!(done.state, ClipStateOwned::Ready(ClipEnd::Done));
    let length = Duration::from_nanos(done.length.get()).as_secs_f64();
    let shown = now(&h) - began - seconds;
    assert!(seconds > 5.0, "hidden for long: {seconds} s");
    assert!(length > 2.0 && length <= shown + 0.5, "{length} s of film, shown for {shown} s");
    is_red_alone(&session, clip);
}

#[test]
fn a_tile_that_moves_is_on_no_picture_with_its_neighbour() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [red, blue]) = app(folder.path());
    let clip = film(&mut h, &session, red);
    for place in [WidgetPlace::Beside, WidgetPlace::Below, WidgetPlace::Left, WidgetPlace::Above] {
        go_on(&mut h, &session, clip, 2);
        arrange(&mut h, &session, put(red, place, blue));
    }
    go_on(&mut h, &session, clip, 2);
    assert_eq!(stop(&mut h, &session, clip).state, ClipStateOwned::Ready(ClipEnd::Done));
    is_red_alone(&session, clip);
}

#[test]
fn a_tile_of_another_size_is_fitted_into_the_film() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [red, _]) = app(folder.path());
    let clip = film(&mut h, &session, red);
    go_on(&mut h, &session, clip, 3);
    let size = info(&session, clip).size;
    arrange(&mut h, &session, share(red, 20));
    go_on(&mut h, &session, clip, 6);
    let done = stop(&mut h, &session, clip);
    assert_eq!(done.size, size, "the size stays");
    assert!(size.iter().all(|side| side % 2 == 0), "even: {size:?}");

    let pictures = pictures(&session, clip);
    let (first, last) = (pictures.first().expect("one"), pictures.last().expect("another"));
    assert_eq!((first.size, last.size), (size.map(u32::from), size.map(u32::from)));
    let (full, fitted) = (part(first, RED), part(last, RED));
    assert!(fitted > 0.1 && fitted < full * 0.8, "narrower, with the background beside it: {fitted} of {full}");
    is_red_alone(&session, clip);
}

#[test]
fn a_closed_tile_ends_its_film_and_keeps_it() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [red, _]) = app(folder.path());
    let clip = film(&mut h, &session, red);
    go_on(&mut h, &session, clip, 3);
    h.state_mut().app_mut().shell_mut().retain(|widget, _| widget.base_title() != "Red");
    let ended = ClipStateOwned::Ready(ClipEnd::TileGone);
    film_until(&mut h, &session, clip, ("the film ends", |film| film.state == ended));
    is_red_alone(&session, clip);
}

#[test]
fn a_film_ends_at_the_length_it_was_given() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [red, _]) = app(folder.path());
    let how = Filming { longest: Some(Millis::new(1_000)), ..HOW };
    let clip = film_as(&mut h, &session, &CallContext::local(), (SubjectOwned::Tile(red), how));
    let ended = ClipStateOwned::Ready(ClipEnd::Longest);
    let film = film_until(&mut h, &session, clip, ("it ends by itself", |film| film.state == ended));
    assert_eq!(film.length, ClipSpan::new(1_000_000_000));
}

#[test]
fn a_password_is_blank_on_every_picture() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(folder.path());
    // no note about a disk that runs short lies over the tile, whichever PC the test runs on
    let mut h = app_started(session.clone(), layered(&[("data.keep_free", "0")]));
    let tile = open(&mut h, &session, Paint::new(Shows::Password));
    let clip = film(&mut h, &session, tile);
    go_on(&mut h, &session, clip, 6);
    let done = stop(&mut h, &session, clip);
    assert_eq!(done.blanked.iter().collect::<Vec<_>>(), [&BlankedWhy::Secret]);
    for (n, frame) in pictures(&session, clip).iter().enumerate() {
        assert!(part(frame, GREY) > 0.001, "picture {n}: the field is grey");
        assert!(part(frame, RED) > 0.1, "picture {n}: the rest shows");
    }
}

/// A terminal is its own program's: an agent that films the place it opens at sees grey, a person the terminal.
#[test]
fn a_terminal_opened_over_a_filmed_area_is_grey_for_an_agent() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(folder.path());
    let mut h = app_on(session.clone());
    open(&mut h, &session, Box::new(AgentWidget::default()));
    // it asks for pastes in brackets, as the agents' own programs do: its prompt takes the area's line
    let script = folder.path().join("reads.sh");
    let reads = "printf '\\033[?2004h'\necho ready\nwhile read -r line; do echo \"got $line\"; done\n";
    std::fs::write(&script, reads).expect("the scratch folder takes it");
    run_script(&mut h, &script);
    until(&mut h, "the script reads", |h| screens(h).contains("ready"));
    let own = session.commands().agents().seats().first().expect("it runs").tile;
    let agent = agent(&session);

    let [red, _] = side_by_side(&mut h, &session);
    let around = h.get_by_label(RED_PAINT).rect().shrink(30.0);
    let held = area(&session, around);
    let id = held.id();
    session.commands().give_area(id, own).expect("the agent gets it");
    h.run_steps(4);
    // the tile of an agent that gets an area may come to the front
    arrange(&mut h, &session, TileStepOwned::Front(red));

    let seen = film_as(&mut h, &session, &CallContext::local(), (SubjectOwned::Area(id), HOW));
    let blanked = film_as(&mut h, &session, &agent, (SubjectOwned::Area(id), HOW));
    go_on(&mut h, &session, blanked, 3);
    // the start page of an agent, in a tab over the red tile
    let terminal = open(&mut h, &session, Box::new(AgentWidget::default()));
    arrange(&mut h, &session, put(terminal, WidgetPlace::Tab, red));
    for clip in [seen, blanked] {
        // past the pictures that were drawn before it opened and still wait for the disk
        go_on(&mut h, &session, clip, WAITING_MAX);
    }
    for clip in [seen, blanked] {
        stop(&mut h, &session, clip);
    }

    let (seen, blanked) = (pictures(&session, seen), pictures(&session, blanked));
    let first = |all: &[MovieFrame]| part(all.first().expect("a picture"), RED);
    let last = |all: &[MovieFrame], colour| part(all.last().expect("a picture"), colour);
    assert!(first(&seen) > 0.9, "the person saw the red tile: {}", first(&seen));
    assert!(first(&blanked) > 0.9, "so did the agent: {}", first(&blanked));
    for (n, frame) in blanked.iter().enumerate() {
        // the blue tile moves into the area for a moment; the rest is the edge between the two
        let (paints, grey) = (part(frame, RED) + part(frame, BLUE), part(frame, GREY));
        assert!(paints > 0.94 || grey > 0.99, "picture {n} of the agent shows the terminal: {paints}, {grey}");
    }
    assert!(last(&blanked, GREY) > 0.99, "all grey for the agent: {}", last(&blanked, GREY));
    assert!(last(&seen, GREY) < 0.9, "seen by the person: {}", last(&seen, GREY));
    assert!(last(&seen, RED) < 0.1, "the terminal, not the red tile: {}", last(&seen, RED));
}

#[test]
fn a_lane_that_stands_still_makes_a_film_of_few_pictures() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(folder.path());
    hum(&session, &folder.path().join("hum.wav"), SessionTime::new(Nanos::new(0)));
    let mut h = app_on(session.clone());
    until(&mut h, "the hum's lane", |h| h.query_by_label(SOUND_LANE).is_some());
    let captures = session.commands().captures();
    let layers = captures.store().all_layers();
    let (track, _) = layers.into_iter().find(|(_, layers)| !layers.is_empty()).expect("the hum's track");
    let clip = film_as(&mut h, &session, &CallContext::local(), (SubjectOwned::Track(track), HOW));
    let long = ClipSpan::new(2_000_000_000);
    film_until(&mut h, &session, clip, ("two seconds", |film| film.length >= long));
    let done = stop(&mut h, &session, clip);
    assert_eq!(done.state, ClipStateOwned::Ready(ClipEnd::Done));
    let [width, height] = done.size;
    assert!(height < width / 2, "the lane alone: {width} x {height}");
    assert!(pictures(&session, clip).len() >= 20, "it is as long as it was filmed");
}

#[test]
fn two_films_of_one_window_run_side_by_side() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [red, blue]) = app(folder.path());
    let one = film(&mut h, &session, red);
    let other = film(&mut h, &session, blue);
    go_on(&mut h, &session, one, 3);
    go_on(&mut h, &session, other, 3);
    assert_eq!(stop(&mut h, &session, one).state, ClipStateOwned::Ready(ClipEnd::Done));
    go_on(&mut h, &session, other, 3);
    assert_eq!(stop(&mut h, &session, other).state, ClipStateOwned::Ready(ClipEnd::Done));
    is_red_alone(&session, one);
    for frame in pictures(&session, other) {
        assert!(part(&frame, RED) < 0.001 && part(&frame, BLUE) > 0.5, "the blue one alone");
    }
}

#[test]
fn a_film_stopped_twice_stays_as_it_is() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [red, _]) = app(folder.path());
    let clip = film(&mut h, &session, red);
    go_on(&mut h, &session, clip, 2);
    let once = stop(&mut h, &session, clip);
    let twice = stop(&mut h, &session, clip);
    assert_eq!(once, twice);
    is_red_alone(&session, clip);
}

#[test]
fn a_tile_that_is_not_on_screen_gives_no_film_and_leaves_no_clip() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [red, blue]) = app(folder.path());
    arrange(&mut h, &session, put(blue, WidgetPlace::Tab, red));
    arrange(&mut h, &session, TileStepOwned::Front(blue));
    let cx = CallContext::local();
    let served = session.served();
    let picture = served.picture();
    let refused = while_drawn(&mut h, picture.video().start(&cx, SubjectOwned::Tile(red), HOW));
    let hidden = PictureError::Hidden.into();
    match refused.expect_err("it is behind another tab") {
        CallError::Api(why) => assert_eq!(why, hidden),
        other => panic!("refused by the app: {other}"),
    }
    assert_eq!(session.commands().clips().seen(Looks::Person).len(), 0);
}
