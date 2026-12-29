//! The comment on an area (TL-364): the composer places nothing before the person presses the button with the time, and
//! the card shows what a comment is about.

use egui::accesskit::Role;
use egui::{Key, Rect, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_actors::{Actors, Settings as ActorSettings};
use sw_api::sw_api_types::ww_si::{Bytes, Count, Nanos, Percent};
use sw_api::sw_api_types::{
    AreaId, AreaOwned, AreaTool, CursorId, EntryRef, Holds, PictureAboutOwned, RoleOwned, SessionId, SessionTime, SourceRefOwned,
    TargetOwned, TileNumber, TimeRange, WidgetContextOwned, WidgetSourceOwned, cut_list, cut_text,
};
use sw_api::sw_picture_api::{PictureOwned, PictureSize};
use sw_api::sw_session_api::ThreadQueryOwned;
use sw_areas_ui::comment::{Ask, Card, Composer, Followed, Stand, tell_followed};
use sw_commands::{AreaHold, Commands, SettledTasks};
use sw_panels::Api;
use sw_session_host::{Clock as _, SystemClock};
use ve_basics::calls::im_promise::{Manual, Runtime, Settings, Wake};

/// A PNG of two pixels, a red one and a green one.
const PNG: [u8; 72] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 15,
    73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 192, 240, 159, 1, 0, 7, 255, 1, 255, 1, 127, 137, 167, 0, 0, 0, 0, 73, 69, 78, 68, 174,
    66, 96, 130,
];
/// The row that has the person pick a time.
const PICK: &str = "Pick on the timeline";
/// The main button while the person picks.
const PICKING: &str = "Click a time on the timeline";

fn at(millis: i64) -> SessionTime {
    SessionTime::new(Nanos::new(millis * 1_000_000))
}

/// The commands of a person at a window with one project.
struct Bench {
    commands: Commands,
    tasks: Arc<SettledTasks>,
}

