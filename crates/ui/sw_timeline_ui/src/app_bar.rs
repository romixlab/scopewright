//! The window's only timeline puts its readout bar in the app's bottom bar (TL-233).
//!
//! The timeline's own bar holds the transport and the cursor readout at its left and the selection's tools and the
//! window's width at its right. While a window shows one timeline, the app's bar holds those parts instead: the
//! transport and the readout at its left, the tools and the width at its right, and the timeline hides its own bar. While it shows two or more, each keeps its
//! own. The window's bar and its timelines meet in egui's data, per viewport: each frame the window takes the
//! timelines the frame before showed ([app_bar]), each timeline shown says so and gives its parts ([Hosting]), and a
//! click on the app bar's copy comes back to the timeline as an ask.

use eventfull_timeline::theme::Theme;
use eventfull_timeline::window::bar::{BarAsk, BarParts};

/// The longest the readout's slot in the app's bar gets; the fields drop by rank to fit it.
const READOUT_MAX_PX: f32 = 520.0;
/// What the readout's slot says on hover.
const READOUT_HOVER: &str = "The timeline's cursor time; with a selection, its extent and rate, then its start and end";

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
    /// Where the transport's slot is this frame, once the app's bar drew it.
    transport: Option<egui::Rect>,
}

/// The key of the shared state of the viewport `ctx` draws.
fn key(ctx: &egui::Context) -> egui::Id {
    egui::Id::new("sw_timeline_ui::app_bar").with(ctx.viewport_id())
}

/// Reads and changes the shared state of the viewport `ctx` draws.
fn shared<R>(ctx: &egui::Context, f: impl FnOnce(&mut Shared) -> R) -> R {
    let key = key(ctx);
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Shared>(key)))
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
        let alone = match core::mem::take(&mut s.showing) {
            Shown::One(id) => Some(id),
            Shown::None | Shown::Many => None,
        };
        s.ask = BarAsk::default();
        s.transport = None;
        let parts = s.parts.as_ref().filter(|(id, _)| Some(*id) == alone);
        s.hosted = parts.map(|(id, _)| *id);
        parts.map(|(_, parts)| AppBar { parts: parts.clone() })
    })
}

/// The readout bar's parts of the window's only timeline, as the app's bar draws them.
#[derive(Debug, Clone)]
pub struct AppBar {
    /// The parts as of the timeline's last frame.
    parts: BarParts,
}

impl AppBar {
    /// The width of the transport's slot: play, stop, loop, the speed and the playhead's place (TL-237); none where
    /// the timeline shows no transport.
    pub fn transport_width(&self, ctx: &egui::Context) -> Option<f32> {
        self.parts.transport()?;
        let painter = ctx.layer_painter(egui::LayerId::background());
        Some(self.parts.transport_width(&painter, &theme(ctx)))
    }

    /// Draws the transport into `ui`, the transport's slot; a click goes to the timeline.
    pub fn transport_ui(&self, ui: &mut egui::Ui) {
        let ask = self.parts.transport_ui(ui, &theme(ui.ctx()));
        let slot = ui.max_rect();
        shared(ui.ctx(), |s| s.transport = Some(slot));
        ask_timeline(ui.ctx(), ask);
    }

    /// The width of the readout's slot: room for every field up to the longest the slot gets; none without a field.
    pub fn readout_width(&self, ctx: &egui::Context) -> Option<f32> {
        self.parts.fields().next()?;
        let painter = ctx.layer_painter(egui::LayerId::background());
        Some(self.parts.readout_width(&painter, &theme(ctx)).min(READOUT_MAX_PX))
    }

    /// The width of the tools' slot: the selection's chip, the tool buttons and the width button.
    pub fn tools_width(&self, ctx: &egui::Context) -> f32 {
        let painter = ctx.layer_painter(egui::LayerId::background());
        self.parts.tools_width(&painter, &theme(ctx))
    }

    /// Draws the readout's fields into `ui`, the readout's slot.
    pub fn readout_ui(&self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        ui.interact(rect, ui.id().with("readout"), egui::Sense::hover()).on_hover_text(READOUT_HOVER);
        self.parts.readout_ui(ui, &theme(ui.ctx()));
    }

    /// Draws the chip, the tool buttons and the width button into `ui`, the tools' slot; a click goes to the timeline.
    pub fn tools_ui(&self, ui: &mut egui::Ui) {
        let ask = self.parts.tools_ui(ui, &theme(ui.ctx()));
        ask_timeline(ui.ctx(), ask);
    }
}

/// Where the app's bar drew the transport's slot this frame; none before it drew it or where it shows none.
pub(crate) fn transport_slot(ctx: &egui::Context) -> Option<egui::Rect> {
    shared(ctx, |s| s.transport)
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
    /// The app's bar holds its readout bar this frame.
    hosted: bool,
}

impl Hosting {
    /// Counts the timeline `id` shown this frame; whether the app's bar holds its bar, and what its copy asked.
    pub(crate) fn start(ctx: &egui::Context, id: egui::Id) -> (Self, Option<BarAsk>) {
        shared(ctx, |s| {
            s.showing = s.showing.and(id);
            let hosted = s.hosted == Some(id);
            let ask = hosted.then(|| core::mem::take(&mut s.ask));
            (Self { id, hosted }, ask)
        })
    }

    /// Whether the app's bar holds the timeline's bar this frame.
    pub(crate) const fn hosted(&self) -> bool {
        self.hosted
    }

    /// Keeps the timeline's `parts` for the app's bar of the next frame.
    pub(crate) fn end(self, ctx: &egui::Context, parts: Option<&BarParts>) {
        if let Some(parts) = parts {
            shared(ctx, |s| s.parts = Some((self.id, parts.clone())));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Shown;

    #[test]
    fn one_timeline_shown_twice_is_still_one_and_another_makes_many() {
        let (a, b) = (egui::Id::new("a"), egui::Id::new("b"));
        assert_eq!(Shown::None.and(a), Shown::One(a));
        assert_eq!(Shown::One(a).and(a), Shown::One(a));
        assert_eq!(Shown::One(a).and(b), Shown::Many);
        assert_eq!(Shown::Many.and(a), Shown::Many);
    }
}
