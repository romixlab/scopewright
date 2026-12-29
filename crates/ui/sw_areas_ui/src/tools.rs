//! The drawing tools of a window, one set for the whole window (PLAT-79).
//!
//! Each window has a tool picked: what a drag over its timelines draws. A tool that draws a shape is armed as it is
//! [taken](take): the next drag draws it anywhere in any window, over a widget too. Then it stays the timelines' tool.
//! Esc or a click without a drag gives it back, and the window has the tool it had before ([ended]).
//!
//! The film tool is one more (PLAT-82). It takes a click as well as a drag and tells what lies under the pointer, so it is
//! not armed here: `sw_video_ui` takes the pointer while [filming] says it is taken, and [end_film] gives it back.
//!
//! The buttons, the Edit menu and the keys all come to [take]. The app's shell binds the keys of [actions]; an OS window
//! without a shell gets the same ones, under the same rules, from [keys].

use std::borrow::Cow;
use std::collections::HashMap;

use egui::{Context, Event, FullOutput, Id, Ui, ViewportId};
use sw_across::{Across, WindowId};
use ve_basics::actions::{Action, Actions};
use ve_picture::{Arm, Ended, Tool};

/// *Edit → Select a time range*.
pub const RANGE: &str = "edit.tool.range";
/// *Edit → Draw a rectangle*.
pub const RECTANGLE: &str = "edit.tool.rectangle";
/// *Edit → Draw a lasso*.
pub const LASSO: &str = "edit.tool.lasso";
/// *Edit → Draw a free stroke*.
pub const STROKE: &str = "edit.tool.stroke";
/// *Edit → Record video*.
pub const FILM: &str = "edit.tool.film";
/// *Edit → Draw with the last tool*.
pub const LAST: &str = "edit.tool.last";

/// Most windows whose tool is kept: past it the one that took a tool longest ago has the time range again.
const WINDOWS_MAX: usize = 64;

/// The title of the notice about a key whose tool is off.
const NOT_TAKEN: &str = "The tool was not taken";

/// What a drag draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WindowTool {
    /// A range of time, over a timeline alone.
    #[default]
    Range,
    /// A rectangle.
    Rectangle,
    /// A closed outline drawn free hand.
    Lasso,
    /// A free line.
    Stroke,
    /// Nothing: the next click or drag says what is filmed.
    Film,
}

/// Why no window of a browser films.
const NO_FILM: &str = "Only the desktop app makes videos";

impl WindowTool {
    /// The tools that select, in the order the bar shows them; [Self::Film] stands after them.
    pub const ALL: [Self; 4] = [Self::Range, Self::Rectangle, Self::Lasso, Self::Stroke];

    /// Its name.
    pub fn title(self) -> &'static str {
        match self {
            Self::Range => "Time range",
            Self::Rectangle => "Rectangle",
            Self::Lasso => "Lasso",
            Self::Stroke => "Free stroke",
            Self::Film => "Video",
        }
    }

    /// Every tool, those that select first.
    fn every() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().chain([Self::Film])
    }

    /// The tool that draws it anywhere in the window; `None` for the time range, which a timeline draws, and for the film
    /// tool, which draws nothing that stays.
    pub fn drawn(self) -> Option<Tool> {
        match self {
            Self::Range | Self::Film => None,
            Self::Rectangle => Some(Tool::Rectangle),
            Self::Lasso => Some(Tool::Lasso),
            Self::Stroke => Some(Tool::Stroke),
        }
    }

    /// What the window says at its top until the person draws; none for a tool that is not armed.
    fn hint(self) -> &'static str {
        match self {
            Self::Range | Self::Film => "",
            Self::Rectangle => "Draw a rectangle around anything. Esc cancels",
            Self::Lasso => "Draw around anything. Esc cancels",
            Self::Stroke => "Draw a line over anything. Esc cancels",
        }
    }

    /// The Edit menu's action that takes it.
    fn action(self) -> &'static str {
        match self {
            Self::Range => RANGE,
            Self::Rectangle => RECTANGLE,
            Self::Lasso => LASSO,
            Self::Stroke => STROKE,
            Self::Film => FILM,
        }
    }

    /// Why it cannot be taken in a window that shows a timeline or, with `has_timeline` false, none.
    pub fn off(self, has_timeline: bool) -> Option<&'static str> {
        match self {
            Self::Range if !has_timeline => Some("The time range needs a timeline, and this window shows none"),
            Self::Film if cfg!(target_arch = "wasm32") => Some(NO_FILM),
            _ => None,
        }
    }
}

