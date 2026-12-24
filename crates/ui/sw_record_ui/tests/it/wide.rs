//! The wide panel (REC-8): where it starts, what a click in its list selects, and where the selection goes.

use crate::{power, until};
use egui::{Rect, UiBuilder, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::cell::Cell;
use std::rc::Rc;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_capture_api::CaptureState;
use sw_api::sw_session_api::{SourceInfoOwned, SourceKind};
use sw_record_testkit::{BUS, Bench, POWER, source};
use sw_record_ui::{RECORD, RecordPanel, WIDE_FROM};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

/// The window: wider than any panel here, and tall enough for every row, so none is scrolled away.
const WINDOW: egui::Vec2 = vec2(1200.0, 8000.0);

/// A window too low for the whole list: it scrolls.
const LOW: egui::Vec2 = vec2(1200.0, 240.0);

/// A width at which the panel is wide with room to spare, in points.
const WIDE: f32 = 1000.0;

/// A width at which the panel is narrow, in points.
const NARROW: f32 = 400.0;

/// What starts right of this belongs to the selected input: the list is 344 points wide.
const LIST_END: f32 = 344.0;

/// The panel in a window, and the width it is given.
struct Window {
    h: Harness<'static, RecordPanel>,
    width: Rc<Cell<f32>>,
}

impl Window {
    /// The panel on `bench` at `width`, its first read answered.
    fn open(bench: &Bench, width: f32) -> Self {
        Self::sized(bench, WINDOW, width)
    }

    /// The panel on `bench` at `width` in a window of `size`, its first read answered.
    fn sized(bench: &Bench, size: egui::Vec2, width: f32) -> Self {
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let api = bench.api.clone().promises(runtime);
        let panel = RecordPanel::new(api, Vec::new());
        let given = Rc::new(Cell::new(width));
        let width = Rc::clone(&given);
        let ui = move |panel: &mut RecordPanel, ui: &mut egui::Ui| {
            let room = ui.available_rect_before_wrap();
            let place = Rect::from_min_size(room.min, vec2(given.get(), room.height()));
            ui.scope_builder(UiBuilder::new().max_rect(place), |ui| panel.ui(ui));
        };
        let mut h = sw_ui_testkit::settled_with(size, (manual, bench.tasks.clone()), ui, panel);
        ve_theme::setup(&h.ctx);
        // the first frames were laid out without the theme: a click would miss
        h.run_steps(2);
        until(&mut h, "the inputs are read", |h| h.query_by_label(RECORD).is_some());
        h.run_steps(2);
        Self { h, width }
    }

    /// Gives the panel `width` from now on.
    fn resize(&mut self, width: f32) {
        self.width.set(width);
        self.h.run_steps(2);
    }

    /// Clicks the row of `input` in the list, wherever the rows above it have moved it to.
    fn click(&mut self, input: &SourceInfoOwned) {
        self.h.get_by_label(&format!("Show {} beside the list", input.name.as_str())).click_accesskit();
        self.h.run_steps(3);
    }
}

/// Whether `input` is shown large, beside the list.
fn large(h: &Harness<'_, RecordPanel>, input: &SourceInfoOwned) -> bool {
    h.query_all_by_label(input.name.as_str()).any(|node| node.rect().left() > LIST_END)
}

/// Whether a level is drawn beside the list.
fn has_large_level(h: &Harness<'_, RecordPanel>) -> bool {
    h.query_all_by_label_contains("Level of").any(|node| node.rect().left() > LIST_END)
}

/// Whether `input` is anywhere in the panel.
fn shown(h: &Harness<'_, RecordPanel>, input: &SourceInfoOwned) -> bool {
    h.query_all_by_label(input.name.as_str()).next().is_some()
}

/// `input` as the session lists it.
fn listed(bench: &Bench, input: &SourceRefOwned) -> SourceInfoOwned {
    bench.sources().into_iter().find(|source| source.source == *input).expect("listed")
}

/// The session's inputs without settings and states, in the order of the list.
fn inputs(bench: &Bench) -> Vec<SourceInfoOwned> {
    let sources = bench.sources().into_iter();
    sources.filter(|source| source.kind != SourceKind::Property).collect()
}

#[test]
fn the_panel_is_wide_from_720_points_on() {
    let bench = Bench::new();
    let first = inputs(&bench).remove(0);
    let mut window = Window::open(&bench, WIDE_FROM - 1.0);
    assert!(!large(&window.h, &first), "at 719 points the list stands alone");

    window.resize(WIDE_FROM);
    assert!(large(&window.h, &first), "at 720 points the first input is shown large");

    window.resize(WIDE_FROM - 1.0);
    assert!(!large(&window.h, &first), "narrow again");
}

#[test]
fn a_click_in_the_list_shows_that_input_large_and_records_nothing() {
    let bench = Bench::new();
    let (power, bus) = (listed(&bench, &power()), listed(&bench, &source(BUS, "uart[0].rx")));
    let mut window = Window::open(&bench, WIDE);

    window.click(&power);
    assert!(large(&window.h, &power), "the power meter was clicked");
    assert!(!large(&window.h, &bus), "one input is shown large at a time");

    window.click(&bus);
    assert!(large(&window.h, &bus), "the bus was clicked");
    assert!(!large(&window.h, &power), "the power meter gave its place");
    assert_eq!(bench.state(), CaptureState::Idle, "a selection records nothing");
}

#[test]
fn the_pointer_on_the_name_of_an_input_selects_it() {
    let bench = Bench::new();
    let second = inputs(&bench).remove(1);
    let mut window = Window::open(&bench, WIDE);
    // only the first row stands above it: once that has its level it moves no more
    until(&mut window.h, "the first input is live", |h| {
        h.query_all_by_label("live").any(|live| live.rect().left() < LIST_END)
    });
    window.h.run_steps(2);

    {
        let mut names = window.h.query_all_by_label(second.name.as_str());
        names.find(|name| name.rect().left() < LIST_END).expect("the input has a row in the list").click();
    }
    window.h.run_steps(3);
    assert!(large(&window.h, &second), "the second input was clicked");
}

#[test]
fn the_keyboard_selects_an_input() {
    let bench = Bench::new();
    let power = listed(&bench, &power());
    let mut window = Window::open(&bench, WIDE);

    let row = format!("Show {} beside the list", power.name.as_str());
    window.h.get_by_label(row.as_str()).focus();
    window.h.run_steps(2);
    window.h.key_press(egui::Key::Enter);
    window.h.run_steps(3);
    assert!(large(&window.h, &power), "Enter on the row selects its input");
}

#[test]
fn the_selection_stays_while_the_panel_is_narrow() {
    let bench = Bench::new();
    let power = listed(&bench, &power());
    let mut window = Window::open(&bench, WIDE);
    window.click(&power);

    window.resize(NARROW);
    assert!(!large(&window.h, &power), "the narrow panel shows nothing beside the list");
    window.resize(WIDE);
    assert!(large(&window.h, &power), "the power meter is still selected");
}

#[test]
fn an_input_that_goes_away_hands_the_selection_to_the_next() {
    let bench = Bench::new();
    let power = listed(&bench, &power());
    let before = inputs(&bench);
    let at = before.iter().position(|input| input.source == power.source).expect("listed");
    let (above, below) = before.split_at(at);
    let stays = |input: &&SourceInfoOwned| input.source.role.0.as_str() != POWER;
    let next = below.iter().chain(above.iter().rev()).find(stays).expect("another device has inputs").clone();
    let mut window = Window::open(&bench, WIDE);
    window.click(&power);

    bench.commands.unmount(POWER);
    until(&mut window.h, "the next input is selected", |h| large(h, &next));
    assert!(!large(&window.h, &power), "the power meter is gone");

    bench.commands.mount(POWER, bench.power.clone()).expect("its role");
    until(&mut window.h, "the power meter is listed again", |h| shown(h, &power));
    assert!(large(&window.h, &next), "a device that comes back does not take the selection");
}

#[test]
fn an_input_opened_before_its_device_connects_is_shown_once_it_is_there() {
    let bench = Bench::new();
    let power = listed(&bench, &power());
    bench.commands.unmount(POWER);
    let mut window = Window::open(&bench, WIDE);
    until(&mut window.h, "the power meter is gone", |h| !shown(h, &power));

    window.h.state_mut().open_at(&power.source);
    window.h.run_steps(2);
    let first = inputs(&bench).remove(0);
    assert!(large(&window.h, &first), "until it comes the first input is shown");

    bench.commands.mount(POWER, bench.power.clone()).expect("its role");
    until(&mut window.h, "the power meter is shown large", |h| large(h, &power));
}

#[test]
fn the_set_up_stands_beside_the_list_and_not_in_it() {
    let bench = Bench::new();
    let mut window = Window::open(&bench, NARROW);
    let in_list = |h: &Harness<'_, RecordPanel>| h.query_all_by_label_contains("Set up").any(|node| node.rect().left() < LIST_END);
    assert!(in_list(&window.h), "a row of the narrow panel offers its set-up");

    window.resize(WIDE);
    assert!(!in_list(&window.h), "a row of the wide panel leaves it out");
}

#[test]
fn an_input_opened_while_the_panel_is_narrow_waits_for_its_device() {
    let bench = Bench::new();
    let power = listed(&bench, &power());
    let mut window = Window::open(&bench, WIDE);
    window.click(&power);
    window.resize(NARROW);
    bench.commands.unmount(POWER);
    until(&mut window.h, "the power meter is gone", |h| !shown(h, &power));

    window.h.state_mut().open_at(&power.source);
    window.resize(WIDE);
    bench.commands.mount(POWER, bench.power.clone()).expect("its role");
    until(&mut window.h, "the power meter is shown large", |h| large(h, &power));
}

#[test]
fn an_input_opened_from_elsewhere_scrolls_into_view() {
    let bench = Bench::new();
    let last = inputs(&bench).pop().expect("the bench has inputs");
    for width in [NARROW, WIDE] {
        let mut window = Window::sized(&bench, LOW, width);
        let is_in_view = |h: &Harness<'_, RecordPanel>| {
            let mut names = h.query_all_by_label(last.name.as_str());
            names.any(|node| node.rect().left() < LIST_END && node.rect().bottom() <= LOW.y)
        };
        assert!(!is_in_view(&window.h), "the last input starts below the window at {width} points");
        window.h.state_mut().open_at(&last.source);
        until(&mut window.h, "its row is in view", is_in_view);
    }
}

#[test]
fn a_setting_shown_large_has_no_level() {
    let bench = Bench::new();
    bench.connect_meter("meter0");
    let is_setting = |source: &SourceInfoOwned| {
        let session = bench.api.session();
        let told = futures_lite::future::block_on(session.inputs().list(&bench.api.cx())).expect("the inputs are listed");
        source.kind == SourceKind::Property && told.iter().all(|input| input.source != source.source)
    };
    let setting = bench.sources().into_iter().find(is_setting).expect("the meter has a setting");
    let mut window = Window::open(&bench, WIDE);
    assert!(has_large_level(&window.h), "the first input has one");

    window.h.state_mut().open_at(&setting.source);
    until(&mut window.h, "the setting is shown large", |h| large(h, &setting));
    assert!(!has_large_level(&window.h), "a setting is not measured");
}
