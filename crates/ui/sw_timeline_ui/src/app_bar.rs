//! The window's only timeline puts its readout bar in the app's bottom bar (TL-233), and one set of drawing tools there
//! serves the whole window (PLAT-79).
//!
//! The timeline's own bar holds the transport and the cursor readout at its left and the selection's chip and the
//! window's width at its right. While a window shows one timeline, the app's bar holds the readout at its left and the
//! chip and the width at its right instead, and the timeline hides its own bar; the app's transport (module
//! `transport`) stands for the timeline's. While it shows two or more, each keeps its
//! own. The window's bar and its timelines meet in egui's data, per viewport, as both belong to the window: each frame the window takes the
//! timelines the frame before showed ([app_bar]), each timeline shown says so and gives its parts ([Hosting]), and a
//! click on the app bar's copy comes back to the timeline as an ask.
//!
//! The tools are the window's ([sw_areas_ui::tools]), with any number of timelines: [window_tools] draws their one set
//! of buttons, and each timeline is given the window's tool every frame. In an OS window without an app bar each
//! timeline has the buttons in its own bar, and a click there takes the tool for the window too.

use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::Timeline;
use eventfull_timeline::window::bar::{BarAsk, BarParts};
use eventfull_timeline::window::tools::ToolButtons;
use eventfull_view::shape::SelectTool;
use sw_areas_ui::tools::{self, WindowTool};
use ve_theme::Tip;

/// The longest the readout's slot in the app's bar gets; the fields drop by rank to fit it.
const READOUT_MAX_PX: f32 = 520.0;
/// What the readout's slot says on hover.
const READOUT_HOVER: &str = "The timeline's cursor time; with a selection, its extent and rate, then its start and end";

/// The title of the notice about a tool that could not be taken.
const NOT_TAKEN: &str = "The tool was not taken";
/// What eventfull keeps the ids of its tool buttons under, each with its place in [SelectTool::ALL].
const BUTTONS_SALT: &str = "eventfull-select-tool";

/// The timelines a frame showed in a viewport.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Shown {
    /// None.
    #[default]
    None,
    /// One, by its widget's id.
    One(egui::Id),
    /// Two or more.
    Many,
}

impl Shown {
    /// The timeline shown alone.
    fn alone(self) -> Option<egui::Id> {
        match self {
            Self::One(id) => Some(id),
            Self::None | Self::Many => None,
        }
    }

    /// `self` with the timeline `id` shown too.
    fn and(self, id: egui::Id) -> Self {
        match self {
            Self::None => Self::One(id),
            Self::One(one) if one == id => self,
            Self::One(_) | Self::Many => Self::Many,
        }
    }
}

/// What a viewport's app bar and its timelines share.
#[derive(Debug, Clone, Default)]
struct Shared {
    /// The timelines shown in this frame so far.
    showing: Shown,
    /// The timeline whose bar the app's bar holds this frame.
    hosted: Option<egui::Id>,
    /// The parts each timeline gave last, the last one's kept.
    parts: Option<(egui::Id, BarParts)>,
    /// What a click on the app bar's copy asked this frame.
    ask: BarAsk,
    /// The pass a timeline was last shown in.
    timeline_pass: Option<u64>,
    /// The pass the window's own tools were last drawn in.
    tools_pass: Option<u64>,
}

impl Shared {
    /// The timeline shown alone so far, with its parts: the one whose bar the app's bar holds.
    fn to_host(&self) -> Option<&(egui::Id, BarParts)> {
        self.parts.as_ref().filter(|(id, _)| Some(*id) == self.showing.alone())
    }
}

/// The key of the shared state of the viewport `ctx` draws.
fn key(ctx: &egui::Context) -> egui::Id {
    egui::Id::unique("sw_timeline_ui::app_bar").with(ctx.viewport_id())
}

/// Reads and changes the shared state of the viewport `ctx` draws.
fn shared<R>(ctx: &egui::Context, f: impl FnOnce(&mut Shared) -> R) -> R {
    let key = key(ctx);
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Shared>(key)))
}

/// Whether `last` is the pass `ctx` draws or the one before it: what is drawn later in a pass is known from the one before.
fn is_recent(ctx: &egui::Context, last: Option<u64>) -> bool {
    last.is_some_and(|last| last + 1 >= ctx.cumulative_pass_nr())
}

/// Whether the window `ctx` draws shows a timeline: the time range is drawn on one alone.
pub fn has_timeline(ctx: &egui::Context) -> bool {
    let last = shared(ctx, |s| s.timeline_pass);
    is_recent(ctx, last)
}

/// The timelines' name of `tool`.
fn select_tool(tool: WindowTool) -> SelectTool {
    match tool {
        // a film's area is dragged by the window: no lane draws for it
        WindowTool::Range | WindowTool::Film => SelectTool::Range,
        WindowTool::Rectangle => SelectTool::Rect,
        WindowTool::Lasso => SelectTool::Lasso,
        WindowTool::Stroke => SelectTool::Stroke,
    }
}

