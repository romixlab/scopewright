//! A part in the hand of the person: picked, removed, opened for what stands in it, or dropped from a device's panel.

use crate::arrange::OpenBoard;
use crate::ask::Ask;
use crate::draw::{Drawing, Room};
use crate::nest::{is_group, name_of};
use crate::palette::addition;
use crate::view::PanelView;
use egui::{Context, Key, Modifiers, Popup, Pos2, Rect, Response, Role, Sense, StrokeKind, Ui, UiBuilder, WidgetInfo};
use sw_fields_ui::{dragged_item, offer_item};
use sw_panel_files::step::Step;
use sw_panel_files::{Count, Index, NodeIndex, Position};
use ve_board::{BlockId, Board, Geometry, shown_columns};
use ve_board_ui::{BoardView, Style};
use ve_theme::{Tip, Tokens};

/// The entry and the button that remove a part.
pub(crate) const REMOVE: &str = "Remove";
/// The entry and the button that arrange what stands in a part.
pub(crate) const INSIDE: &str = "Arrange inside";
/// What a part with no others in it says to [INSIDE].
pub(crate) const NO_BOARD: &str = "No other parts stand in this part";

impl Drawing<'_> {
    /// Whether a part that stands in `room` is picked by a click: in a board its block is, and nothing is in a board at rest.
    pub(crate) fn is_in_hand(&self, ui: &Ui, room: Room) -> bool {
        self.view.arranging.is_on() && ui.is_enabled() && !matches!(room, Room::Cell { .. })
    }

    /// The part `at`, which stands in the order of the text, to pick.
    pub(crate) fn in_order(&mut self, ui: &mut Ui, at: NodeIndex, room: Room) {
        let view = self.view;
        let Some((node, _)) = view.node(at) else { return };
        let is_group = is_group(&node.kind);
        // a group lies under its parts, so that each of them is picked by itself
        let sense = if is_group { Sense::click() } else { Sense::hover() };
        // an id that does not count what stands above, so that a line that comes there does not take the keyboard away
        let builder = UiBuilder::new().sense(sense).scope_id(ui.scope_id().with("part in order"));
        let scope = ui.scope_builder(builder, |ui| {
            if !is_group {
                rest(ui);
            }
            self.node(ui, at, room);
        });
        let shown = scope.response;
        let part = if is_group {
            shown
        } else {
            ui.interact(shown.rect, shown.id.with("part"), Sense::click())
        };
        let name = format!("{}, a part in the order of the text", name_of(node));
        part.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        if part.clicked() || part.secondary_clicked() {
            part.request_focus();
        }
        let is_picked = view.arranging.picked() == Some(node.id.as_str());
        if is_picked || part.hovered() {
            let tokens = Tokens::of_ui(ui);
            let color = if is_picked { tokens.colors.accent } else { tokens.colors.line };
            ui.painter()
                .rect_stroke(part.rect, tokens.radius.s, (tokens.stroke.medium, color), StrokeKind::Outside);
        }
        self.part(&part, at);
    }

    /// Takes what the person does to the blocks of the board `at` beside moving them.
    pub(crate) fn blocks(&mut self, ui: &Ui, at: NodeIndex, board: &BoardView) {
        if !board.is_editing() || board.is_dragging() {
            return;
        }
        let view = self.view;
        for child in view.children(at) {
            let block = view.node(*child).map(|(node, _)| board.block_id(&BlockId::from(node.id.as_str())));
            if let Some(response) = block.and_then(|id| ui.ctx().read_response(id)) {
                self.part(&response, *child);
            }
        }
    }

    /// Takes what the person does to the part `at`, drawn as `response`: to pick it, its keys and its menu.
    fn part(&mut self, response: &Response, at: NodeIndex) {
        let view = self.view;
        let Some((node, _)) = view.node(at) else { return };
        let is_held = response.has_focus();
        if (is_held || response.secondary_clicked()) && view.arranging.picked() != Some(node.id.as_str()) {
            self.asks.push(Ask::Pick(node.id.clone()));
        }
        let chosen = Popup::context_menu(response).show(|ui| menu(ui, view, at)).and_then(|shown| shown.inner);
        let asked = chosen.or_else(|| if is_held { keys(&response.ctx, view, at) } else { None });
        self.asks.extend(asked);
    }

    /// Takes an item that is dragged over the board `at`, drawn in `rect`, to the place under the pointer.
    pub(crate) fn drop_on_board(&mut self, ui: &Ui, at: NodeIndex, (open, rect): (&OpenBoard, Rect)) {
        if !open.view.is_editing() || dragged_item(ui.ctx()).is_none() || !ui.rect_contains_pointer(rect) {
            return;
        }
        let Some((node, _)) = self.view.node(at) else { return };
        self.is_over_board = true;
        let near = ui.ctx().pointer_latest_pos().and_then(|pointer| match open.editor.board() {
            Board::Grid(grid) => cell(rect, pointer, (grid.columns, grid.row, open.view_style())),
            Board::Free(_) => self.point(ui, at, (open, rect), pointer),
        });
        self.drop_on(ui, rect, (Some(node.id.clone()), near));
    }

    /// Takes an item that is dragged over the panel, in `rect`, but over none of its boards: it goes where a click in the list
    /// puts it.
    pub(crate) fn drop_on_panel(&mut self, ui: &Ui, rect: Rect) {
        if self.view.arranging.is_on() && !self.is_over_board {
            let into = self.view.container().map(|node| node.id.clone());
            self.drop_on(ui, rect, (into, None));
        }
    }

    fn drop_on(&mut self, ui: &Ui, rect: Rect, to: (Option<String>, Option<Position>)) {
        let Some(item) = dragged_item(ui.ctx()) else { return };
        let fits = self.palette.fitting(&self.view.seats, &item);
        let does = fits
            .as_ref()
            .map(|(word, _)| format!("Adds a {} of {}", word.text(), item.path))
            .unwrap_or_default();
        let takes = fits.as_ref().map(drop).map_err(String::as_str);
        let id = ui.scope_id().with(("panel drop", &to.0));
        if offer_item(ui, id, rect, (&does, takes)).is_some()
            && let Ok((word, device)) = fits
        {
            self.asks.push(addition(self.view, word, (&device, &item.path), to));
        }
    }

    /// The point of the free area `at` under the `pointer`. A wide area may be scrolled: a block in it tells where it begins.
    fn point(&self, ui: &Ui, at: NodeIndex, (open, rect): (&OpenBoard, Rect), pointer: Pos2) -> Option<Position> {
        let begin = self.view.children(at).iter().find_map(|child| {
            let (node, _) = self.view.node(*child)?;
            let Some(Position::Points { x, y, .. }) = node.position else {
                return None;
            };
            let block = ui.ctx().read_response(open.view.block_id(&BlockId::from(node.id.as_str())))?;
            Some(block.rect.min - egui::vec2(x.get().into(), y.get().into()))
        });
        let away = pointer - begin.unwrap_or(rect.min);
        Some(Position::Points {
            x: Count::new(whole(away.x)),
            y: Count::new(whole(away.y)),
            width: Count::new(1),
            height: Count::new(1),
        })
    }
}

