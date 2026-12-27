//! What the widgets under a drawing are asked and tell.

use eframe::egui::Context;
use sw_across::{Across, WindowId};
use ve_picture::{Outline, Question};

use super::board::{Followed, with_board};
use sw_scene_ui::context::{self, Under};
use sw_scene_ui::scene::Shown;

/// Most drawings asked about at once: past it the oldest tell nothing.
const ASKS_MAX: usize = 16;

/// What was asked about one drawing, told from the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AskId(u64);

/// What the widgets of a window are asked about a drawing there.
pub(super) enum Asked {
    /// The window asks them in its next frame.
    Wanted(WindowId, Outline),
    /// They answer in the frames to come.
    Waiting(WindowId, Question),
    /// They answered.
    Told(Under),
}

impl Asked {
    /// Asks the widgets of the window `ctx` draws about `outline`.
    pub(super) fn of(ctx: &Context, outline: &Outline) -> Self {
        match context::ask(ctx, outline) {
            Some(question) => Self::Waiting(WindowId::of(ctx), question),
            None => Self::Told(Under::default()),
        }
    }

    /// The window that has yet to answer.
    fn window(&self) -> Option<WindowId> {
        match self {
            Self::Wanted(window, _) | Self::Waiting(window, _) => Some(*window),
            Self::Told(_) => None,
        }
    }
}

/// What a window does next for a drawing.
enum Step {
    Ask(Outline),
    Hear(Question),
}

impl Step {
    /// Does it in the window `ctx` draws, `shown`; `None` while there is no answer.
    fn take(self, ctx: &Context, shown: &Shown) -> Option<Asked> {
        match self {
            Self::Ask(outline) => Some(Asked::of(ctx, &outline)),
            Self::Hear(question) => context::told(ctx, question, &shown.tiles).map(Asked::Told),
        }
    }
}

/// What the widgets are asked about each drawing that nothing took yet.
#[derive(Default)]
pub(super) struct Asks {
    list: Vec<(AskId, Asked)>,
    last: u64,
}

impl Asks {
    /// Takes in what was `asked` about a drawing.
    pub(super) fn add(&mut self, asked: Asked) -> AskId {
        self.last = self.last.wrapping_add(1);
        let ask = AskId(self.last);
        self.list.push((ask, asked));
        let over = self.list.len().saturating_sub(ASKS_MAX);
        self.list.drain(..over);
        ask
    }

    /// What `window` is to do.
    fn steps(&self, window: WindowId) -> Vec<(AskId, Step)> {
        let mine = self.list.iter().filter(|(_, asked)| asked.window() == Some(window));
        let step = |(ask, asked): &(AskId, Asked)| match asked {
            Asked::Wanted(_, outline) => Some((*ask, Step::Ask(outline.clone()))),
            Asked::Waiting(_, question) => Some((*ask, Step::Hear(*question))),
            Asked::Told(_) => None,
        };
        mine.filter_map(step).collect()
    }

    /// Takes in where `ask` is now, unless it was dropped meanwhile.
    fn settle(&mut self, ask: AskId, asked: Asked) {
        if let Some((_, known)) = self.list.iter_mut().find(|(known, _)| *known == ask) {
            *known = asked;
        }
    }

    /// What was told on `ask`, given once; `None` while its window, among `open`, has yet to answer.
    fn take(&mut self, ask: AskId, open: &[WindowId]) -> Option<Under> {
        let Some(at) = self.list.iter().position(|(known, _)| *known == ask) else {
            return Some(Under::default());
        };
        if self.list[at].1.window().is_some_and(|window| open.contains(&window)) {
            return None;
        }
        match self.list.remove(at).1 {
            Asked::Told(under) => Some(under),
            Asked::Wanted(..) | Asked::Waiting(..) => Some(Under::default()),
        }
    }

    /// Drops all but `live`.
    pub(super) fn keep(&mut self, live: &[AskId]) {
        self.list.retain(|(ask, _)| live.contains(ask));
    }
}

/// Has the widgets of `window` asked about `outline`, which the person did not draw just now.
pub(super) fn want_told(ctx: &Context, window: WindowId, outline: Outline) -> AskId {
    let ask = with_board(ctx, |board| board.asks.add(Asked::Wanted(window, outline)));
    Across::of(ctx).wake_window(window);
    ask
}