impl Bench {
    fn new() -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", ActorSettings::default(), clock.now()).expect("the person joins");
        let tasks = Arc::new(SettledTasks::new());
        let commands = Commands::new(Arc::new(actors), clock, tasks.clone(), [7; 16]);
        Self { commands, tasks }
    }

    /// The API of the window, and what runs its calls.
    fn api(&self) -> (Api, Manual) {
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        (self.commands.caller().promises(runtime), manual)
    }

    /// Puts the cursor of the project's timeline at `at`.
    fn cursor(&self, at: SessionTime) {
        let caller = self.commands.caller();
        block_on(caller.view().set_cursor(&caller.cx(), CursorId::Playhead, Some(at))).expect("placed");
    }

    /// An area on the event table I2C1, of `project`.
    fn area(&self, project: Option<SessionId>) -> AreaHold {
        let about = PictureAboutOwned {
            title: cut_text("I2C1"),
            widgets: cut_list([]),
            widgets_left_out: Count::new(0),
            timelines: cut_list([]),
            blanked: cut_list([]),
        };
        let source = SourceRefOwned { role: RoleOwned(cut_text("pw0")), path: cut_text("i2c[0]") };
        let widget = WidgetContextOwned {
            tile: Some(TileNumber(4)),
            kind: cut_text("event table"),
            title: cut_text("I2C1"),
            source: Some(WidgetSourceOwned::Device(source)),
            holds: Holds::Recorded,
            line: cut_text("3 rows"),
            fields: cut_list([]),
            cells: None,
        };
        let area = AreaOwned {
            id: AreaId(0),
            project,
            tool: AreaTool::Rectangle,
            outline: cut_list([]),
            about: about.clone(),
            widgets: cut_list([widget]),
            widgets_left_out: Count::new(0),
            time: None,
        };
        let size = PictureSize {
            width: 2,
            height: 1,
            scale: Percent::new(100),
            length: Bytes::new(72),
        };
        let picture = PictureOwned { size, about, png: cut_list(PNG) };
        self.commands.keep_area(area, Arc::new(picture)).expect("room for it")
    }

    /// The texts and the targets of the project's comments.
    fn comments(&self) -> Vec<(String, Vec<Option<TargetOwned>>)> {
        let caller = self.commands.caller();
        let page = block_on(caller.session().threads().list(&caller.cx(), ThreadQueryOwned::default(), None, 50)).expect("readable");
        page.threads.iter().map(|thread| (thread.root.text.to_string(), thread.targets.to_vec())).collect()
    }

    /// Comments on `target` as the window does.
    fn comment(&self, target: TargetOwned) -> EntryRef {
        let caller = self.commands.caller();
        let put = async {
            let cx = caller.cx();
            caller.session().threads().comment(&cx, cut_list([target]), cut_text("a spike"), cut_list([])).await
        };
        block_on(put).expect("put")
    }

    /// The composer on `area` in a window of its own.
    fn composer(&self, area: AreaHold) -> Harness<'static, Written> {
        let (api, manual) = self.api();
        let drawing = Rect::from_min_size(pos2(40.0, 40.0), vec2(120.0, 80.0));
        let composer = Composer::new(area, drawing, (self.commands.clone(), api));
        let ui = |state: &mut Written, ui: &mut egui::Ui| {
            if state.is_open {
                state.is_open = state.composer.show(ui.ctx());
            }
        };
        let state = Written { composer, is_open: true };
        let mut h = sw_ui_testkit::settled_with(vec2(700.0, 500.0), (manual, self.tasks.clone()), ui, state);
        ve_theme::setup(&h.ctx);
        h.run_steps(4);
        h
    }

    /// The card of the comment `id`, its tile standing as `stand` says.
    fn card(&self, id: EntryRef, stand: Stand) -> Harness<'static, Carded> {
        let (api, manual) = self.api();
        let card = Card::new((&self.commands, &api), self.commands.focused(), id);
        let ui = |state: &mut Carded, ui: &mut egui::Ui| {
            let asked = state.card.show(ui, |_| state.stand.clone());
            state.asked = asked.or(state.asked);
        };
        let state = Carded { card, stand, asked: None };
        let mut h = sw_ui_testkit::settled_with(vec2(320.0, 400.0), (manual, self.tasks.clone()), ui, state);
        ve_theme::setup(&h.ctx);
        h.run_steps(4);
        h
    }
}

/// A composer, until it is over.
struct Written {
    composer: Composer,
    is_open: bool,
}

/// A card and what was asked for on it.
struct Carded {
    card: Card,
    stand: Stand,
    asked: Option<Ask>,
}

fn write(h: &mut Harness<'_, Written>, text: &str) {
    let field = h.get_by_role(Role::MultilineTextInput);
    field.focus();
    field.type_text(text);
    h.run_steps(3);
}

