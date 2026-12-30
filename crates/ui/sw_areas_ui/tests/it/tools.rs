//! The tools: the first drag anywhere, what gives a tool back, and the keys with the focus in a terminal, a text field, a
//! timeline and nowhere.

use egui::{Event, Id, Key, Modifiers, Pos2, Sense, Ui, ViewportId, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_across::{Across, WindowId};
use sw_areas_ui::tools::{self, WindowTool};
use ve_basics::actions::{Actions, KeyGrab};
use ve_picture::{Drawn, Ended, Outline, Tool, armed_tool};

use crate::{click, drag};

/// A line across the window's button.
const LINE: [Pos2; 3] = [pos2(50.0, 60.0), pos2(200.0, 70.0), pos2(300.0, 200.0)];

/// What has the keyboard in a test's window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    Nowhere,
    /// Keeps the keys as a terminal does.
    Terminal,
    TextField,
    /// Takes keys and clicks but keeps no chord, as a timeline.
    Timeline,
}

/// A window with a widget of each kind over a large button.
struct Window {
    focus: Focus,
    has_timeline: bool,
    text: String,
    clicks: u32,
    /// The key presses the terminal saw.
    seen: Vec<(Modifiers, Key)>,
    ends: Vec<Ended>,
}

fn window(focus: Focus) -> Harness<'static, Window> {
    let state = Window {
        focus,
        has_timeline: true,
        text: String::new(),
        clicks: 0,
        seen: Vec::new(),
        ends: Vec::new(),
    };
    let mut h = Harness::builder()
        .with_context_setup(ve_theme::setup)
        .with_size(vec2(400.0, 300.0))
        .build_ui_state(draw, state);
    // the focus is given in the first frame and known from the next one on
    h.run_steps(3);
    h
}

fn draw(ui: &mut Ui, s: &mut Window) {
    if let Some(ended) = ve_picture::tool_ended(ui.ctx()) {
        tools::ended(ui.ctx(), &ended);
        s.ends.push(ended);
    }
    let field = ui.text_edit_singleline(&mut s.text);
    ui.ctx().accesskit_node_builder(field.id, |node| node.set_label("Text"));
    let [terminal, timeline] = ["terminal", "timeline"].map(|name| {
        let (rect, _) = ui.allocate_exact_size(vec2(100.0, 10.0), Sense::hover());
        ui.interact(rect, Id::unique(name), Sense::click())
    });
    KeyGrab::new(&[]).declare(&terminal);
    let button = egui::Button::new("All").min_size(ui.available_size());
    s.clicks += u32::from(ui.add(button).clicked());
    match s.focus {
        Focus::Nowhere => {}
        Focus::Terminal => terminal.request_focus(),
        Focus::TextField => field.request_focus(),
        Focus::Timeline => timeline.request_focus(),
    }
    if s.focus == Focus::Terminal {
        s.seen.extend(ui.input(|input| {
            let press = |event: &Event| match event {
                Event::Key { key, pressed: true, modifiers, .. } => Some((*modifiers, *key)),
                _ => None,
            };
            input.events.iter().filter_map(press).collect::<Vec<_>>()
        }));
    }
    // last, as an OS window without a shell calls it
    tools::keys(ui.ctx(), s.has_timeline);
    sw_panels::notice::show(ui.ctx());
}

/// Presses Alt and the digit, which types it too: the desktop sends both in one frame.
fn alt(h: &mut Harness<'_, Window>, key: Key, text: &str) {
    let press = |pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::ALT,
    };
    h.event(Event::ModifiersChanged(Modifiers::ALT));
    h.step();
    h.input_mut().events.extend([press(true), Event::Text(text.to_owned())]);
    h.step();
    h.input_mut().events.push(press(false));
    h.step();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(2);
}

fn last_key(h: &mut Harness<'_, Window>) {
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::L);
    h.run_steps(2);
}

const DIGITS: [(Key, &str, WindowTool); 3] = [
    (Key::Num2, "2", WindowTool::Rectangle),
    (Key::Num3, "3", WindowTool::Lasso),
    (Key::Num4, "4", WindowTool::Stroke),
];

#[test]
fn alt_and_a_digit_takes_its_tool_and_types_nothing() {
    for focus in [Focus::Nowhere, Focus::TextField, Focus::Timeline] {
        for (key, text, tool) in DIGITS {
            let mut h = window(focus);
            alt(&mut h, key, text);
            assert_eq!(armed_tool(&h.ctx), tool.drawn(), "{focus:?}: {key:?} arms its tool");
            assert_eq!(tools::picked(&h.ctx), tool);
            assert_eq!(h.state().text, "", "{focus:?}: {key:?} types nothing");
        }
    }
}

