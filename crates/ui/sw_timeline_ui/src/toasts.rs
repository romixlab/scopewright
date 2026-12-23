//! The toasts of results that were not computed (TL-330): a short notice with the lane's name and the reason, over the
//! window's bottom right, for a while. The lane's light keeps the reason after it went.
//!
//! Every timeline of a window raises into the same toasts, one per lane, so two tiles of one session tell a refusal once.

use egui::{Align, Align2, Area, Context, Frame, Id, Layout, Margin, Order, Rect, RichText, Stroke, Ui, vec2};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use sw_api_types::TrackId;
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tokens, Tone, UiExt as _};

/// How long a toast stays, in seconds of egui's time.
const STAYS: f64 = 12.0;

/// Most toasts kept: past it the oldest go, and their lanes' lights still say why.
const TOASTS_MAX: usize = 32;

/// Width of the bar at a toast's left, in points.
const BAR_WIDTH: f32 = 3.0;

/// Why the result of a lane was not computed.
#[derive(Debug, Clone, PartialEq)]
struct Toast {
    track: TrackId,
    /// What the lane is called.
    lane: String,
    why: String,
    /// The egui time it goes at.
    until: f64,
}

/// The toasts of a window, oldest first.
#[derive(Debug, Default)]
struct Toasts {
    list: Vec<Toast>,
    /// The pass of egui they were last drawn in.
    drawn: Option<u64>,
}

/// The toasts of the window of `ctx`.
fn toasts(ctx: &Context) -> Arc<Mutex<Toasts>> {
    ctx.data_mut(|data| data.get_temp_mut_or_default::<Arc<Mutex<Toasts>>>(id()).clone())
}

/// The id of the toasts and of their area.
fn id() -> Id {
    Id::new("not-computed-toasts")
}

/// Tells that the result of `track`, called `lane`, was not computed, and `why`, in place of what was told of it before.
pub(crate) fn raise(ctx: &Context, track: TrackId, (lane, why): (String, String)) {
    let until = ctx.input(|input| input.time) + STAYS;
    let toasts = toasts(ctx);
    let list = &mut toasts.lock().unwrap_or_else(PoisonError::into_inner).list;
    list.retain(|toast| toast.track != track);
    list.push(Toast { track, lane, why, until });
    let over = list.len().saturating_sub(TOASTS_MAX);
    list.drain(..over);
}

/// Draws the toasts, the newest lowest, once a pass, and takes away those whose time is over.
pub(crate) fn show(ctx: &Context) {
    let toasts = toasts(ctx);
    let mut toasts = toasts.lock().unwrap_or_else(PoisonError::into_inner);
    let now = ctx.input(|input| input.time);
    toasts.list.retain(|toast| toast.until > now);
    let Some(next) = toasts.list.iter().map(|toast| toast.until).reduce(f64::min) else {
        return;
    };
    if toasts.drawn.replace(ctx.cumulative_pass_nr()) == Some(ctx.cumulative_pass_nr()) {
        return;
    }
    ctx.request_repaint_after(Duration::try_from_secs_f64(next - now).unwrap_or_default());
    let t = Tokens::of(ctx, ctx.theme());
    let mut closed = None;
    let offset = -vec2(t.space.l, t.chrome.bottom_bar + t.space.l);
    let area = Area::new(id()).order(Order::Foreground).anchor(Align2::RIGHT_BOTTOM, offset);
    area.show(ctx, |ui| {
        ui.set_width(t.chrome.toast_width);
        ui.spacing_mut().item_spacing.y = t.chrome.toast_gap;
        let older = toasts.list.len().saturating_sub(usize::from(t.chrome.toast_max));
        let (older, newest) = toasts.list.split_at(older);
        if !older.is_empty() {
            let count = format!("{} older", older.len());
            let (header, _) = ve_basics::fold_rest(ui, "not-computed-older", count, |ui| {
                for toast in older {
                    draw(ui, &t, toast, &mut closed);
                }
            });
            header.on_hover_text("The results that were not computed before these: click to show or hide them");
        }
        for toast in newest {
            draw(ui, &t, toast, &mut closed);
        }
    });
    toasts.list.retain(|toast| Some(toast.track) != closed);
}

/// Draws `toast`; a click on its cross names its track in `closed`.
fn draw(ui: &mut Ui, t: &Tokens, toast: &Toast, closed: &mut Option<TrackId>) {
    let frame = Frame::new()
        .fill(t.colors.surface_raised)
        .stroke(Stroke::new(t.stroke.thin, t.colors.line_strong))
        .corner_radius(t.radius.s)
        .inner_margin(Margin::symmetric(t.space.l as i8, t.space.m as i8));
    let drawn = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = t.space.xs;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = format!("Close the notice of {}", toast.lane);
                if ui
                    .add(ActionButton::icon(ph::X, label, "Closes this notice; the lane's light keeps the reason"))
                    .clicked()
                {
                    *closed = Some(toast.track);
                }
                let title = RichText::new(format!("Not computed: {}", toast.lane)).strong();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(title).truncate());
                });
            });
        });
        ui.muted_label(toast.why.as_str());
    });
    let rect = drawn.response.rect;
    let bar = Rect::from_min_size(rect.min, vec2(BAR_WIDTH, rect.height()));
    ui.painter().rect_filled(bar, 0.0, Tone::Warn.color(t));
}