/// The tool of a window.
#[derive(Debug, Clone, Copy)]
struct Picked {
    window: WindowId,
    tool: WindowTool,
    /// Taken, and nothing drawn with it yet.
    fresh: bool,
}

/// What the windows of the app share about their tools.
#[derive(Debug, Default)]
struct Tools {
    /// The windows that took a tool, the latest last; the others have the time range.
    picked: Vec<Picked>,
    /// The tool taken last of those that draw a shape.
    last: Option<WindowTool>,
    /// The window that took the film tool, with the tool it had before, while it is taken.
    film: Option<Before>,
}

impl Tools {
    fn of(&self, window: WindowId) -> Option<&Picked> {
        self.picked.iter().find(|picked| picked.window == window)
    }

    fn pick(&mut self, picked: Picked) {
        self.picked.retain(|other| other.window != picked.window);
        if self.picked.len() >= WINDOWS_MAX {
            self.picked.remove(0);
        }
        self.picked.push(picked);
    }
}

/// The tool a window had before one was armed: it comes back with the armed one given back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Before {
    window: WindowId,
    tool: WindowTool,
}

/// The tool of the window `ctx` draws: what a drag over its timelines draws.
pub fn picked(ctx: &Context) -> WindowTool {
    let here = WindowId::of(ctx);
    Across::of(ctx).with(|tools: &mut Tools| tools.of(here).map_or(WindowTool::default(), |picked| picked.tool))
}

/// Whether the window's tool was taken and nothing was drawn with it yet. The first selection drawn after a tool was
/// taken opens the menu by itself; later ones do not. A drawing of the armed tool may be made in another window than this
/// one: [ended] answers for it.
pub fn is_fresh(ctx: &Context) -> bool {
    let here = WindowId::of(ctx);
    Across::of(ctx).with(|tools: &mut Tools| tools.of(here).is_some_and(|picked| picked.fresh))
}

/// Something was drawn with the window's tool, such as a selection on a timeline: it is no longer [fresh](is_fresh).
pub fn used(ctx: &Context) {
    let here = WindowId::of(ctx);
    Across::of(ctx).with(|tools: &mut Tools| {
        for picked in tools.picked.iter_mut().filter(|picked| picked.window == here) {
            picked.fresh = false;
        }
    });
}

/// Takes `tool` for the window `ctx` draws, which shows a timeline or, with `has_timeline` false, none. A tool that draws
/// a shape is armed for the next drag, in any window.
///
/// # Errors
///
/// Why the tool is off in this window; nothing changes then.
pub fn take(ctx: &Context, tool: WindowTool, has_timeline: bool) -> Result<(), &'static str> {
    if let Some(why) = tool.off(has_timeline) {
        return Err(why);
    }
    let here = WindowId::of(ctx);
    let mut before = Before { window: here, tool: picked(ctx) };
    let armed = ve_picture::give_tool_back(ctx).and_then(|given| given.before::<Before>());
    match armed.or_else(|| take_film(ctx)) {
        // one tool after another: Esc goes back to the one before the first
        Some(first) if first.window == here => before = first,
        Some(other) => restore(ctx, other),
        None => {}
    }
    if let Some(drawn) = tool.drawn() {
        ve_picture::arm_tool(ctx, Arm::new(drawn, tool.hint()).by(Id::unique(tool.action())).before(before));
    }
    Across::of(ctx).with(|tools: &mut Tools| {
        tools.pick(Picked { window: here, tool, fresh: true });
        if tool.drawn().is_some() {
            tools.last = Some(tool);
        }
        tools.film = (tool == WindowTool::Film).then_some(before);
    });
    if tool == WindowTool::Film {
        // the click may fall in any window
        Across::of(ctx).wake_all();
    }
    ctx.request_repaint();
    Ok(())
}

/// The window the film tool is taken in, for the windows to light up what the next click films.
pub fn filming(ctx: &Context) -> Option<WindowId> {
    Across::of(ctx).with(|tools: &mut Tools| tools.film.map(|before| before.window))
}

/// Gives the film tool back, once something is filmed or the person gave it up: its window has the tool it had before.
pub fn end_film(ctx: &Context) {
    if let Some(before) = take_film(ctx) {
        restore(ctx, before);
        // no window lights anything up any more
        Across::of(ctx).wake_all();
    }
}

