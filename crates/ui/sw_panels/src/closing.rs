//! A widget asks the app to remove it: its tile closes, and the layout forgets it, so a saved layout no longer opens it.

use egui::{Context, Id};
use sw_api::sw_api_types::WidgetRefOwned;
use sw_api::sw_layouts_api::LAYOUT_WIDGETS_MAX;
use ve_widget::Widget;

/// The most removals a frame takes: one per widget a layout holds.
const CLOSING_MAX: usize = LAYOUT_WIDGETS_MAX;

/// A widget that asked to be removed.
#[derive(Clone, Debug)]
pub struct Closing {
    /// Where it is in memory, which tells it from the others while it is open.
    place: usize,
    /// The widget as the layout names it.
    pub widget: WidgetRefOwned,
}

impl Closing {
    /// Whether `widget` is the one that asked.
    pub fn is(&self, widget: &dyn Widget) -> bool {
        self.place == place(widget)
    }
}

/// The place of `widget` in memory.
fn place(widget: &dyn Widget) -> usize {
    std::ptr::from_ref(widget).cast::<()>().addr()
}

/// Where the removals asked wait for the end of the frame.
fn asked_id() -> Id {
    Id::new("sw_panels::closing")
}

/// Asks the app to remove `widget`, which the layout names `named`, at the end of this frame.
pub fn ask_to_close(ctx: &Context, widget: &dyn Widget, named: WidgetRefOwned) {
    let closing = Closing { place: place(widget), widget: named };
    ctx.data_mut(|data| {
        let asked = data.get_temp_mut_or_default::<Vec<Closing>>(asked_id());
        if asked.len() < CLOSING_MAX {
            asked.push(closing);
        }
    });
    // this frame drew the tile
    ctx.request_repaint();
}

/// The widgets that asked to be removed since the last call. Take it in the frame they asked in: a place in memory
/// names a widget only while it is open.
pub fn take_closing(ctx: &Context) -> Vec<Closing> {
    ctx.data_mut(|data| data.remove_temp(asked_id())).unwrap_or_default()
}
