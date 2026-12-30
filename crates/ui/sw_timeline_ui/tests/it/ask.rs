//! Lanes and spans handed to an agent (AI-29): dragged out of the timeline onto a tile, which draws before or after the
//! timeline, and from the menu of the selection.

use crate::session::TestSession;
use crate::span::right_click;
use crate::spectrogram::choose;
use crate::{SteppingClock, harness_stepped};
use egui::accesskit::Toggled;
use egui::{CursorIcon, Event, Modifiers, PointerButton, Pos2, Rect, Ui, UiBuilder, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_view::Selection;
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::{Arc, Mutex};
use sw_actors::{Actors, Settings};
use sw_agent::{Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_api_types::{TargetOwned, TrackId};
use sw_capture::{SeriesTrack, Tick, TickSpan, TrackHints};
use sw_commands::SettledTasks;
use sw_panels::carry::{self, Load};
use sw_session_host::Clock as _;
use sw_timeline_ui::TimelinePanel;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ve_widget::Widget as _;
use ve_widget::context::Context;
use ww_si::Magnitude;
use ww_tape::Element;

/// Samples a second of every lane here, and the seconds each lasts: from 0 past the window around the held time.
const RATE: u32 = 100;
const SECONDS: u32 = 20;

/// A window that shows five lanes whole.
pub(crate) const TALL: [f32; 2] = [900.0, 900.0];

pub(crate) const TILE: TileId = TileId(7);

/// The program of the agent in [TILE]: it keeps the lines put on its prompt.
#[derive(Default)]
pub(crate) struct Prompt(Mutex<Vec<String>>);

impl Prompt {
    pub(crate) fn lines(&self) -> Vec<String> {
        self.0.lock().expect("no test panicked").clone()
    }
}

impl Program for Prompt {
    fn end(&self) {}

    fn paste(&self, line: &str) -> Result<(), TellError> {
        self.0.lock().expect("no test panicked").push(line.to_owned());
        Ok(())
    }
}

/// A session with one lane per label and an agent called Claude.
pub(crate) struct Bench {
    pub(crate) commands: TestSession,
    /// The lanes' tracks with their labels.
    lanes: Vec<(TrackId, &'static str)>,
    pub(crate) prompt: Arc<Prompt>,
    /// The tile's hold on the agent.
    _shown: Shown,
}

impl Bench {
    pub(crate) fn new(labels: &[&'static str]) -> Self {
        let (commands, lanes) = session(labels);
        Self::over(commands, lanes)
    }

    /// One lane of a file, whose run is on a tape: a link to a lane alone leads to such a run. Its files lie in `dir`.
    pub(crate) fn of_file(dir: &std::path::Path) -> Self {
        let (commands, track) = crate::runs::two_files(dir);
        Self::over(commands, vec![(track, "Sound first.wav")])
    }

    /// An agent called Claude beside `lanes` of the session of `commands`.
    fn over(commands: TestSession, lanes: Vec<(TrackId, &'static str)>) -> Self {
        let seat = Seat {
            tile: TILE,
            session: commands.focused(),
            name: "Claude".to_owned(),
            preset: Preset::Claude,
            host: None,
        };
        let shown = commands.agents().sit(seat, Token::random().expect("random numbers")).expect("there is room");
        let prompt = Arc::new(Prompt::default());
        commands.agents().started(TILE, prompt.clone());
        Self { commands, lanes, prompt, _shown: shown }
    }

    pub(crate) fn track(&self, lane: usize) -> TrackId {
        self.lanes[lane].0
    }

    /// The labels of the lanes, the topmost first.
    fn shown(&self, panel: &TimelinePanel) -> Vec<&'static str> {
        let top = |track| panel.head_rect(track).expect("the lane's head is on screen").top();
        let mut lanes: Vec<_> = self.lanes.iter().map(|(track, label)| (top(*track), *label)).collect();
        lanes.sort_by(|a, b| a.0.total_cmp(&b.0));
        lanes.into_iter().map(|(_, label)| label).collect()
    }
}

/// A session with one lane per label and no agent, and the lanes' tracks.
pub(crate) fn session(labels: &[&'static str]) -> (TestSession, Vec<(TrackId, &'static str)>) {
    let clock = Arc::new(SteppingClock::new(crate::HELD_AT_NS));
    let actors = Actors::new(crate::PERSON, Settings::default(), clock.now()).expect("the person joins");
    let commands = TestSession::new(Arc::new(actors), clock);
    let lanes = (1..).zip(labels).map(|(nonce, label)| (recorded(&commands, label, nonce), *label)).collect();
    (commands, lanes)
}

/// Writes a run from session time 0 with one series called `label`: its track.
fn recorded(commands: &TestSession, label: &str, nonce: u64) -> TrackId {
    let captures = commands.captures();
    let mut capture = captures.begin(nonce).expect("a run");
    let shape = SeriesTrack {
        label,
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element: Element::I16,
        rate: NonZeroU32::new(RATE).expect("not 0"),
        scale: Magnitude::ONE,
    };
    let (track, mut series) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
    let samples: Vec<i16> = (0..RATE * SECONDS).map(|k| if k % 20 < 10 { 0 } else { 1_000 }).collect();
    series.push_samples(&samples).expect("written");
    drop(series);
    let run = capture.id();
    capture.close().expect("closed");
    let span = TickSpan::new(Tick(0), Tick(i64::from(SECONDS) * 1_000_000_000)).expect("in order");
    captures.show_over(run, &[track], (captures.clock().key(), span)).expect("shown");
    track
}

/// The timeline at the left, and at the right a tile that takes what is dropped on it, as an agent's tile does.
struct Pair {
    panel: TimelinePanel,
    cx: Context,
    calls: sw_ui_testkit::Calls,
    tasks: Arc<SettledTasks>,
    is_tile_first: bool,
    /// What was dropped on the tile.
    loads: Vec<Load>,
}

impl Pair {
    fn draw(&mut self, ui: &mut Ui) {
        let (left, right) = ui.available_rect_before_wrap().split_left_right_at_fraction(0.6);
        self.panel.logic(&self.cx);
        if self.is_tile_first {
            self.tile(ui, right);
        }
        ui.scope_builder(UiBuilder::new().id_salt("timeline").max_rect(left), |ui| {
            ui.set_min_size(ui.available_size());
            self.panel.ui(ui, &self.cx, egui::Id::unique("timeline"));
        });
        if !self.is_tile_first {
            self.tile(ui, right);
        }
    }

    fn tile(&mut self, ui: &Ui, area: Rect) {
        let Some(carried) = carry::carried(ui.ctx()).filter(|_| ui.rect_contains_pointer(area)) else {
            return;
        };
        carried.point(ui.ctx(), CursorIcon::Copy);
        if ui.input(|input| input.pointer.primary_released()) {
            self.loads.extend(carry::take(ui.ctx()));
        }
    }
}

/// The headless window of a [Pair] over the session of `bench`, the lanes drawn.
fn pair(bench: &Bench, is_tile_first: bool) -> Harness<'static, Pair> {
    let (builder, render_state) = eventfull_headless::gpu_harness();
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let mut shared = Some((bench.commands.clone().into_commands(), runtime, render_state));
    let pair = Pair {
        panel: TimelinePanel::default(),
        cx: Context::new(Box::new(())),
        calls: sw_ui_testkit::Calls::new(manual),
        tasks: Arc::clone(bench.commands.tasks()),
        is_tile_first,
        loads: Vec::new(),
    };
    let mut h = builder
        .with_context_setup(crate::fonts)
        .with_size(vec2(TALL[0], TALL[1]))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            move |ui, s: &mut Pair| {
                if let Some((commands, runtime, render_state)) = shared.take() {
                    s.cx = sw_panels::context(commands, runtime, (ui.ctx().clone(), Some(render_state)));
                    s.panel.init(&s.cx);
                }
                s.calls.settle();
                s.draw(ui);
                s.calls.settle_with(&s.tasks);
            },
            pair,
        );
    at_rest(&mut h, |pair| &pair.panel);
    h
}

/// Steps until the timeline drew what the store holds and its lanes stand still.
pub(crate) fn at_rest<S>(h: &mut Harness<'static, S>, panel: impl Fn(&S) -> &TimelinePanel) {
    for _ in 0..32 {
        h.step();
        if panel(h.state()).settled() {
            h.run_steps(60);
            return;
        }
    }
    panic!("the timeline did not settle: {:?}", panel(h.state()).error());
}

/// Presses or lets go the primary button at `at` with `modifiers` held, then a frame.
fn button<S>(h: &mut Harness<'static, S>, at: Pos2, (pressed, modifiers): (bool, Modifiers)) {
    h.event(Event::ModifiersChanged(modifiers));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers });
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.step();
}