#[test]
fn a_terminal_keeps_alt_and_a_digit() {
    for (key, text, _) in DIGITS {
        let mut h = window(Focus::Terminal);
        alt(&mut h, key, text);
        assert_eq!(armed_tool(&h.ctx), None, "{key:?} is the terminal's");
        assert_eq!(tools::picked(&h.ctx), WindowTool::Range);
        assert!(h.state().seen.contains(&(Modifiers::ALT, key)), "it got {key:?}: {:?}", h.state().seen);
    }
}

#[test]
fn ctrl_shift_l_takes_the_last_tool_wherever_the_focus_is() {
    for focus in [Focus::Nowhere, Focus::Terminal, Focus::TextField, Focus::Timeline] {
        let mut h = window(focus);
        last_key(&mut h);
        assert_eq!(armed_tool(&h.ctx), WindowTool::Lasso.drawn(), "{focus:?}: the lasso before any tool was taken");
        assert!(h.state().seen.iter().all(|(_, key)| *key != Key::L), "{focus:?}: no widget sees the key");

        tools::take(&h.ctx, WindowTool::Stroke, true).expect("the stroke is never off");
        tools::take(&h.ctx, WindowTool::Range, true).expect("there is a timeline");
        h.run_steps(2);
        last_key(&mut h);
        assert_eq!(armed_tool(&h.ctx), WindowTool::Stroke.drawn(), "{focus:?}: the last that draws, not the time range");
        assert_eq!(h.state().text, "", "{focus:?}: nothing is typed");
    }
}

#[test]
fn the_first_drag_draws_over_a_widget_and_the_tool_stays() {
    let mut h = window(Focus::Nowhere);
    tools::take(&h.ctx, WindowTool::Rectangle, false).expect("a rectangle needs no timeline");
    assert!(tools::is_fresh(&h.ctx));
    h.step();
    drag(&mut h, &LINE);
    h.step();
    assert!(matches!(h.state().ends.as_slice(), [Ended::Drawn(_)]), "drawn once: {:?}", h.state().ends);
    assert_eq!(h.state().clicks, 0, "the button under it was not pressed");
    assert_eq!(armed_tool(&h.ctx), None, "the next drag is the window's again");
    assert_eq!(tools::picked(&h.ctx), WindowTool::Rectangle, "the timelines keep the tool");
    assert!(!tools::is_fresh(&h.ctx), "it was used");
    click(&mut h, LINE[1]);
    assert_eq!(h.state().clicks, 1, "a click presses the button again");
}

#[test]
fn esc_and_a_click_give_back_the_tool_before_the_first() {
    for by_click in [false, true] {
        let mut h = window(Focus::Nowhere);
        tools::take(&h.ctx, WindowTool::Stroke, false).expect("never off");
        h.step();
        drag(&mut h, &LINE);
        h.step();
        // two tools in a row: the one before both comes back
        tools::take(&h.ctx, WindowTool::Lasso, false).expect("never off");
        tools::take(&h.ctx, WindowTool::Rectangle, false).expect("never off");
        h.step();
        if by_click {
            click(&mut h, LINE[1]);
        } else {
            h.key_press(Key::Escape);
        }
        h.run_steps(2);
        assert_eq!(armed_tool(&h.ctx), None);
        assert_eq!(tools::picked(&h.ctx), WindowTool::Stroke, "by a click: {by_click}");
        assert!(!tools::is_fresh(&h.ctx), "a tool given back opens no menu");
        assert_eq!(h.state().clicks, 0, "the click only gave the tool back");
    }
}

#[test]
fn the_time_range_gives_an_armed_tool_back() {
    let h = window(Focus::Nowhere);
    tools::take(&h.ctx, WindowTool::Lasso, true).expect("never off");
    tools::take(&h.ctx, WindowTool::Range, true).expect("there is a timeline");
    assert_eq!(armed_tool(&h.ctx), None);
    assert_eq!(tools::picked(&h.ctx), WindowTool::Range);
    assert!(tools::is_fresh(&h.ctx), "the first range drawn opens the menu");
    tools::used(&h.ctx);
    assert!(!tools::is_fresh(&h.ctx));
}

#[test]
fn without_a_timeline_the_time_range_is_refused_with_its_reason() {
    let mut h = window(Focus::Nowhere);
    let why = WindowTool::Range.off(false).expect("it needs a timeline");
    tools::take(&h.ctx, WindowTool::Lasso, false).expect("never off");
    assert_eq!(tools::take(&h.ctx, WindowTool::Range, false), Err(why));
    assert_eq!(armed_tool(&h.ctx), WindowTool::Lasso.drawn(), "nothing changed");

    h.state_mut().has_timeline = false;
    alt(&mut h, Key::Num1, "1");
    assert!(h.query_by_label_contains(why).is_some(), "the key says why");
    assert_eq!(tools::picked(&h.ctx), WindowTool::Lasso);
}