/// The window's name of the timelines' `tool`.
fn window_tool(tool: SelectTool) -> WindowTool {
    match tool {
        SelectTool::Range => WindowTool::Range,
        SelectTool::Rect => WindowTool::Rectangle,
        SelectTool::Lasso => WindowTool::Lasso,
        SelectTool::Stroke => WindowTool::Stroke,
    }
}

/// Takes the timelines' `tool` for the window, as a click on its button asks.
fn take(ctx: &egui::Context, tool: SelectTool, has_timeline: bool) {
    if let Err(why) = tools::take(ctx, window_tool(tool), has_timeline) {
        sw_panels::notice::raise(ctx, NOT_TAKEN, why);
    }
}

/// The drawing tools of the window `ctx` draws, for its bottom bar: one set, with no, one or several timelines shown
/// (PLAT-79). The window calls it once per frame; its timelines then draw no tool buttons of their own.
pub fn window_tools(ctx: &egui::Context) -> WindowTools {
    let pass = ctx.cumulative_pass_nr();
    shared(ctx, |s| s.tools_pass = Some(pass));
    WindowTools {
        tool: select_tool(tools::picked(ctx)),
        has_timeline: has_timeline(ctx),
    }
}

/// The buttons of the window's drawing tools, as its bottom bar draws them.
#[derive(Debug, Clone, Copy)]
pub struct WindowTools {
    tool: SelectTool,
    has_timeline: bool,
}

impl WindowTools {
    /// The buttons, the time range off with its reason while the window shows no timeline.
    fn buttons(self) -> ToolButtons {
        let why = WindowTool::Range.off(self.has_timeline).map(str::to_owned);
        ToolButtons::new(self.tool).range_off_because(why)
    }

    /// The width of the buttons' slot.
    pub fn width(self, ctx: &egui::Context) -> f32 {
        let painter = ctx.layer_painter(egui::LayerId::background());
        self.buttons().width(&painter, &theme(ctx))
    }

    /// Draws the buttons into `ui`, their slot. A click takes the tool: the next drag draws with it anywhere, then it stays
    /// the tool of the window's timelines.
    pub fn ui(self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        let clicked = self.buttons().show(ui, &theme(ctx)).or_else(|| taken_again(ctx, ui.scope_id(), self.tool));
        if let Some(tool) = clicked {
            take(ctx, tool, self.has_timeline);
        }
    }
}

/// `picked`, when its own button in the ui `buttons` was clicked: eventfull tells a click on another one alone, and here
/// the click arms the tool for the next drag again.
fn taken_again(ctx: &egui::Context, buttons: egui::Id, picked: SelectTool) -> Option<SelectTool> {
    let place = SelectTool::ALL.iter().position(|tool| *tool == picked)?;
    let id = buttons.with(egui::Id::unique(BUTTONS_SALT)).with(place);
    ctx.read_response(id)?.clicked().then_some(picked)
}

/// The id of the ui `timeline` draws in, its own bar's buttons too: eventfull makes it from the timeline's name alone.
fn own_ui(timeline: &Timeline) -> egui::Id {
    egui::Id::unique(("eventfull-timeline", timeline.id(), "ui"))
}

/// The timeline's theme for `ctx`'s light or dark look.
fn theme(ctx: &egui::Context) -> Theme {
    Theme::for_egui(ctx.theme())
}

/// The readout bar of the timeline the window showed alone in the frame before, for the app's bar; none while it
/// showed none or several.
///
/// The window calls it once per frame, before it draws its bar and the timelines: it starts the frame's count of the
/// timelines shown.
pub fn app_bar(ctx: &egui::Context) -> Option<AppBar> {
    shared(ctx, |s| {
        let hosted = s.to_host().cloned();
        s.showing = Shown::None;
        s.ask = BarAsk::default();
        s.hosted = hosted.as_ref().map(|(id, _)| *id);
        hosted.map(|(_, parts)| AppBar { parts })
    })
}

/// Draws the frame again before anyone sees it when the timelines it showed are not those its app bar was drawn for: one
/// that comes alone would show its own bar above the app's for a frame, and the lanes would jump.
///
/// The window calls it once per frame, after its timelines.
pub fn settle_app_bar(ctx: &egui::Context) {
    if shared(ctx, |s| s.to_host().map(|(id, _)| *id) != s.hosted) {
        ctx.request_discard("the app's bar holds the bar of another timeline");
    }
}

/// The readout bar's parts of the window's only timeline, as the app's bar draws them.
#[derive(Debug, Clone)]
pub struct AppBar {
    /// The parts as of the timeline's last frame.
    parts: BarParts,
}

impl AppBar {
    /// The width of the readout's slot: room for every field up to the longest the slot gets; none without a field.
    pub fn readout_width(&self, ctx: &egui::Context) -> Option<f32> {
        self.parts.fields().next()?;
        let painter = ctx.layer_painter(egui::LayerId::background());
        Some(self.parts.readout_width(&painter, &theme(ctx)).min(READOUT_MAX_PX))
    }