/// The window the film tool was taken in and the tool it had before, taken out.
fn take_film(ctx: &Context) -> Option<Before> {
    Across::of(ctx).with(|tools: &mut Tools| tools.film.take())
}

/// The tool [take_last] takes: the last one taken that draws a shape, the lasso at first.
pub fn last(ctx: &Context) -> WindowTool {
    Across::of(ctx).with(|tools: &mut Tools| tools.last.unwrap_or(WindowTool::Lasso))
}

/// Takes the last tool that draws a shape again; it works in every window.
///
/// # Errors
///
/// As [take]; a tool that draws a shape is never off.
pub fn take_last(ctx: &Context) -> Result<(), &'static str> {
    take(ctx, last(ctx), false)
}

/// Follows how the armed tool ended ([ve_picture::tool_ended]), whichever window tells it: drawn, it stays the tool of the
/// window it was taken in; given back, that window has the tool it had before.
///
/// Whether it was the first drawing since the tool was taken, in whatever window: its menu opens by itself then.
pub fn ended(ctx: &Context, ended: &Ended) -> bool {
    match ended {
        Ended::Drawn(_) => Across::of(ctx).with(|tools: &mut Tools| {
            // one tool is armed at a time, so the drawing used it, in whatever window it was taken
            let mut is_first = false;
            for picked in tools.picked.iter_mut().filter(|picked| picked.tool != WindowTool::Range) {
                is_first |= core::mem::replace(&mut picked.fresh, false);
            }
            is_first
        }),
        Ended::GivenBack(given) => {
            if let Some(before) = given.before::<Before>() {
                restore(ctx, before);
            }
            false
        }
    }
}

/// Gives the window of `before` the tool it had.
fn restore(ctx: &Context, before: Before) {
    let across = Across::of(ctx);
    across.with(|tools: &mut Tools| tools.pick(Picked { window: before.window, tool: before.tool, fresh: false }));
    across.wake_window(before.window);
    ctx.request_repaint();
}

/// The Edit menu's actions of the tools, with their keys.
pub fn actions() -> [Action; 6] {
    [
        Action::new(RANGE, "Select a time range")
            .group("Edit")
            .order(1)
            .icon("arrows-horizontal")
            .keys(&["Alt+1"])
            .toggle()
            .help("A drag over a timeline selects a stretch of time"),
        Action::new(RECTANGLE, "Draw a rectangle")
            .group("Edit")
            .order(2)
            .icon("selection")
            .keys(&["Alt+2"])
            .toggle()
            .help("The next drag draws a rectangle anywhere in the app: comment on it, send it to an agent or report it"),
        Action::new(LASSO, "Draw a lasso")
            .group("Edit")
            .order(3)
            .icon("lasso")
            .keys(&["Alt+3"])
            .toggle()
            .help("The next drag draws an outline around anything in the app: comment on it, send it to an agent or report it"),
        Action::new(STROKE, "Draw a free stroke")
            .group("Edit")
            .order(4)
            .icon("scribble")
            .keys(&["Alt+4"])
            .toggle()
            .help("The next drag draws a line over anything in the app: comment on it, send it to an agent or report it"),
        Action::new(FILM, "Record video")
            .group("Edit")
            .order(5)
            .icon("video-camera")
            .keys(&["Alt+5"])
            .toggle()
            .help("The next click films a tile or a lane, a drag an area. While your video runs, it stops it"),
        Action::new(LAST, "Draw with the last tool")
            .group("Edit")
            .order(6)
            .icon("pencil-simple")
            .keys(&["Ctrl+Shift+L"])
            .help("Takes the rectangle, lasso or stroke used last. The key works in a terminal too"),
    ]
}

/// Ticks the window's tool among `actions`, which hold [actions], and turns off those the window cannot take.
pub fn tell(ctx: &Context, actions: &mut Actions, has_timeline: bool) {
    let picked = picked(ctx);
    for tool in WindowTool::every() {
        let can = tool.off(has_timeline).map_or(Ok(()), |why| Err(Cow::Borrowed(why)));
        // spirit-level: allow(ui-disabled-without-reason) set_enabled's Err is the reason the menu shows
        actions.set_enabled(tool.action(), can);
        actions.set_checked(tool.action(), tool == picked);
    }
}

