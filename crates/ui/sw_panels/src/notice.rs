//! Short notices of a window (toasts): what was not done and why, for a while, over the window's lower edge.
//!
//! Any widget raises one with [raise], and the app says with [say] what a script or an agent tells the person; it draws them
//! with [show], once a window. They stand in the middle, beside the timeline's toasts at the right, or where they cover no
//! terminal ([keep_clear]). None takes the keyboard.

use egui::{Align, Align2, Area, Context, Frame, Id, Label, Layout, Margin, Order, Rect, RichText, Stroke, Ui, Vec2, vec2};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};

/// How long a notice stays, in seconds of egui's time.
const STAYS: f64 = 12.0;

/// Most notices kept: past it the oldest go.
const NOTICES_MAX: usize = 32;

/// Width of the bar at a notice's left, in points.
const BAR_WIDTH: f32 = 3.0;

/// Most areas a pass keeps clear of notices: more terminals than a window has room for.
const KEPT_CLEAR_MAX: usize = 64;

/// Where the notices stand, the first of these that covers no terminal.
const PLACES: [Align2; 6] = [
    USUAL,
    Align2::LEFT_BOTTOM,
    Align2::CENTER_TOP,
    Align2::LEFT_TOP,
    Align2::RIGHT_TOP,
    Align2::RIGHT_BOTTOM,
];

/// Where the notices stand when nothing is in the way.
const USUAL: Align2 = Align2::CENTER_BOTTOM;

/// Who a notice is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Speaker {
    /// The app: something was not done.
    App,
    /// A script, an agent or a person, whose name is the title.
    Actor,
}

/// One notice.
#[derive(Debug, Clone, PartialEq)]
struct Notice {
    from: Speaker,
    title: String,
    why: String,
    /// The egui time it goes at.
    until: f64,
}

impl Notice {
    /// Whether `next` says the same anew: the app one thing under a title, an actor as many as they have to say.
    fn is_replaced_by(&self, next: &Self) -> bool {
        let is_same = self.from == next.from && self.title == next.title;
        is_same && (self.from == Speaker::App || self.why == next.why)
    }
}

/// The notices of a window, oldest first.
#[derive(Debug, Default)]
struct Notices {
    list: Vec<Notice>,
    /// The pass of egui they were last drawn in.
    drawn: Option<u64>,
    /// How large all of them were drawn; `None` once the list is another.
    size: Option<Vec2>,
    /// The rows of the terminals that a pass drew, and that pass.
    clear: (u64, Vec<Rect>),
}

impl Notices {
    /// Adds `notice` in place of the one it says anew.
    fn add(&mut self, notice: Notice) {
        self.list.retain(|known| !known.is_replaced_by(&notice));
        self.list.push(notice);
        let over = self.list.len().saturating_sub(NOTICES_MAX);
        self.list.drain(..over);
        self.size = None;
    }

    /// Keeps the notices that `keep` keeps.
    fn retain(&mut self, keep: impl Fn(&Notice) -> bool) {
        let had = self.list.len();
        self.list.retain(keep);
        if self.list.len() != had {
            self.size = None;
        }
    }

    /// Where all of them stand in `room` in `pass`; `None` when each place covers a terminal.
    fn place(&self, room: Rect, pass: u64) -> Option<Align2> {
        let clear: &[Rect] = if self.clear.0 == pass { &self.clear.1 } else { &[] };
        // unknown only in the pass that measures them, which paints nothing
        let Some(size) = self.size.filter(|_| !clear.is_empty()) else {
            return Some(USUAL);
        };
        let is_free = |place: &Align2| {
            let rect = place.align_size_within_rect(size, room);
            clear.iter().all(|kept| !kept.intersects(rect))
        };
        PLACES.into_iter().find(is_free)
    }

    /// Whether they are to be measured first in `pass`: there is a terminal they could cover.
    fn is_unmeasured(&self, pass: u64) -> bool {
        self.size.is_none() && self.clear.0 == pass && !self.clear.1.is_empty()
    }
}

/// The id of the notices of the window `ctx` draws, and of their area.
fn id(ctx: &Context) -> Id {
    Id::unique("notices").with(ctx.viewport_id())
}

/// The notices of the window `ctx` draws.
fn notices(ctx: &Context) -> Arc<Mutex<Notices>> {
    let id = id(ctx);
    ctx.data_mut(|data| data.get_temp_mut_or_default::<Arc<Mutex<Notices>>>(id).clone())
}

/// Tells in the window `ctx` draws that `title` happened, such as "Not handed over", and `why`, in place of what was
/// told under that title before.
pub fn raise(ctx: &Context, title: impl Into<String>, why: impl Into<String>) {
    put(ctx, Speaker::App, (title.into(), why.into()));
}

