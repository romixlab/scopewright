//! The stage as a window draws it: the real widgets over the session the script plays on, where the script arranged them.

use super::Timelines;
use egui::{Rect, Ui, UiBuilder};
use std::time::Duration;
use sw_api_types::TileNumber;
use sw_commands::{Commands, StageDesk, StageShown, StageState, StageStop, StartStage};
use sw_layouts::tiles::{Axis, Node};
use sw_panels::Home;
use ve_basics::calls::im_promise::Runtime;
use ve_theme::Tokens;
use ve_widget::Widget;
use ve_widget::context::Context;

/// The longest the stage waits for its next frame: the script is held once its page is off the screen for longer than a few of
/// these.
const FRAME_WITHIN: Duration = Duration::from_secs(1);

/// What a frame of the stage came to.
pub(crate) enum Look {
    /// It was drawn.
    Shown,
    /// It is to start from its beginning.
    Anew {
        /// It is held there until Play.
        is_held: bool,
    },
    /// The script stopped.
    Stopped(StageStop),
}

/// A script that plays, and its widgets.
pub(crate) struct StageView {
    stage: StartStage,
    /// The widgets over the session of this pass.
    pass: Option<Pass>,
    timelines: Timelines,
    /// It is held because its window is minimized, not by the person.
    rests: bool,
}

impl StageView {
    /// Plays `text` over the app of `commands`; the window of `ctx` draws it, its timelines made by `timelines`.
    pub(crate) fn play(ctx: &egui::Context, commands: &Commands, (text, timelines): (&str, Timelines)) -> Self {
        let ctx = ctx.clone();
        Self {
            stage: commands.play_start_page(text.to_owned(), move || ctx.request_repaint()),
            pass: None,
            timelines,
            rests: false,
        }
    }

    /// Whether the person holds it.
    pub(crate) fn is_paused(&self) -> bool {
        self.stage.is_paused() && !self.rests
    }

    pub(crate) fn pause(&mut self, is_paused: bool) {
        self.rests = false;
        self.stage.pause(is_paused);
    }

    /// Holds it while its window is minimized, when it plays, and lets it go on after.
    pub(crate) fn rest(&mut self, is_minimized: bool) {
        if is_minimized && !self.stage.is_paused() {
            self.pause(true);
            self.rests = true;
        } else if !is_minimized && self.rests {
            self.pause(false);
        }
    }

    /// Draws it in `area` of `ui`. Its widgets call on `runtime` and draw as those of the window `home`.
    pub(crate) fn show(&mut self, ui: &mut Ui, area: Rect, (runtime, home): (&Runtime, &Home)) -> Look {
        self.stage.drawn();
        ui.ctx().request_repaint_after(FRAME_WITHIN);
        match self.stage.state() {
            StageState::Checks => {
                let mut ui = ui.new_child(UiBuilder::new().max_rect(area));
                ve_theme::props::hint(&mut ui, "The page starts");
            }
            StageState::Plays(shown) => {
                if self.pass.as_ref().is_none_or(|pass| pass.number != shown.pass) {
                    self.pass = Some(Pass::new(ui.ctx(), &shown, (runtime, home)));
                }
                if let (Some(pass), Some(root)) = (&mut self.pass, shown.desk.root()) {
                    pass.follow(&shown.desk, &root, self.timelines);
                    pass.node(ui, area, (&root, &shown.desk));
                }
            }
            StageState::Stopped(stop) => {
                self.pass = None;
                return Look::Stopped(stop);
            }
        }
        Look::Shown
    }
}

/// The widgets over the session of one pass.
struct Pass {
    number: u32,
    cx: Context,
    tiles: Vec<(TileNumber, Box<dyn Widget>)>,
}

impl Pass {
    fn new(ctx: &egui::Context, shown: &StageShown, (runtime, home): (&Runtime, &Home)) -> Self {
        let window = (ctx.clone(), home.render_state());
        Self {
            number: shown.pass,
            cx: sw_panels::context(shown.commands.clone(), runtime.clone(), window),
            tiles: Vec::new(),
        }
    }

    /// Makes the widgets of the tiles that came to `desk`, whose tiles are in `root`, and drops those of the tiles that went.
    fn follow(&mut self, desk: &StageDesk, root: &Node, timelines: Timelines) {
        let there = root.tiles();
        self.tiles.retain(|(tile, _)| there.contains(tile));
        for tile in there {
            if self.tiles.iter().any(|(known, _)| *known == tile) {
                continue;
            }
            let mut widget = widget_of(desk, tile).unwrap_or_else(timelines);
            widget.init(&self.cx);
            self.tiles.push((tile, widget));
        }
        for (_, widget) in &mut self.tiles {
            widget.logic(&self.cx);
        }
    }

    /// Draws `node` of `desk` in `area`: a split by the weights of its parts, tabs under their names.
    fn node(&mut self, ui: &mut Ui, area: Rect, (node, desk): (&Node, &StageDesk)) {
        match node {
            Node::Split { axis, parts } => {
                let whole: f32 = parts.iter().map(|part| part.weight).sum();
                let gap = Tokens::of_ui(ui).space.s;
                let mut from = 0.0;
                for part in parts {
                    let to = from + part.weight / whole.max(f32::EPSILON);
                    self.node(ui, share_of(area, *axis, (from, to)).shrink(gap / 2.0), (&part.node, desk));
                    from = to;
                }
            }
            Node::Tabs { tabs, front } => {
                let Some(front) = front.or_else(|| tabs.first().copied()) else {
                    return;
                };
                let mut ui = ui.new_child(UiBuilder::new().id_salt(("stage", self.number, front.0)).max_rect(area));
                ui.set_clip_rect(ui.clip_rect().intersect(area));
                if tabs.len() > 1 {
                    ui.horizontal(|ui| {
                        for (tile, widget) in self.tiles.iter().filter(|(tile, _)| tabs.contains(tile)) {
                            if ui.selectable_label(*tile == front, widget.widget_text()).clicked() {
                                desk.bring_to_front(*tile);
                            }
                        }
                    });
                }
                let id = ui.scope_id();
                if let Some((_, widget)) = self.tiles.iter_mut().find(|(tile, _)| *tile == front) {
                    widget.ui(&mut ui, &self.cx, id);
                }
            }
        }
    }
}

/// The widget in `tile` of `desk`; `None` for a timeline, which has no kind of its own. The stage opens only kinds that draw
/// tracks.
fn widget_of(desk: &StageDesk, tile: TileNumber) -> Option<Box<dyn Widget>> {
    let shown = desk.widget(tile)?;
    sw_panels::widget_kind(&shown.kind).map(|kind| (kind.spawn)(shown.source.as_ref()))
}

/// The part of `area` from `from` to `to`, shares of its length along `axis`.
fn share_of(area: Rect, axis: Axis, (from, to): (f32, f32)) -> Rect {
    let along = |range: egui::Rangef| egui::Rangef::new(range.min + range.span() * from, range.min + range.span() * to);
    match axis {
        Axis::Row => Rect::from_x_y_ranges(along(area.x_range()), area.y_range()),
        Axis::Column => Rect::from_x_y_ranges(area.x_range(), along(area.y_range())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn the_parts_of_a_split_lie_side_by_side() {
        let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 50.0));
        assert_eq!(share_of(area, Axis::Row, (0.0, 0.25)), Rect::from_min_size(pos2(10.0, 20.0), vec2(25.0, 50.0)));
        assert_eq!(share_of(area, Axis::Column, (0.5, 1.0)), Rect::from_min_size(pos2(10.0, 45.0), vec2(100.0, 25.0)));
    }
}