/// Asks the widgets of the window `ctx` draws, `shown`, about the drawings made there, and takes their answers.
pub(super) fn follow_asked(ctx: &Context, shown: &Shown) {
    let own = WindowId::of(ctx);
    let steps = with_board(ctx, |board| board.asks.steps(own));
    if steps.is_empty() {
        return;
    }
    // the widgets are asked without the board's lock
    let done: Vec<(AskId, Asked)> = steps.into_iter().filter_map(|(ask, step)| Some((ask, step.take(ctx, shown)?))).collect();
    let is_told = done.iter().any(|(_, asked)| asked.window().is_none());
    let is_waiting = with_board(ctx, |board| {
        for (ask, asked) in done {
            board.asks.settle(ask, asked);
        }
        !board.asks.steps(own).is_empty()
    });
    if is_told {
        Across::of(ctx).change(|_: &mut Followed| ());
    }
    if is_waiting {
        ctx.request_repaint();
    }
}

/// What the widgets under the drawing of `ask` told, once they did; given once. Those of a window that is not among
/// `open` tell nothing more.
pub(super) fn take_told(ctx: &Context, ask: AskId, open: &[WindowId]) -> Option<Under> {
    with_board(ctx, |board| board.asks.take(ask, open))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{ViewportId, pos2};
    use ve_picture::Tool;
    use ww_si::Count;

    fn drawn() -> Outline {
        Outline::new(ViewportId::ROOT, Tool::Rectangle, &[pos2(10.0, 10.0), pos2(90.0, 60.0)]).expect("a drag")
    }

    /// Every kind of tile a layout or a menu opens is in the tables: one that is not would be blank in each report.
    #[test]
    fn every_tile_the_app_opens_is_known() {
        let menus = [
            sw_agent_ui::AGENT_INFO,
            sw_actors_ui::AGENTS_INFO,
            sw_data_ui::DATA_INFO,
            sw_decode_ui::DECODERS_INFO,
            sw_devices_ui::DEVICES_INFO,
            sw_portwright_ui::farm::FARM_INFO,
        ];
        let of_menus = menus.into_iter().map(|info| (info.spawn_fn)());
        let of_layouts = sw_panels::widget_kinds().map(|kind| (kind.spawn)(None));
        let own: [Box<dyn ve_app::prelude::Widget>; 2] = [
            Box::new(sw_timeline_ui::TimelinePanel::default()),
            Box::new(sw_timeline_ui::DemoXyWidget::default()),
        ];
        for widget in of_menus.chain(of_layouts).chain(own) {
            let (kind, title) = (widget.typetag_name(), widget.base_title());
            assert!(context::is_known(widget.as_ref()), "{kind}, titled {title}, is in no table");
        }
    }

    #[test]
    fn a_new_drawing_leaves_what_the_one_before_was_told() {
        let across = Across::default();
        let ctx = Context::default();
        let _joined = across.join(&ctx);
        let here = WindowId::of(&ctx);
        let told = |more| Under { left_out: Count::new(more), ..Under::default() };
        let mut asks = Asks::default();
        let first = asks.add(Asked::Told(told(1)));
        let second = asks.add(Asked::Wanted(here, drawn()));
        assert_eq!(asks.take(first, &[here]), Some(told(1)));
        assert_eq!(asks.take(second, &[here]), None, "it has yet to answer");
        asks.settle(second, Asked::Told(told(2)));
        assert_eq!(asks.take(second, &[here]), Some(told(2)));
        assert_eq!(asks.take(second, &[here]), Some(Under::default()), "given once");
    }

    #[test]
    fn a_closed_window_tells_nothing_more() {
        let across = Across::default();
        let ctx = Context::default();
        let _joined = across.join(&ctx);
        let mut asks = Asks::default();
        let ask = asks.add(Asked::Wanted(WindowId::of(&ctx), drawn()));
        assert_eq!(asks.take(ask, &[]), Some(Under::default()));
    }

    #[test]
    fn asks_are_bounded_and_go_with_their_drawing() {
        let mut asks = Asks::default();
        let all: Vec<AskId> = (0..=ASKS_MAX).map(|_| asks.add(Asked::Told(Under::default()))).collect();
        assert_eq!(asks.list.len(), ASKS_MAX);
        assert!(asks.list.iter().all(|(ask, _)| *ask != all[0]), "the oldest goes");
        asks.keep(&all[2..3]);
        assert_eq!(asks.list.len(), 1);
    }
}