/// Shows in the window `ctx` draws that the script, agent or person named `by` says `text`. Where it would cover a
/// terminal it is not shown, so the caller keeps it in a list of its own too.
pub fn say(ctx: &Context, by: impl Into<String>, text: impl Into<String>) {
    put(ctx, Speaker::Actor, (by.into(), text.into()));
}

fn put(ctx: &Context, from: Speaker, (title, why): (String, String)) {
    let until = ctx.input(|input| input.time) + STAYS;
    let notice = Notice { from, title, why, until };
    notices(ctx).lock().unwrap_or_else(PoisonError::into_inner).add(notice);
    ctx.request_repaint();
}

/// Keeps the notices of the window `ctx` draws off `rows`, those of a terminal, in this pass. A terminal calls it each
/// time it is drawn, before [show].
pub fn keep_clear(ctx: &Context, rows: Rect) {
    if !rows.is_positive() {
        return;
    }
    let pass = ctx.cumulative_pass_nr();
    let notices = notices(ctx);
    let mut notices = notices.lock().unwrap_or_else(PoisonError::into_inner);
    if notices.clear.0 != pass {
        notices.clear = (pass, Vec::new());
    }
    if notices.clear.1.len() < KEPT_CLEAR_MAX {
        notices.clear.1.push(rows);
    }
}

/// Draws the notices of the window `ctx` draws, the newest lowest, once a pass, and takes away those whose time is over.
/// They stand where they cover no terminal; where there is no such place, only the app's own show, at the usual one.
pub fn show(ctx: &Context) {
    let notices = notices(ctx);
    let mut notices = notices.lock().unwrap_or_else(PoisonError::into_inner);
    let now = ctx.input(|input| input.time);
    notices.retain(|notice| notice.until > now);
    let Some(next) = notices.list.iter().map(|notice| notice.until).reduce(f64::min) else {
        return;
    };
    let pass = ctx.cumulative_pass_nr();
    if notices.drawn.replace(pass) == Some(pass) {
        return;
    }
    ctx.request_repaint_after(Duration::try_from_secs_f64(next - now).unwrap_or_default());
    draw_all(ctx, &mut notices, pass);
}

/// Draws `notices` in `pass`, or measures them unseen when it is not known what they would cover.
fn draw_all(ctx: &Context, notices: &mut Notices, pass: u64) {
    let t = Tokens::of(ctx, ctx.theme());
    let room = room(ctx, &t);
    let is_unmeasured = notices.is_unmeasured(pass);
    let place = notices.place(room, pass);
    let mut list = notices.list.clone();
    if place.is_none() {
        list.retain(|notice| notice.from == Speaker::App);
    }
    if list.is_empty() {
        return;
    }
    let area = Area::new(id(ctx)).order(Order::Foreground).interactable(!is_unmeasured);
    let area = match place.filter(|place| *place != USUAL).zip(notices.size) {
        Some((place, size)) => area.fixed_pos(place.align_size_within_rect(size, room).min),
        None => area.anchor(USUAL, -vec2(0.0, t.chrome.bottom_bar + t.space.l)),
    };
    let drawn = area.show(ctx, |ui| {
        if is_unmeasured {
            ui.set_invisible();
        }
        stack(ui, &t, &list)
    });
    if place.is_some() {
        notices.size = Some(drawn.response.rect.size());
    }
    if is_unmeasured {
        ctx.request_repaint();
    }
    if let Some(closed) = drawn.inner {
        notices.retain(|notice| *notice != closed);
    }
}

/// Where notices may stand in the window `ctx` draws: between its bars.
fn room(ctx: &Context, t: &Tokens) -> Rect {
    let mut room = ctx.content_rect().shrink(t.space.l);
    room.min.y += t.chrome.top_bar;
    room.max.y -= t.chrome.bottom_bar;
    room
}

