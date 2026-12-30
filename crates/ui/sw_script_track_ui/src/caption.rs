//! The strip with the caption of a tour, at the lower edge of the timeline, and how the person's hand on the lanes is told
//! from the scripts that move the view.

use egui::text::LayoutJob;
use egui::{Align, Area, Frame, Galley, Id, Label, Layout, Margin, Order, Rect, ScrollArea, Stroke, TextStyle, Ui, pos2, vec2};
use std::sync::Arc;
use sw_view_api::CaptionOwned;
use ve_theme::{ActionButton, Tokens};

/// The button that goes on with a tour that waits for the person.
pub const NEXT: &str = "Next";
/// The button that opens a caption of more than [ROWS_MAX] lines.
const MORE: &str = "Show all of it";
/// The button that folds it again.
const LESS: &str = "Show less";
/// Most lines of a folded caption.
const ROWS_MAX: usize = 3;
/// Room for the buttons beside the text, in points.
const BUTTONS_PX: f32 = 180.0;
/// The narrowest the text gets, in points.
const TEXT_PX_MIN: f32 = 80.0;
/// The most of the timeline's height an open caption takes; past it the text scrolls.
const OPEN_SHARE: f32 = 0.5;

/// A caption laid out for a timeline.
struct Strip {
    text: Arc<Galley>,
    /// The text has more lines than a folded strip shows.
    is_long: bool,
    is_open: bool,
    /// The height of the strip, in points.
    height: f32,
}

/// Where `ui` keeps whether the caption `text` is open: the next one starts folded.
fn open_id(ui: &Ui, text: &str) -> Id {
    ui.scope_id().with(("sw-caption-open", text))
}

/// The room of `t` above and under the text of a strip, in points.
const fn margins(t: &Tokens) -> f32 {
    2.0 * t.space.m
}

impl Strip {
    fn new(ui: &Ui, caption: &CaptionOwned) -> Self {
        let t = Tokens::of_ui(ui);
        let room = ui.max_rect();
        let width = (room.width() - BUTTONS_PX - 2.0 * t.space.l).max(TEXT_PX_MIN);
        let laid = |rows_max: usize| {
            let font = TextStyle::Body.resolve(ui.style());
            let mut job = LayoutJob::simple(caption.text.as_str().to_owned(), font, t.colors.text, width);
            job.wrap.max_rows = rows_max;
            ui.painter().layout_job(job)
        };
        let folded = laid(ROWS_MAX);
        let is_long = folded.elided;
        let open = open_id(ui, caption.text.as_str());
        let is_open = is_long && ui.data(|data| data.get_temp(open)).unwrap_or(false);
        let text = if is_open { laid(usize::MAX) } else { folded };
        let inner = text.size().y.max(ui.spacing().interact_size.y);
        let height = (inner + margins(&t)).min(room.height() * OPEN_SHARE);
        Self { text, is_long, is_open, height }
    }

    /// The text at the left and the buttons at the right; whether Next was pressed.
    fn contents(&self, ui: &mut Ui, (caption, open): (&CaptionOwned, Id)) -> bool {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let does = "The tour goes on, and so does play where the tour paused it";
            let is_next = caption.waits && ui.add(ActionButton::new(NEXT, does)).clicked();
            if self.is_long {
                let (label, does) = if self.is_open {
                    (LESS, "Folds the text to its first lines")
                } else {
                    (MORE, "Shows the lines that do not fit here")
                };
                if ui.add(ActionButton::new(label, does)).clicked() {
                    ui.data_mut(|data| data.insert_temp(open, !self.is_open));
                    ui.ctx().request_repaint();
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.add(Label::new(Arc::clone(&self.text))).on_hover_text("What the tour of this timeline says here");
                });
            });
            is_next
        })
        .inner
    }
}

/// The room `caption` takes under the lanes of the timeline that `ui` is to show, in points.
pub(crate) fn height(ui: &Ui, caption: &CaptionOwned) -> f32 {
    Strip::new(ui, caption).height
}

/// Draws `caption` at the lower edge of the timeline of `ui`, whose `lanes` end above it; whether its Next button was pressed. It
/// takes no focus: a key presses the button only once the person put the focus there.
pub(crate) fn strip(ui: &Ui, lanes: Rect, caption: &CaptionOwned) -> bool {
    if !lanes.is_positive() {
        // no lane was drawn yet
        return false;
    }
    let strip = Strip::new(ui, caption);
    let (t, room) = (Tokens::of_ui(ui), ui.max_rect());
    let place = Rect::from_min_max(pos2(room.left(), room.bottom() - strip.height), room.right_bottom());
    let open = open_id(ui, caption.text.as_str());
    let area = Area::new(Id::unique("sw-caption").with(ui.scope_id()))
        .order(Order::Foreground)
        .fixed_pos(place.min)
        .constrain_to(room);
    let shown = area.show(ui.ctx(), |ui| {
        Frame::new()
            .fill(t.colors.surface_raised)
            .stroke(Stroke::new(t.stroke.thin, t.colors.line_strong))
            .inner_margin(Margin::symmetric(t.space.l as i8, t.space.m as i8))
            .show(ui, |ui| {
                let inner = place.size() - vec2(2.0 * t.space.l, margins(&t));
                ui.set_min_size(inner);
                ui.set_max_size(inner);
                strip.contents(ui, (caption, open))
            })
            .inner
    });
    shown.inner
}

/// Whether the person's hand moved the view in this frame: a press, a scroll or a zoom on the `lanes` that `ui` drew, with nothing
/// over them there.
pub(crate) fn hand(ui: &Ui, lanes: Rect) -> bool {
    let (at, is_moved) = ui.input(|input| {
        let is_turned = input.smooth_scroll_delta != egui::Vec2::ZERO || input.zoom_delta() != 1.0;
        (input.pointer.latest_pos(), is_turned || input.pointer.primary_pressed())
    });
    let is_on_lanes = |at| lanes.contains(at) && ui.ctx().layer_id_at(at).is_none_or(|layer| layer == ui.layer_id());
    is_moved && at.is_some_and(is_on_lanes)
}