#[test]
fn a_window_keeps_its_own_tool() {
    let ctx = egui::Context::default();
    let other = ViewportId::from_hash_of("other");
    let run = |window: ViewportId, with: &mut dyn FnMut(&egui::Context)| {
        let mut input = egui::RawInput { viewport_id: window, ..egui::RawInput::default() };
        for id in [ViewportId::ROOT, other] {
            input.viewports.entry(id).or_default();
        }
        ctx.run_ui(input, |ui| with(ui.ctx())).drop_without_applying_deltas();
    };
    run(ViewportId::ROOT, &mut |ctx| tools::take(ctx, WindowTool::Lasso, true).expect("never off"));
    // the tool armed in the first window is given back to it as the second takes one
    run(other, &mut |ctx| tools::take(ctx, WindowTool::Stroke, true).expect("never off"));
    run(ViewportId::ROOT, &mut |ctx| assert_eq!(tools::picked(ctx), WindowTool::Range));
    run(other, &mut |ctx| assert_eq!(tools::picked(ctx), WindowTool::Stroke));
}

#[test]
fn the_film_tool_is_taken_by_its_key_and_ends_with_the_tool_before() {
    let mut h = window(Focus::Nowhere);
    tools::take(&h.ctx, WindowTool::Lasso, false).expect("never off");
    alt(&mut h, Key::Num5, "5");
    assert_eq!(tools::picked(&h.ctx), WindowTool::Film);
    assert_eq!(tools::filming(&h.ctx), Some(WindowId::of(&h.ctx)));
    assert_eq!(armed_tool(&h.ctx), None, "the lasso is given back: the film tool takes the pointer itself");
    tools::end_film(&h.ctx);
    assert_eq!(tools::filming(&h.ctx), None);
    assert_eq!(tools::picked(&h.ctx), WindowTool::Range, "the one before both");
    tools::end_film(&h.ctx);
    assert_eq!(tools::picked(&h.ctx), WindowTool::Range, "a second end changes nothing");
}

#[test]
fn another_tool_ends_the_film_tool() {
    let mut h = window(Focus::Nowhere);
    tools::take(&h.ctx, WindowTool::Film, false).expect("it needs no timeline");
    tools::take(&h.ctx, WindowTool::Rectangle, false).expect("never off");
    assert_eq!(tools::filming(&h.ctx), None, "one tool at a time");
    h.step();
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(tools::picked(&h.ctx), WindowTool::Range, "the one before the first");
}

/// The first drawing opens the menu also in a window the tool was not taken in; a later one does not.
#[test]
fn a_tool_taken_in_one_window_is_fresh_for_a_drawing_in_another() {
    let across = Across::default();
    let [main, other] = [egui::Context::default(), egui::Context::default()];
    let _joined = [&main, &other].map(|ctx| across.join(ctx));
    let drawn = || {
        let outline = Outline::new(ViewportId::ROOT, Tool::Lasso, &LINE).expect("long enough");
        Ended::Drawn(Drawn { outline, by: None })
    };
    tools::take(&main, WindowTool::Lasso, false).expect("never off");
    assert!(tools::ended(&other, &drawn()), "the first since it was taken");
    assert!(!tools::is_fresh(&main), "it was used");
    assert_eq!(tools::picked(&main), WindowTool::Lasso, "the window it was taken in keeps it");
    assert!(!tools::ended(&other, &drawn()), "the second opens no menu");

    // the time range is never armed: a drawing of a shape does not use it
    tools::take(&main, WindowTool::Range, true).expect("there is a timeline");
    assert!(!tools::ended(&other, &drawn()));
    assert!(tools::is_fresh(&main), "the time range is still unused");
}

#[test]
fn the_edit_menu_ticks_the_tool_and_says_why_one_is_off() {
    let ctx = egui::Context::default();
    let mut actions = Actions::from_list(tools::actions());
    assert_eq!(tools::fire(&ctx, tools::STROKE, false), Ok(true));
    assert_eq!(tools::fire(&ctx, "edit.agents", false), Ok(false), "another part's action");
    tools::tell(&ctx, &mut actions, false);
    let state = |id: &str| actions.get(id).map(|state| (state.enabled, state.checked));
    assert_eq!(state(tools::STROKE), Some((Ok(()), Some(true))));
    assert_eq!(state(tools::LASSO), Some((Ok(()), Some(false))));
    let why = WindowTool::Range.off(false).expect("it needs a timeline");
    assert_eq!(state(tools::RANGE), Some((Err(why), Some(false))));
    assert_eq!(tools::fire(&ctx, tools::RANGE, false), Err(why));
}
