//! What the Inspector of a window shows: the details of what was picked last, whichever widget it was picked in.
//!
//! A window with an Inspector calls [begin] before it draws and [settle] after. A widget that is drawn between the two
//! finds the Inspector there ([is_here]): each frame it offers the details of what is picked in it ([offer]), it says when
//! something was picked ([pick]), and it asks for the panel where an act needs it ([open]). In a window without an
//! Inspector [is_here] is false, and the widget keeps a place for its details itself.
//!
//! The Inspector draws before the tiles, so it shows what the frame before offered. A widget that is not drawn any more, as
//! its page is left, its tile closed or its project another than the one in front, offers nothing: its details go with it.
//!
//! The two sides meet in egui's data, per window, as a timeline and its app bar do. Only weak references are kept there: a
//! widget that is closed is gone at once.

use egui::{Context, Id, Rect, Ui, UiBuilder, vec2};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use ve_theme::UiExt as _;

/// Most widgets that offer details in one frame of a window.
const OFFERS_MAX: usize = 64;

/// What the Inspector can draw.
pub trait Inspected: Send {
    /// Draws the details into the room that `ui` has. They scroll by themselves.
    fn ui(&mut self, ui: &mut Ui);
}

/// The details of a widget, which the widget and the Inspector share. The Inspector locks them while it draws them.
pub type Details = Arc<Mutex<dyn Inspected>>;

/// Details as they are remembered.
type Known = Weak<Mutex<dyn Inspected>>;

/// What the Inspector of a window and the widgets beside it share.
#[derive(Default)]
struct Shared {
    /// The details offered in this frame so far.
    offered: Vec<Known>,
    /// Those the Inspector shows in this frame.
    shown: Option<Known>,
    /// Those something was picked in, the last one last.
    picked: Vec<Known>,
    /// An act needs the panel, which may be closed.
    is_needed: bool,
    /// Whether the panel was open after the last frame.
    is_open: bool,
}

impl Shared {
    /// Of the details offered, those that something was picked in last; before a pick, the first ones.
    fn last_picked(&self) -> Option<Known> {
        let is_offered = |known: &&Known| self.offered.iter().any(|offered| offered.ptr_eq(known));
        self.picked.iter().rev().find(is_offered).or(self.offered.first()).cloned()
    }

    fn pick(&mut self, details: &Details) {
        let details = Arc::downgrade(details);
        self.picked.retain(|known| known.strong_count() > 0 && !known.ptr_eq(&details));
        self.picked.push(details);
    }
}

/// The Inspector of a window, or of one of several windows that are drawn into one.
#[derive(Clone, Default)]
struct Inspector(Arc<Mutex<Shared>>);