/// Follows the fired action `id`; whether it was one of [actions].
///
/// # Errors
///
/// As [take].
pub fn fire(ctx: &Context, id: &str, has_timeline: bool) -> Result<bool, &'static str> {
    if id == LAST {
        take_last(ctx)?;
        return Ok(true);
    }
    match WindowTool::every().find(|tool| tool.action() == id) {
        Some(tool) => take(ctx, tool, has_timeline).map(|()| true),
        None => Ok(false),
    }
}

/// The keys of [actions] in an OS window without a shell, once in each of its frames, before or after its widgets: a
/// press is taken out of the input at the start of the frame, so no widget sees it.
///
/// The focus decides as it does in the shell: a terminal keeps Alt+1 to Alt+5 and lets Ctrl+Shift+L through; a text field
/// keeps neither, and nothing is typed.
pub fn keys(ctx: &Context, has_timeline: bool) {
    let window = ctx.viewport_id();
    let fired = ctx.plugin_or_default::<Keys>().lock().windows.insert(window, Vec::new());
    let Some(fired) = fired else {
        // the first frame: from the next one on the focus is known as the keys were pressed
        Actions::from_list(actions()).attach(ctx);
        return;
    };
    for id in fired {
        if let Err(why) = fire(ctx, id, has_timeline) {
            sw_panels::notice::raise(ctx, NOT_TAKEN, why);
        }
    }
}

/// Takes the tools' keys at the start of a frame, in the windows that asked for it with [keys].
#[derive(Default)]
struct Keys {
    /// Each window with the actions its keys fired in this frame.
    windows: HashMap<ViewportId, Vec<&'static str>>,
}

impl egui::Plugin for Keys {
    fn debug_name(&self) -> &'static str {
        "sw_areas_ui::tools keys"
    }

    fn on_begin_pass(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx();
        let Some(fired) = self.windows.get_mut(&ctx.viewport_id()) else {
            return;
        };
        let is_press = |event: &Event| matches!(event, Event::Key { pressed: true, .. });
        if !ctx.input(|input| input.events.iter().any(is_press)) {
            return;
        }
        // made for the frame: no tool's key repeats, so nothing is kept from one frame to the next
        let mut actions = Actions::from_list(actions());
        let refused = actions.handle_input(ctx);
        debug_assert!(refused.is_empty(), "no action is off here, [fire] says why a tool is: {refused:?}");
        fired.extend(actions.take_fired().into_iter().map(|action| action.id));
    }

    fn output_hook(&mut self, _ctx: &Context, output: &mut FullOutput) {
        self.windows.retain(|window, _| output.viewport_output.contains_key(window));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_time_range_needs_a_timeline() {
        let off: Vec<_> = WindowTool::ALL.into_iter().filter(|tool| tool.off(false).is_some()).collect();
        assert_eq!(off, [WindowTool::Range]);
        assert!(WindowTool::ALL.iter().all(|tool| tool.off(true).is_none()), "with a timeline each can be taken");
        let drawn = WindowTool::ALL.iter().filter(|tool| tool.drawn().is_some()).count();
        assert_eq!(drawn, 3, "the others are drawn anywhere");
    }

    #[test]
    fn an_action_takes_each_tool_and_the_keys_are_all_bound() {
        let actions = Actions::from_list(actions());
        assert_eq!(actions.problems().count(), 0, "every key parses and none is bound twice");
        for tool in WindowTool::every() {
            assert!(actions.get(tool.action()).is_some_and(|state| state.keys.len() == 1), "{tool:?} has its key");
        }
        assert!(actions.get(LAST).is_some_and(|state| state.keys.len() == 1), "the last tool has its key");
    }

    #[test]
    fn the_windows_kept_are_bounded_and_the_latest_stays() {
        let mut tools = Tools::default();
        let ctx = egui::Context::default();
        let window = |n: usize| WindowId::at(&ctx, egui::ViewportId::from_hash_of(n));
        for n in 0..=WINDOWS_MAX {
            tools.pick(Picked { window: window(n), tool: WindowTool::Lasso, fresh: true });
        }
        assert_eq!(tools.picked.len(), WINDOWS_MAX);
        assert!(tools.of(window(0)).is_none(), "the oldest went");
        assert!(tools.of(window(WINDOWS_MAX)).is_some(), "the latest stays");
    }
}