fn click<S>(h: &mut Harness<'_, S>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}

/// Whether the button or row `label` can be used.
fn is_on<S>(h: &Harness<'_, S>, label: &str) -> bool {
    !h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn nothing_is_placed_before_the_button_with_its_time_is_pressed() {
    let bench = Bench::new();
    bench.cursor(at(12_480));
    let mut h = bench.composer(bench.area(Some(bench.commands.focused())));
    h.get_by_label("Comment on I2C1");
    h.get_by_label("12.480 s, where the cursor stands");
    assert_eq!(h.state().composer.pin(), Some(at(12_480)), "the ghost pin");
    assert!(!is_on(&h, "Comment at 12.480 s"), "there is no text yet");

    write(&mut h, "a spike");
    assert!(is_on(&h, "Comment at 12.480 s"));
    assert!(bench.comments().is_empty(), "a proposed time places nothing");
    click(&mut h, "Comment at 12.480 s");
    assert_eq!(bench.comments(), [("a spike".to_owned(), vec![Some(TargetOwned::Time(at(12_480)))])]);
    assert!(!h.state().is_open, "it is over");
}

#[test]
fn a_time_picked_on_the_timeline_is_the_one_on_the_button() {
    let bench = Bench::new();
    bench.cursor(at(1000));
    let mut h = bench.composer(bench.area(Some(bench.commands.focused())));
    write(&mut h, "here");
    click(&mut h, PICK);
    assert!(h.state().composer.is_picking());
    assert!(!is_on(&h, PICKING), "the click on the timeline comes first");

    h.state_mut().composer.pick(at(2500));
    h.run_steps(3);
    assert!(!h.state().composer.is_picking());
    assert!(bench.comments().is_empty(), "a pick places nothing");
    h.get_by_label("2.500 s, as you picked it");
    click(&mut h, "At the cursor: 1.000 s");
    assert!(is_on(&h, "Comment at 1.000 s"), "the other times stay one click away");
    click(&mut h, "At the time you picked: 2.500 s");
    click(&mut h, "Comment at 2.500 s");
    assert_eq!(bench.comments()[0].1, [Some(TargetOwned::Time(at(2500)))]);
}

#[test]
fn without_a_time_the_button_waits_for_a_pick() {
    let bench = Bench::new();
    let mut h = bench.composer(bench.area(Some(bench.commands.focused())));
    write(&mut h, "when?");
    assert_eq!(h.state().composer.pin(), None);
    assert!(!is_on(&h, "Comment"));
    h.state_mut().composer.pick(at(300));
    h.run_steps(3);
    assert!(is_on(&h, "Comment at 0.300 s"));
}

#[test]
fn a_timeline_that_follows_offers_where_it_stood_as_the_composer_opened() {
    let bench = Bench::new();
    let project = bench.commands.focused();
    let (api, manual) = bench.api();
    let drawing = Rect::from_min_size(pos2(40.0, 40.0), vec2(120.0, 80.0));
    let composer = Composer::new(bench.area(Some(project)), drawing, (bench.commands.clone(), api));
    // the timeline moves on in each frame
    let mut end = 9_000;
    let ui = move |state: &mut Written, ui: &mut egui::Ui| {
        end += 1_000;
        let visible = TimeRange { start: at(end - 4_000), end: at(end) };
        let _kept = tell_followed(ui.ctx(), project, Followed { cursor: None, visible });
        state.is_open = state.composer.show(ui.ctx());
    };
    let state = Written { composer, is_open: true };
    let mut h = sw_ui_testkit::settled_with(vec2(700.0, 500.0), (manual, bench.tasks.clone()), ui, state);
    h.run_steps(1);
    let first = h.state().composer.pin().expect("the middle of what it shows");
    assert!(first >= at(8_000), "where it stands, not where the shared view is: {first:?}");
    h.run_steps(5);
    assert_eq!(h.state().composer.pin(), Some(first), "the time on the button does not run on");
}

#[test]
fn an_area_of_no_project_takes_no_comment() {
    let bench = Bench::new();
    bench.cursor(at(1000));
    let mut h = bench.composer(bench.area(None));
    write(&mut h, "lost");
    assert!(!is_on(&h, "Comment"));
    assert!(!is_on(&h, PICK), "there is no timeline to pick on");
    h.get_by_label("Comment").hover();
    h.run_steps(60);
    h.get_by_label_contains("Open or record a project first: a comment is saved in it");
}

#[test]
fn a_text_too_long_is_not_sent() {
    let bench = Bench::new();
    bench.cursor(at(1000));
    let mut h = bench.composer(bench.area(Some(bench.commands.focused())));
    write(&mut h, &"x".repeat(4097));
    assert!(!is_on(&h, "Comment at 1.000 s"));
}

#[test]
fn a_comment_the_project_refuses_stays_with_its_reason() {
    let bench = Bench::new();
    let mut h = bench.composer(bench.area(Some(SessionId(99))));
    h.state_mut().composer.pick(at(300));
    write(&mut h, "kept");
    click(&mut h, "Comment at 0.300 s");
    assert!(h.state().is_open);
    h.get_by_label_contains("Not placed: ");
    assert_eq!(
        h.get_by_role(Role::MultilineTextInput).accesskit_node().value().as_deref(),
        Some("kept"),
        "the text is not lost"
    );
    assert!(bench.comments().is_empty());
}

#[test]
fn cancel_and_escape_place_nothing() {
    let bench = Bench::new();
    bench.cursor(at(1000));
    let project = Some(bench.commands.focused());
    let mut h = bench.composer(bench.area(project));
    write(&mut h, "never mind");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().is_open, "Escape loses no text");
    click(&mut h, "Cancel");
    assert!(!h.state().is_open);

    let mut h = bench.composer(bench.area(project));
    click(&mut h, PICK);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().is_open && !h.state().composer.is_picking(), "Escape stops the picking first");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!h.state().is_open);
    assert!(bench.comments().is_empty());
}

