//! Short notices of a window (toasts): what was not done and why, for a while, over the window's lower edge.
//!
//! Any widget raises one with [raise]; the app draws them with [show], once a window. They stand in the middle, beside
//! the timeline's toasts at the right.

use egui::{Align, Align2, Area, Context, Frame, Id, Label, Layout, Margin, Order, Rect, RichText, Stroke, Ui, vec2};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};

/// How long a notice stays, in seconds of egui's time.
const STAYS: f64 = 12.0;

/// Most notices kept: past it the oldest go.
const NOTICES_MAX: usize = 32;

/// Width of the bar at a notice's left, in points.
const BAR_WIDTH: f32 = 3.0;

/// One notice.
#[derive(Debug, Clone, PartialEq)]
struct Notice {
    title: String,
    why: String,
    /// The egui time it goes at.
    until: f64,
}

/// The notices of a window, oldest first.
#[derive(Debug, Default)]
struct Notices {
    list: Vec<Notice>,
    /// The pass of egui they were last drawn in.
    drawn: Option<u64>,
}

impl Notices {
    /// Adds `notice` in place of the one of its title.
    fn add(&mut self, notice: Notice) {
        self.list.retain(|known| known.title != notice.title);
        self.list.push(notice);
        let over = self.list.len().saturating_sub(NOTICES_MAX);
        self.list.drain(..over);
    }
}

/// The id of the notices of the window `ctx` draws, and of their area.
fn id(ctx: &Context) -> Id {
    Id::new("notices").with(ctx.viewport_id())
}

/// The notices of the window `ctx` draws.
fn notices(ctx: &Context) -> Arc<Mutex<Notices>> {
    let id = id(ctx);
    ctx.data_mut(|data| data.get_temp_mut_or_default::<Arc<Mutex<Notices>>>(id).clone())
}

/// Tells in the window `ctx` draws that `title` happened, such as "Not handed over", and `why`, in place of what was
/// told under that title before.
pub fn raise(ctx: &Context, title: impl Into<String>, why: impl Into<String>) {
    let until = ctx.input(|input| input.time) + STAYS;
    let notice = Notice { title: title.into(), why: why.into(), until };
    notices(ctx).lock().unwrap_or_else(PoisonError::into_inner).add(notice);
    ctx.request_repaint();
}

/// Draws the notices of the window `ctx` draws, the newest lowest, once a pass, and takes away those whose time is over.
pub fn show(ctx: &Context) {
    let notices = notices(ctx);
    let mut notices = notices.lock().unwrap_or_else(PoisonError::into_inner);
    let now = ctx.input(|input| input.time);
    notices.list.retain(|notice| notice.until > now);
    let Some(next) = notices.list.iter().map(|notice| notice.until).reduce(f64::min) else {
        return;
    };
    let pass = ctx.cumulative_pass_nr();
    if notices.drawn.replace(pass) == Some(pass) {
        return;
    }
    ctx.request_repaint_after(Duration::try_from_secs_f64(next - now).unwrap_or_default());
    let t = Tokens::of(ctx, ctx.theme());
    let offset = -vec2(0.0, t.chrome.bottom_bar + t.space.l);
    let area = Area::new(id(ctx)).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, offset);
    let closed = area.show(ctx, |ui| stack(ui, &t, &notices.list)).inner;
    if let Some(closed) = closed {
        notices.list.retain(|notice| notice.title != closed);
    }
}

/// Draws `list`, all but its newest under a fold; the title of the notice closed.
fn stack(ui: &mut Ui, t: &Tokens, list: &[Notice]) -> Option<String> {
    ui.set_width(t.chrome.toast_width);
    ui.spacing_mut().item_spacing.y = t.chrome.toast_gap;
    let mut closed = None;
    let mut each = |ui: &mut Ui, notices: &[Notice]| {
        for notice in notices {
            if draw(ui, t, notice) {
                closed = Some(notice.title.clone());
            }
        }
    };
    let older = list.len().saturating_sub(usize::from(t.chrome.toast_max));
    let (older, newest) = list.split_at_checked(older).unwrap_or((&[], list));
    if !older.is_empty() {
        let count = format!("{} older", older.len());
        let (header, _) = ve_basics::fold_rest(ui, "older-notices", count, |ui| each(ui, older));
        Tip::new("Older notices").text("Shows or hides the notices before these").show(header);
    }
    each(ui, newest);
    closed
}

/// Draws `notice`; whether its cross was clicked.
fn draw(ui: &mut Ui, t: &Tokens, notice: &Notice) -> bool {
    let frame = Frame::new()
        .fill(t.colors.surface_raised)
        .stroke(Stroke::new(t.stroke.thin, t.colors.line_strong))
        .corner_radius(t.radius.s)
        .inner_margin(Margin::symmetric(t.space.l as i8, t.space.m as i8));
    let drawn = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = t.space.xs;
        let head = ui.horizontal(|ui| {
            let row = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = format!("Close the notice: {}", notice.title);
                let closed = ui.add(ActionButton::icon("×", label, "Takes this notice away")).clicked();
                let title = RichText::new(&notice.title).strong();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(title).truncate()));
                closed
            });
            row.inner
        });
        ui.muted_label(notice.why.as_str());
        head.inner
    });
    let rect = drawn.response.rect;
    let bar = Rect::from_min_size(rect.min, vec2(BAR_WIDTH, rect.height()));
    ui.painter().rect_filled(bar, 0.0, Tone::Warn.color(t));
    drawn.inner
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(title: &str, why: &str) -> Notice {
        Notice { title: title.to_owned(), why: why.to_owned(), until: 1.0 }
    }

    #[test]
    fn a_notice_takes_the_place_of_the_one_of_its_title() {
        let mut notices = Notices::default();
        notices.add(notice("Not handed over", "the agent has ended"));
        notices.add(notice("Not saved", "the disk is full"));
        notices.add(notice("Not handed over", "a shell is no agent"));
        assert_eq!(
            notices.list,
            [
                notice("Not saved", "the disk is full"),
                notice("Not handed over", "a shell is no agent")
            ]
        );
    }

    #[test]
    fn past_the_most_notices_the_oldest_goes() {
        let mut notices = Notices::default();
        for number in 0..=NOTICES_MAX {
            notices.add(notice(&number.to_string(), ""));
        }
        assert_eq!(notices.list.len(), NOTICES_MAX);
        assert_eq!(notices.list.first().map(|notice| notice.title.as_str()), Some("1"));
    }

    #[test]
    fn a_notice_goes_after_its_time() {
        let ctx = Context::default();
        let at = |seconds: f64| egui::RawInput { time: Some(seconds), ..Default::default() };
        let kept = |ctx: &Context| notices(ctx).lock().expect("no test panicked").list.len();
        let mut drawn = ctx.run_ui(at(0.0), |ui| raise(ui.ctx(), "Not handed over", "the agent has ended"));
        drawn.textures_delta.clear();
        assert_eq!(kept(&ctx), 1);
        let mut drawn = ctx.run_ui(at(STAYS + 1.0), |ui| show(ui.ctx()));
        drawn.textures_delta.clear();
        assert_eq!(kept(&ctx), 0);
    }
}