fn click<S>(h: &mut Harness<'static, S>, at: Pos2, modifiers: Modifiers) {
    h.hover_at(at);
    button(h, at, (true, modifiers));
    button(h, at, (false, modifiers));
}

/// Moves the pointer from `from` to `to` in ten frames.
fn glide<S>(h: &mut Harness<'static, S>, from: Pos2, to: Pos2) {
    for i in 1..=10_u8 {
        h.hover_at(from + (to - from) * (f32::from(i) / 10.0));
        h.step();
    }
}

/// Presses at `from`, moves by way of `by` inside the timeline onto the tile, where the pointer must say that it takes
/// it, and lets go there.
fn drag_onto_tile(h: &mut Harness<'static, Pair>, from: Pos2, by: Pos2) {
    let tile = pos2(TALL[0] * 0.8, by.y);
    h.hover_at(from);
    button(h, from, (true, Modifiers::NONE));
    glide(h, from, by);
    glide(h, by, tile);
    assert_eq!(h.output().platform_output.cursor_icon, CursorIcon::Copy, "the pointer is the tile's");
    button(h, tile, (false, Modifiers::NONE));
    at_rest(h, |pair| &pair.panel);
}

/// The one thing dropped on the tile.
fn dropped<'h>(h: &'h Harness<'static, Pair>) -> &'h Load {
    match h.state().loads.as_slice() {
        [load] => load,
        loads => panic!("one drop: {loads:?}"),
    }
}

