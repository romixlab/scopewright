//! A widget asks the app to remove it: its tile closes, and the layout forgets it, so a saved layout no longer opens it.
//! It may be in any window; the app takes what they all asked in the main one.

use crate::across::Across;
use egui::Context;
use sw_api::sw_api_types::WidgetRefOwned;
use sw_api::sw_layouts_api::LAYOUT_WIDGETS_MAX;
use ve_widget::Widget;

/// The most removals that wait for the app: one per widget a layout holds.
const CLOSING_MAX: usize = LAYOUT_WIDGETS_MAX;

/// A widget that asked to be removed.
#[derive(Clone, Debug)]
pub struct Closing {
    /// Where it is in memory, which tells it from the others while it is open, in whichever window.
    place: usize,
    /// What is saved of it: a window that runs by itself keeps the widget.
    saved: serde_json::Value,
    /// The widget as the layout names it.
    pub widget: WidgetRefOwned,
}

impl Closing {
    /// Whether `widget` is the one that asked: asked on the thread of the window that holds it.
    pub fn is(&self, widget: &dyn Widget) -> bool {
        self.place == place(widget)
    }

    /// A copy of the widget that asked, not initialised, made of what is saved of it.
    pub fn copy(&self) -> Option<Box<dyn Widget>> {
        serde_json::from_value(self.saved.clone()).ok()
    }
}

/// The place of `widget` in memory.
fn place(widget: &dyn Widget) -> usize {
    std::ptr::from_ref(widget).cast::<()>().addr()
}

/// The removals asked, until the app takes them.
type Asked = Vec<Closing>;

/// Asks the app to remove `widget`, which the layout names `named`.
pub fn ask_to_close(ctx: &Context, widget: &dyn Widget, named: WidgetRefOwned) {
    let saved = serde_json::to_value(widget).unwrap_or_default();
    let closing = Closing { place: place(widget), saved, widget: named };
    let across = Across::of(ctx);
    across.change(|asked: &mut Asked| {
        let is_new = asked.iter().all(|other| other.place != closing.place);
        if is_new && asked.len() < CLOSING_MAX {
            asked.push(closing);
        }
    });
    // this frame drew the tile
    ctx.request_repaint();
}

/// The widgets that asked to be removed since the last call, in every window. `ctx` is the main window's, which wakes
/// for the next.
pub fn take_closing(ctx: &Context) -> Vec<Closing> {
    Across::of(ctx).show(ctx, |asked: &mut Asked| core::mem::take(asked))
}