impl Inspector {
    fn with<R>(&self, does: impl FnOnce(&mut Shared) -> R) -> R {
        does(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The key of the Inspector that the window `ctx` draws is drawing beside its widgets.
fn running_key(ctx: &Context) -> Id {
    Id::unique("sw_panels::inspected::running").with(ctx.viewport_id())
}

/// The Inspector beside the widget being drawn; `None` in a window that has none.
fn running(ctx: &Context) -> Option<Inspector> {
    // asked before the data is locked: it asks the context too
    let key = running_key(ctx);
    ctx.data(|data| data.get_temp::<Inspector>(key))
}

/// Whether the window has an Inspector, open or closed, beside the widget being drawn.
pub fn is_here(ctx: &Context) -> bool {
    running(ctx).is_some()
}

/// Offers `details` to the Inspector beside the widget being drawn. The widget calls it in each frame while something is
/// picked in it.
pub fn offer(ctx: &Context, details: &Details) {
    let Some(inspector) = running(ctx) else { return };
    let details = Arc::downgrade(details);
    inspector.with(|shared| {
        let is_new = !shared.offered.iter().any(|offered| offered.ptr_eq(&details));
        if is_new && shared.offered.len() < OFFERS_MAX {
            shared.offered.push(details);
        }
    });
}

/// Says that something was picked now in the widget of `details`: they show in the place of all others. It does not open
/// the panel.
pub fn pick(ctx: &Context, details: &Details) {
    let Some(inspector) = running(ctx) else { return };
    inspector.with(|shared| shared.pick(details));
    ctx.request_repaint();
}

/// Opens the panel at `details`: an act began that is done there, or has something to say there.
pub fn open(ctx: &Context, details: &Details) {
    let Some(inspector) = running(ctx) else { return };
    inspector.with(|shared| {
        shared.pick(details);
        shared.is_needed = true;
    });
    ctx.request_repaint();
}

/// Begins a frame of the window `ctx` draws, which has an Inspector: the details to draw in it, `None` while nothing is
/// picked. `scope` is the one of the window's shell, which keeps apart windows that are drawn into one.
pub fn begin(ctx: &Context, scope: Option<&str>) -> Option<Details> {
    let (running, key) = (running_key(ctx), Id::unique("sw_panels::inspected").with((ctx.viewport_id(), scope)));
    let inspector = ctx.data_mut(|data| {
        let inspector = data.get_temp_mut_or_default::<Inspector>(key).clone();
        data.insert_temp(running, inspector.clone());
        inspector
    });
    inspector.with(|shared| {
        shared.shown = shared.last_picked();
        shared.offered.clear();
        shared.shown.as_ref().and_then(Weak::upgrade)
    })
}

/// Ends the frame that [begin] began, the panel open now where `is_open`: draws again where other details are offered than
/// it showed. Whether the window is to open the panel.
pub fn settle(ctx: &Context, is_open: bool) -> bool {
    let key = running_key(ctx);
    let Some(inspector) = ctx.data_mut(|data| data.remove_temp::<Inspector>(key)) else {
        return false;
    };
    let (is_other, is_needed) = inspector.with(|shared| {
        let is_same = match (&shared.shown, &shared.last_picked()) {
            (None, None) => true,
            (Some(shown), Some(next)) => shown.ptr_eq(next),
            _ => false,
        };
        let was_open = core::mem::replace(&mut shared.is_open, is_open);
        (!is_same || was_open != is_open, core::mem::take(&mut shared.is_needed))
    });
    if is_other {
        ctx.request_repaint();
    }
    is_needed && !is_open
}

/// Draws `details` into the panel, which `ui` is the content of, as high as the panel is: so they scroll by themselves, and
/// what the panel scrolls by stays at its top.
pub fn show(ui: &mut Ui, details: &Details) {
    // the margins the panel has above and below its content
    let margins = 2.0 * ui.tokens().space.s;
    let height = (ui.clip_rect().height() - margins).max(0.0);
    let room = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), height));
    ui.scope_builder(UiBuilder::new().max_rect(room), |ui| {
        details.lock().unwrap_or_else(PoisonError::into_inner).ui(ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Details that say one word.
    struct Says(&'static str);

    impl Inspected for Says {
        fn ui(&mut self, ui: &mut Ui) {
            ui.label(self.0);
        }
    }

    fn says(word: &'static str) -> Details {
        Arc::new(Mutex::new(Says(word)))
    }

    fn is(shown: Option<&Details>, details: &Details) -> bool {
        shown.is_some_and(|shown| Arc::ptr_eq(shown, details))
    }

    /// Draws a frame of a window whose widgets do what `tiles` does; what its Inspector showed, and whether it is to open.
    fn frame(ctx: &Context, is_open: bool, tiles: impl Fn(&Context)) -> (Option<Details>, bool) {
        let mut out = (None, false);
        let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| {
            let shown = begin(ui.ctx(), None);
            tiles(ui.ctx());
            out = (shown, settle(ui.ctx(), is_open));
        });
        drawn.textures_delta.clear();
        out
    }

    #[test]
    fn what_was_picked_last_shows_until_it_is_offered_no_more() {
        let (ctx, one, two) = (Context::default(), says("one"), says("two"));
        let both = |ctx: &Context| {
            offer(ctx, &one);
            offer(ctx, &two);
        };
        assert!(frame(&ctx, true, both).0.is_none(), "nothing was offered before the first frame");
        frame(&ctx, true, |ctx| {
            both(ctx);
            pick(ctx, &one);
            pick(ctx, &two);
        });
        assert!(is(frame(&ctx, true, both).0.as_ref(), &two), "the last pick");
        frame(&ctx, true, |ctx| {
            both(ctx);
            pick(ctx, &one);
        });
        assert!(is(frame(&ctx, true, |ctx| offer(ctx, &two)).0.as_ref(), &one), "picked again");
        assert!(is(frame(&ctx, true, |_| {}).0.as_ref(), &two), "the first is offered no more");
        assert!(frame(&ctx, true, |_| {}).0.is_none(), "neither is the second");
    }

    #[test]
    fn a_pick_leaves_the_panel_closed_and_an_act_opens_it_once() {
        let (ctx, one) = (Context::default(), says("one"));
        let picked = frame(&ctx, false, |ctx| {
            offer(ctx, &one);
            pick(ctx, &one);
        });
        assert!(!picked.1);
        assert!(frame(&ctx, false, |ctx| open(ctx, &one)).1);
        assert!(!frame(&ctx, false, |ctx| offer(ctx, &one)).1, "asked once");
        assert!(!frame(&ctx, true, |ctx| open(ctx, &one)).1, "it is open");
    }

    #[test]
    fn a_window_without_an_inspector_takes_no_details() {
        let (ctx, one) = (Context::default(), says("one"));
        let mut was_here = true;
        let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| {
            was_here = is_here(ui.ctx());
            offer(ui.ctx(), &one);
            open(ui.ctx(), &one);
        });
        drawn.textures_delta.clear();
        assert!(!was_here);
        let (shown, opens) = frame(&ctx, false, |ctx| assert!(is_here(ctx), "between begin and settle"));
        assert!(shown.is_none() && !opens);
    }

    #[test]
    fn a_widget_that_is_closed_is_not_kept() {
        let ctx = Context::default();
        let one = says("one");
        frame(&ctx, true, |ctx| {
            offer(ctx, &one);
            pick(ctx, &one);
        });
        assert_eq!(Arc::strong_count(&one), 1, "the window holds no widget");
        drop(one);
        assert!(frame(&ctx, true, |_| {}).0.is_none());
    }
}