    /// The width of the slot of the selection's chip and the width button; the tools are the window's ([window_tools]).
    pub fn tools_width(&self, ctx: &egui::Context) -> f32 {
        let painter = ctx.layer_painter(egui::LayerId::background());
        self.parts.tools_width(&painter, &theme(ctx))
    }

    /// Draws the readout's fields into `ui`, the readout's slot.
    pub fn readout_ui(&self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let readout = ui.interact(rect, ui.scope_id().with("readout"), egui::Sense::hover());
        Tip::new("Readout").text(READOUT_HOVER).show(readout);
        self.parts.readout_ui(ui, &theme(ui.ctx()));
    }

    /// Draws the chip and the width button into `ui`, their slot; a click goes to the timeline.
    pub fn tools_ui(&self, ui: &mut egui::Ui) {
        let ask = self.parts.tools_ui(ui, &theme(ui.ctx()));
        ask_timeline(ui.ctx(), ask);
    }
}

/// Keeps what a click on the app bar's copy asked, for the timeline's next frame.
fn ask_timeline(ctx: &egui::Context, ask: BarAsk) {
    if !ask.is_empty() {
        shared(ctx, |s| s.ask.merge(ask));
    }
}

/// A timeline's frame as the app's bar sees it: started before the timeline draws, ended with its parts after.
pub(crate) struct Hosting {
    /// The timeline's widget.
    id: egui::Id,
}

impl Hosting {
    /// Counts `timeline`, the widget `id`, shown this frame: it hides its bar while the app's bar holds it, takes what a
    /// click there asked, and draws with the window's tool.
    pub(crate) fn begin(ctx: &egui::Context, id: egui::Id, timeline: &mut Timeline) -> Self {
        let pass = ctx.cumulative_pass_nr();
        let (hosted, ask, last) = shared(ctx, |s| {
            s.showing = s.showing.and(id);
            let last = s.timeline_pass.replace(pass);
            let hosted = s.hosted == Some(id);
            (hosted, hosted.then(|| core::mem::take(&mut s.ask)), last)
        });
        if !is_recent(ctx, last) {
            // the bar was drawn before the first timeline: its time range turns on in the next frame
            ctx.request_repaint();
        }
        give_tool(ctx, id, timeline);
        timeline.set_own_bar(!hosted);
        // the app's bar holds one transport for every timeline (module `transport`)
        timeline.set_transport_bar(!hosted);
        if let Some(ask) = ask {
            timeline.ask_bar(ctx, ask);
        }
        Self { id }
    }

    /// Keeps the timeline's `parts` for the app's bar of the next frame.
    pub(crate) fn end(self, ctx: &egui::Context, parts: Option<&BarParts>) {
        if let Some(parts) = parts {
            shared(ctx, |s| s.parts = Some((self.id, parts.clone())));
        }
    }
}

/// Gives `timeline`, the widget `id`, the window's tool. It keeps buttons of its own where the window draws none, as an
/// OS window without an app bar; a tool picked there since the frame before, or clicked again, is taken for the window
/// first.
fn give_tool(ctx: &egui::Context, id: egui::Id, timeline: &mut Timeline) {
    let key = id.with("sw_timeline_ui::app_bar tool given");
    let last_given = ctx.data(|d| d.get_temp::<SelectTool>(key));
    if timeline.own_tools() {
        let tool = timeline.select_tool();
        let is_new = last_given.is_some_and(|given| given != tool);
        if is_new || taken_again(ctx, own_ui(timeline), tool).is_some() {
            take(ctx, tool, true);
        }
    }
    let last_drawn = shared(ctx, |s| s.tools_pass);
    timeline.set_own_tools(!is_recent(ctx, last_drawn));
    let given = select_tool(tools::picked(ctx));
    timeline.set_select_tool(given);
    ctx.data_mut(|d| d.insert_temp(key, given));
}

#[cfg(test)]
mod tests {
    use super::{Shown, WindowTool, select_tool, window_tool};
    use eventfull_view::shape::SelectTool;

    #[test]
    fn the_window_and_its_timelines_name_the_same_tools_in_one_order() {
        assert_eq!(WindowTool::ALL.map(select_tool), SelectTool::ALL);
        assert_eq!(SelectTool::ALL.map(window_tool), WindowTool::ALL);
    }

    #[test]
    fn one_timeline_shown_twice_is_still_one_and_another_makes_many() {
        let (a, b) = (egui::Id::unique("a"), egui::Id::unique("b"));
        assert_eq!(Shown::None.and(a), Shown::One(a));
        assert_eq!(Shown::One(a).and(a), Shown::One(a));
        assert_eq!(Shown::One(a).and(b), Shown::Many);
        assert_eq!(Shown::Many.and(a), Shown::Many);
    }
}