#[test]
fn the_composer_holds_its_area() {
    let bench = Bench::new();
    let area = bench.area(Some(bench.commands.focused()));
    let id = area.id();
    let h = bench.composer(area);
    assert!(bench.commands.hold_area(id).is_some());
    drop(h);
    assert!(bench.commands.hold_area(id).is_none(), "nothing else held it");
}

/// The bench with a comment on an area, and that comment.
fn commented() -> (Bench, EntryRef) {
    let bench = Bench::new();
    let area = bench.area(Some(bench.commands.focused()));
    let id = bench.comment(TargetOwned::Area { area: area.id(), at: Some(at(1000)) });
    (bench, id)
}

#[test]
fn the_card_shows_the_picture_and_the_context_and_brings_the_tile_to_the_front() {
    let (bench, id) = commented();
    let mut h = bench.card(id, Stand::Open);
    h.get_by_label_contains("event table: I2C1");
    click(&mut h, "Picture of I2C1");
    assert_eq!(h.state().asked, Some(Ask::Front));
    h.state_mut().asked = None;
    click(&mut h, "On I2C1");
    assert_eq!(h.state().asked, Some(Ask::Front));
    assert!(h.state().card.note().is_some_and(|note| note.source.is_some()), "what the app opens it from");
}

#[test]
fn a_card_that_moved_to_another_window_loads_its_picture_there() {
    let (bench, id) = commented();
    let mut h = bench.card(id, Stand::Open);
    h.get_by_label("Picture of I2C1");
    let other = egui::Context::default();
    ve_theme::setup(&other);
    // whether a frame of the other window loads the picture, two pixels wide
    let mut loads = || {
        let card = &mut h.state_mut().card;
        let mut drawn = other.run_ui(egui::RawInput::default(), |ui| {
            card.show(ui, |_| Stand::Open);
        });
        let is_loaded = drawn.textures_delta.set.values().flatten().any(|delta| delta.image.resolution() == [2, 1]);
        drawn.textures_delta.clear();
        is_loaded
    };
    assert!(loads(), "the other window has no picture of the first");
    assert!(!loads(), "it is loaded once");
}

#[test]
fn a_closed_tile_is_offered_again() {
    let (bench, id) = commented();
    let mut h = bench.card(id, Stand::Closed);
    assert!(h.query_by_label("On I2C1").is_none());
    click(&mut h, "Open I2C1 again");
    assert_eq!(h.state().asked, Some(Ask::Reopen));

    let mut h = bench.card(id, Stand::Lost("The device is not connected".to_owned()));
    assert!(!is_on(&h, "Open I2C1 again"));
    h.get_by_label("Open I2C1 again").hover();
    h.run_steps(60);
    h.get_by_label_contains("The device is not connected");
}

#[test]
fn a_comment_on_no_area_has_nothing_to_show() {
    let bench = Bench::new();
    let id = bench.comment(TargetOwned::Time(at(1000)));
    let h = bench.card(id, Stand::Open);
    assert!(h.state().card.note().is_none());
    assert!(h.query_by_label_contains("I2C1").is_none());
    assert!(h.query_by_label_contains("about").is_none(), "nor a failure");
}