/// Draws `list`, all but its newest under a fold; the notice closed.
fn stack(ui: &mut Ui, t: &Tokens, list: &[Notice]) -> Option<Notice> {
    ui.set_width(t.chrome.toast_width);
    ui.spacing_mut().item_spacing.y = t.chrome.toast_gap;
    let mut closed = None;
    let mut each = |ui: &mut Ui, notices: &[Notice]| {
        for notice in notices {
            if draw(ui, t, notice) {
                closed = Some(notice.clone());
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
    let tone = match notice.from {
        Speaker::App => Tone::Warn,
        Speaker::Actor => Tone::Accent,
    };
    let bar = Rect::from_min_size(rect.min, vec2(BAR_WIDTH, rect.height()));
    ui.painter().rect_filled(bar, 0.0, tone.color(t));
    drawn.inner
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(title: &str, why: &str) -> Notice {
        Notice {
            from: Speaker::App,
            title: title.to_owned(),
            why: why.to_owned(),
            until: 1.0,
        }
    }

    fn said(by: &str, text: &str) -> Notice {
        Notice { from: Speaker::Actor, ..notice(by, text) }
    }

    /// The window of these tests, with the bars left out.
    fn window() -> Rect {
        Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1_000.0, 600.0))
    }

    /// Draws a frame of `ctx` at `seconds` with `draw`; the texts it told a screen reader.
    fn frame(ctx: &Context, seconds: f64, draw: impl FnMut(&mut Ui)) -> Vec<String> {
        let input = egui::RawInput {
            time: Some(seconds),
            screen_rect: Some(window()),
            ..Default::default()
        };
        let mut drawn = ctx.run_ui(input, draw);
        drawn.textures_delta.clear();
        let nodes = drawn.platform_output.accesskit_update.map(|update| update.nodes).unwrap_or_default();
        nodes.iter().filter_map(|(_, node)| node.value().or(node.label()).map(str::to_owned)).collect()
    }

    fn context() -> Context {
        let ctx = Context::default();
        ve_theme::setup(&ctx);
        ctx.enable_accesskit();
        ctx
    }

    #[test]
    fn an_actor_says_several_things_and_none_twice() {
        let mut notices = Notices::default();
        for (by, text) in [("greets", "one"), ("greets", "two"), ("other", "one"), ("greets", "one")] {
            notices.add(said(by, text));
        }
        assert_eq!(notices.list, [said("greets", "two"), said("other", "one"), said("greets", "one")]);
        notices.add(notice("greets", "of the app"));
        assert_eq!(notices.list.len(), 4, "a script with the title of a notice takes none of the app away");
    }

    #[test]
    fn notices_stand_where_no_terminal_is() {
        let mut notices = Notices { size: Some(vec2(360.0, 80.0)), ..Notices::default() };
        assert_eq!(notices.place(window(), 1), Some(USUAL));
        let below = Rect::from_min_max(egui::pos2(0.0, 300.0), egui::pos2(1_000.0, 600.0));
        notices.clear = (1, vec![below]);
        assert_eq!(notices.place(window(), 1), Some(Align2::CENTER_TOP), "a terminal along the lower edge");
        assert_eq!(notices.place(window(), 2), Some(USUAL), "it was not drawn in this pass");
        notices.clear = (1, vec![window()]);
        assert_eq!(notices.place(window(), 1), None);
        notices.size = None;
        assert!(notices.is_unmeasured(1), "it is measured before it could cover one");
    }

    #[test]
    fn what_a_script_says_names_it_and_covers_no_terminal() {
        let ctx = context();
        let has = |texts: &[String], text: &str| texts.iter().any(|shown| shown == text);
        frame(&ctx, 0.0, |ui| say(ui.ctx(), "greets", "3V3 dipped"));
        // it is measured first, unseen
        frame(&ctx, 0.1, |ui| show(ui.ctx()));
        let texts = frame(&ctx, 0.15, |ui| show(ui.ctx()));
        assert!(has(&texts, "greets") && has(&texts, "3V3 dipped"), "{texts:?}");

        let mut texts = Vec::new();
        for pass in 2..5 {
            texts = frame(&ctx, f64::from(pass) / 10.0, |ui| {
                keep_clear(ui.ctx(), window());
                show(ui.ctx());
            });
        }
        assert!(!has(&texts, "3V3 dipped"), "a terminal fills the window: {texts:?}");
        frame(&ctx, 0.6, |ui| raise(ui.ctx(), "Not saved", "the disk is full"));
        for pass in 7..10 {
            texts = frame(&ctx, f64::from(pass) / 10.0, |ui| {
                keep_clear(ui.ctx(), window());
                show(ui.ctx());
            });
        }
        assert!(has(&texts, "Not saved"), "what went wrong shows still: {texts:?}");
    }

    #[test]
    fn a_notice_leaves_the_keyboard_where_it_is() {
        let ctx = context();
        let (field, mut text) = (Id::unique("field"), String::new());
        for pass in 0..4 {
            frame(&ctx, f64::from(pass) / 10.0, |ui| {
                let typed = ui.add(egui::TextEdit::singleline(&mut text).id(field));
                match pass {
                    0 => typed.request_focus(),
                    1 => say(ui.ctx(), "greets", "hello"),
                    _ => {}
                }
                show(ui.ctx());
            });
        }
        assert_eq!(ctx.memory(|memory| memory.focused()), Some(field));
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