/// The track `load` leads to, whole.
fn whole_track(load: &Load) -> TrackId {
    match &load.what.as_ref().expect("the lane holds data").target {
        TargetOwned::Track(at) => at.track,
        other => panic!("a whole lane: {other:?}"),
    }
}

#[test]
fn a_lane_dragged_onto_a_tile_goes_over_and_stands_where_it_was() {
    for is_tile_first in [false, true] {
        let bench = Bench::new(&["A1", "A2", "A3"]);
        let mut h = pair(&bench, is_tile_first);
        let order = bench.shown(&h.state().panel);
        let (track, label) = *bench.lanes.iter().find(|(_, label)| *label == order[0]).expect("a lane");
        let head = h.state().panel.head_rect(track).expect("on screen");
        let from = head.center();
        // past its neighbour: inside the timeline this moves the lane
        drag_onto_tile(&mut h, from, from + vec2(0.0, head.height() * 1.2));

        assert_eq!(whole_track(dropped(&h)), track, "tile first: {is_tile_first}");
        let what = dropped(&h).what.as_ref().expect("the lane holds data");
        assert!(what.what.starts_with(label), "{}", what.what);
        assert_eq!(dropped(&h).aside, None, "all that was dragged went over");
        assert_eq!(bench.shown(&h.state().panel), order, "tile first: {is_tile_first}");
        assert_eq!(h.state().panel.head_rect(track), Some(head));
    }
}

#[test]
fn a_span_dragged_onto_a_tile_goes_over_and_stays_selected() {
    for is_tile_first in [false, true] {
        let bench = Bench::new(&["A1"]);
        let mut h = pair(&bench, is_tile_first);
        let lane = h.state().panel.lane_rect(bench.track(0)).expect("on screen");
        let at = |part: f32| pos2(lane.left() + lane.width() * part, lane.center().y);
        h.hover_at(at(0.3));
        button(&mut h, at(0.3), (true, Modifiers::NONE));
        glide(&mut h, at(0.3), at(0.6));
        button(&mut h, at(0.6), (false, Modifiers::NONE));
        at_rest(&mut h, |pair| &pair.panel);
        let before = selection(&h.ctx, &bench.commands);
        let range = before.range().expect("a span is selected");
        drag_onto_tile(&mut h, at(0.45), at(0.55));

        match &dropped(&h).what.as_ref().expect("the lane holds data").target {
            TargetOwned::Stretch { track, range: over } => {
                assert_eq!(track.track, bench.track(0));
                assert_eq!((over.start.raw(), over.end.raw()), (range.start().0, range.end().0), "as it was selected");
            }
            other => panic!("a span on a lane: {other:?}"),
        }
        assert_eq!(selection(&h.ctx, &bench.commands), before, "tile first: {is_tile_first}");
    }
}

#[test]
fn of_several_lanes_dragged_the_one_held_goes_over_and_that_is_told() {
    let bench = Bench::new(&["A1", "A2", "A3"]);
    let mut h = pair(&bench, false);
    let order = bench.shown(&h.state().panel);
    let head = |h: &Harness<'static, Pair>, lane: usize| {
        // under the first line, whose icon folds the lane
        h.state().panel.head_rect(bench.track(lane)).expect("on screen").center()
    };
    let (held, other) = (head(&h, 0), head(&h, 1));
    click(&mut h, other, Modifiers::NONE);
    click(&mut h, held, Modifiers::COMMAND);
    // the heads tell what the click selected from the next frame on
    h.step();
    let is_selected = |label: &str| {
        let mut heads = h.query_all_by_label(label);
        heads.any(|head| head.accesskit_node().toggled() == Some(Toggled::True))
    };
    assert_eq!(["Lane A1", "Lane A2", "Lane A3"].map(is_selected), [true, true, false], "the lanes clicked");
    drag_onto_tile(&mut h, held, held + vec2(0.0, 20.0));

    assert_eq!(whole_track(dropped(&h)), bench.track(0));
    let aside = dropped(&h).aside.as_deref().expect("the person is told that A2 stayed");
    assert!(aside.starts_with("A1 alone"), "{aside}");
    assert_eq!(bench.shown(&h.state().panel), order, "both lanes stand where they were");
}