/// Has what is drawn in `ui` next keep its look and take neither clicks nor the keyboard: the parts do not act while they are
/// arranged.
pub(crate) fn rest(ui: &mut Ui) {
    ui.visuals_mut().disabled_alpha = 1.0;
    ui.disable(); // spirit-level: allow(U0005) the part around it answers, and the lock on the head says why it rests
}

/// The cell of a grid drawn in `rect` under the `pointer`. `None` in a tile so narrow that it shows fewer columns than
/// the file has.
fn cell(rect: Rect, pointer: Pos2, (columns, row, style): (u32, ve_board::Pt, Style)) -> Option<Position> {
    if shown_columns(columns, rect.width(), style.cell_min) != columns {
        return None;
    }
    let geometry = Geometry { width: rect.width(), columns, row, gap: style.gap };
    let away = pointer - rect.min;
    let (column, row) = geometry.cell_at(away.x, away.y);
    Some(Position::Cell {
        column: Index::new(u8::try_from(column.max(0)).ok()?),
        row: Index::new(u16::try_from(row.max(0)).ok()?),
        columns: Count::new(1),
        rows: Count::new(1),
    })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast of a float stops at the ends of the range"
)]
const fn whole(points: f32) -> u16 {
    points as u16
}

/// The menu of the part `at`; the entry chosen.
fn menu(ui: &mut Ui, view: &PanelView, at: NodeIndex) -> Option<Ask> {
    let (node, _) = view.node(at)?;
    let board = view.room_in(at);
    let inside = ui.add_enabled(board.is_some(), egui::Button::new(INSIDE));
    let about = "Its own parts are moved, resized, added and removed then. Enter does the same.";
    let off = board.is_none().then_some(NO_BOARD);
    if Tip::new(INSIDE).text(about).off_because(off).show(inside).clicked() {
        ui.close();
        return board.map(|board| Ask::Inside(Some(board.id.clone())));
    }
    let about = "Takes the part and what stands in it out of the file. Delete does the same, and an undo brings it back.";
    if Tip::new(REMOVE).text(about).show(ui.button(REMOVE)).clicked() {
        ui.close();
        return Some(Ask::Step(Step::Remove(node.id.clone())));
    }
    None
}

/// What a key asks of the part `at`, which has the keyboard.
fn keys(ctx: &Context, view: &PanelView, at: NodeIndex) -> Option<Ask> {
    let (node, _) = view.node(at)?;
    let pressed = |key| ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key));
    if pressed(Key::Delete) || pressed(Key::Backspace) {
        return Some(Ask::Step(Step::Remove(node.id.clone())));
    }
    let board = view.room_in(at)?;
    pressed(Key::Enter).then(|| Ask::Inside(Some(board.id.clone())))
}

#[cfg(test)]
mod tests {
    use super::{Position, cell, whole};
    use egui::{Rect, pos2};
    use ve_board::Pt;
    use ve_board_ui::Style;

    #[test]
    fn the_pointer_tells_the_cell_it_is_over() {
        let style = Style::default();
        let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(482.0, 420.0));
        let at = |x, y| match cell(rect, pos2(x, y), (4, Pt(40), style)) {
            Some(Position::Cell { column, row, .. }) => Some((column.get(), row.get())),
            _ => None,
        };
        assert_eq!(at(11.0, 21.0), Some((0, 0)));
        assert_eq!(at(480.0, 105.0), Some((3, 2)));
        assert_eq!(at(0.0, 0.0), Some((0, 0)), "past the edge is at the edge");
        let narrow = Rect::from_min_max(pos2(0.0, 0.0), pos2(60.0, 400.0));
        assert!(cell(narrow, pos2(5.0, 5.0), (4, Pt(40), style)).is_none(), "a packed grid has other cells");
    }

    #[test]
    fn a_point_stays_on_the_numbers_of_a_panel() {
        assert_eq!((whole(-3.0), whole(17.9), whole(1.0e9)), (0, 17, u16::MAX));
    }
}