#[test]
fn a_menu_names_the_lanes_from_the_top_and_gives_the_agent_the_keyboard() {
    let bench = Bench::new(&["A1", "A2", "A3", "A4", "A5"]);
    let mut h = harness_stepped(bench.commands.clone(), TimelinePanel::default(), (TALL, 1.0 / 60.0));
    at_rest(&mut h, |state| &state.panel);
    let first = bench.shown(&h.state().panel);
    ask_about_all(&mut h, &bench, (0.3, 0.5));

    // the topmost lane goes under the others: one of the two orders differs from that of the tracks' numbers
    let head = |h: &Harness<'static, crate::State>, label: &str| {
        let (track, _) = bench.lanes.iter().find(|(_, known)| *known == label).expect("a lane");
        h.state().panel.head_rect(*track).expect("on screen")
    };
    let from = head(&h, first[0]).center();
    let to = pos2(from.x, head(&h, first[4]).bottom());
    h.hover_at(from);
    button(&mut h, from, (true, Modifiers::NONE));
    glide(&mut h, from, to);
    button(&mut h, to, (false, Modifiers::NONE));
    at_rest(&mut h, |state| &state.panel);
    let second = bench.shown(&h.state().panel);
    assert_ne!(first, second, "the lane moved");
    // beside the span of before: a drag from its end would move that end
    ask_about_all(&mut h, &bench, (0.6, 0.8));

    let lines = bench.prompt.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    for (line, order) in lines.iter().zip([first, second]) {
        let named = format!("{}, {}, {} and 2 other lanes", order[0], order[1], order[2]);
        assert!(line.contains(&named), "{named}: {line}");
    }
}

#[test]
fn the_menu_of_a_lane_hands_it_over_whole() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let bench = Bench::of_file(dir.path());
    let mut h = harness_stepped(bench.commands.clone(), TimelinePanel::default(), (TALL, 1.0 / 60.0));
    at_rest(&mut h, |state| &state.panel);
    let head = h.state().panel.head_rect(bench.track(0)).expect("on screen");
    right_click(&mut h, head.center());
    choose(&mut h, "Ask ⏵");
    gives(&mut h, &bench, "Claude");

    let lines = bench.prompt.lines();
    assert!(matches!(lines.as_slice(), [line] if line.contains(", whole lane")), "{lines:?}");
}

/// What the views of `ctx` have selected.
pub(crate) fn selection(ctx: &egui::Context, commands: &TestSession) -> Selection {
    sw_timeline_ui::view_context(ctx, commands.captures().clock().key()).get().1.selection
}

/// Selects the span from `start` to `end`, parts of the lanes' width, of every lane and hands it to the agent from the
/// selection's menu.
fn ask_about_all(h: &mut Harness<'static, crate::State>, bench: &Bench, (start, end): (f32, f32)) {
    let lane = h.state().panel.lane_rect(bench.track(0)).expect("on screen");
    let at = |part: f32| pos2(lane.left() + lane.width() * part, lane.center().y);
    crate::comments::drag(h, at(start), at(end));
    let range = selection(&h.ctx, &bench.commands).range().expect("a span is selected");
    assert!(range.start() < range.end(), "a span, no instant: {range:?}");
    let context = sw_timeline_ui::view_context(&h.ctx, bench.commands.captures().clock().key());
    let tracks: Vec<TrackId> = bench.lanes.iter().map(|(track, _)| *track).collect();
    context.update(|shared| shared.selection = Selection::range_on(range, tracks)).expect("selected");
    h.run_steps(2);
    right_click(h, at(f32::midpoint(start, end)));
    assert!(h.query_by_label("Analyse span").is_some(), "the menu of the selection is open");
    gives(h, bench, "Send to Claude");
}

/// Chooses the agent's `entry` in the menu that is open: it gets a line, and its tile the keyboard.
pub(crate) fn gives(h: &mut Harness<'static, crate::State>, bench: &Bench, entry: &str) {
    let before = bench.prompt.lines().len();
    h.get_by_label(entry).click();
    for _ in 0..4 {
        h.step();
        if bench.prompt.lines().len() > before {
            assert!(carry::takes_keys(&h.ctx, TILE), "the person goes on typing at the agent");
            h.run_steps(2);
            return;
        }
    }
    panic!("the agent got no line; the notices: {:?}", notices(&h.ctx));
}

/// What the notices of the window of `ctx` say.
fn notices(ctx: &egui::Context) -> Vec<String> {
    let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| sw_panels::notice::show(ui.ctx()));
    drawn.textures_delta.clear();
    let nodes = drawn.platform_output.accesskit_update.map(|update| update.nodes).unwrap_or_default();
    nodes.iter().filter_map(|(_, node)| node.value().or(node.label()).map(str::to_owned)).collect()
}
