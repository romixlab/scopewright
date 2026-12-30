//! A table in a tile: its rows, and above them its plot (DATA-4).
//!
//! The table widget draws; what depends on the length of a table is done around it, for the rows in view alone: where
//! they are ([scroll]), what is read of them ([pages]), what is picked ([pick]) and copied ([copy]).

mod body;
mod columns;
mod copy;
mod foot;
mod form;
mod pages;
mod pick;
mod scroll;
#[cfg(not(target_arch = "wasm32"))]
mod still;
mod tile;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use still::Still;
pub(crate) use tile::NO_EXPORT;
pub use tile::TableTile;

use crate::limits::Checked;
use crate::open::OpenTable;
use crate::picked::Picked;
use crate::plot::{point_at_row, pointed_row};
use crate::reading::Reader;
use body::{Body, Cells};
use columns::{Dragging, Heads, chars};
use copy::Copying;
use egui::{Align, Key, KeyboardShortcut, Layout, Modifiers, Rect, TextStyle, Ui, UiBuilder, pos2, vec2};
use egui_tabular::{RowUid, TableEvent, TableView, TableViewOptions};
use eventfull_dataset::{RowCount, RowIndex, TableState};
use pages::Pages;
use pick::Hand;
use scroll::Scroll;
use std::ops::Range;
use ve_theme::Tokens;
use ve_theme::props::hint;
use ww_si::Millis;

/// How often a table that grows is looked at.
const GROWTH_LOOK: Millis<u32> = Millis::new(250);
/// The most rows shown at once, however high the window.
const ROWS_SHOWN_MAX: f32 = 256.0;
/// The table widget's head is not lower than this, points.
const HEAD_POINTS_MIN: f32 = 20.0;
/// What copies the picked rows, for the button's tooltip; it reaches egui as a copy event.
const COPY_KEY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::C);

/// The rows of a table. Its picks are the [Picked] of the table, shared with its plot.
///
/// A table of any length costs a frame the same: only the rows in view are drawn, and only the pages they are in and
/// one on each side are read. The row under the pointer is lit in the plot too, and the other way round.
///
/// - The heads have a name and a unit, and say the role in their tooltip. Dragging one sets the payload
///   [DraggedColumn](crate::DraggedColumn). Columns without room fold away under the button that names how many.
/// - A click picks a row, Shift a stretch, Ctrl one more or one less; Ctrl+C copies the picked rows.
/// - A table that grows is followed at its end only while the end is in view.
pub struct RowsView {
    table: OpenTable,
    pages: Pages,
    checked: Checked,
    copying: Copying,
    heads: Heads,
    scroll: Scroll,
    hand: Hand,
    /// What was picked at the end of the last frame, and how many rows that is.
    picked: Picked,
    picked_rows: RowCount,
    view: TableView,
    /// The rows the table widget was given last, and how often they changed.
    given: Range<RowIndex>,
    changes: u64,
    /// How high the foot was in the last frame, points.
    foot_points: f32,
}

impl RowsView {
    /// The rows of `table`, read through `reader`.
    pub fn new(reader: Reader, table: OpenTable) -> Self {
        Self {
            pages: Pages::new(reader.clone(), &table),
            checked: Checked::new(reader.clone(), table.clone()),
            copying: Copying::new(reader),
            heads: Heads::new(table.source.columns()),
            scroll: Scroll::default(),
            hand: Hand::default(),
            picked: Picked::default(),
            picked_rows: RowCount::new(0),
            view: TableView::new(TableViewOptions {
                tool_column: false,
                read_only: true,
                header_types: false,
                ..TableViewOptions::default()
            }),
            given: RowIndex::new(0)..RowIndex::new(0),
            changes: 0,
            foot_points: 0.0,
            table,
        }
    }

    /// A frame of the rows in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.pages.poll();
        self.checked.poll();
        self.copying.poll(ui.ctx());
        // The state first: once it says that no row comes, the count after it is the last.
        let state = self.table.source.state();
        let count = self.table.source.row_count();
        if state == TableState::Growing {
            ui.ctx().request_repaint_after(GROWTH_LOOK.into());
        }
        let mut picked = Picked::of(ui.ctx(), &self.table.at);
        if self.note(&picked) {
            // Picked in the plot or another tile: the next click and key go on from there.
            self.hand = Hand::default();
        }

        let room = ui.available_rect_before_wrap();
        // A tile inside a scroll area has endless room.
        let bottom = room.bottom().min(room.top() + ui.ctx().content_rect().height());
        let middle = (bottom - self.foot_points).max(room.top());
        self.rows(ui, Rect::from_min_max(room.min, pos2(room.right(), middle)), (count, state), &mut picked);
        if picked != self.picked {
            self.note(&picked);
            picked.clone().give(ui.ctx(), &self.table.at);
        }

        let foot = Rect::from_min_max(pos2(room.left(), middle), pos2(room.right(), bottom.max(middle)));
        let layout = Layout::top_down(Align::Min);
        let foot = ui.scope_builder(UiBuilder::new().id_salt("foot").max_rect(foot).layout(layout), |ui| {
            self.foot(ui, (count, state), &picked);
            ui.min_rect().height()
        });
        if (foot.inner - self.foot_points).abs() > 0.5 {
            self.foot_points = foot.inner;
            ui.ctx().request_repaint();
        }
    }

    /// Notes what is picked now. Answers whether the rows are others than before; they are counted only then.
    fn note(&mut self, picked: &Picked) -> bool {
        if *picked == self.picked {
            return false;
        }
        let is_other = picked.rows() != self.picked.rows();
        if is_other {
            self.picked_rows = pick::count(picked);
        }
        self.picked = picked.clone();
        is_other
    }

    /// The heads, the rows in view and the scroll bar in `area`.
    fn rows(&mut self, ui: &mut Ui, area: Rect, (count, state): (RowCount, TableState), picked: &mut Picked) {
        let tokens = Tokens::of_ui(ui);
        let text_points = ui.text_style_height(&TextStyle::Monospace).ceil();
        let gap = vec2(tokens.space.m, tokens.space.xs);
        let row_points = text_points + gap.y;
        let head_points = row_points.max(HEAD_POINTS_MIN).ceil();
        let fits = ((area.height() - head_points) / row_points).floor().clamp(1.0, ROWS_SHOWN_MAX);
        self.scroll.settle(count, RowCount::new(fits as u64), state == TableState::Growing);

        let table = area.with_max_x((area.right() - Scroll::bar_points(ui)).max(area.left()));
        let body = area.with_min_y((area.top() + head_points).min(area.bottom()));
        self.hands(ui, area, count, picked);
        self.scroll.wheel(ui, body, row_points);
        self.scroll.bar(ui, ui.scope_id().with("rows bar"), body.with_min_x(table.right()));

        let font = TextStyle::Monospace.resolve(ui.style());
        let digit_points = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
        let last_row = count.get().saturating_sub(1).to_string().len();
        let has_limits = !self.table.limits.is_empty();
        let pages = &self.pages;
        self.heads.fit(table.width(), |uid, info| {
            let form = columns::index(uid).map(|column| pages.form(column)).unwrap_or_default();
            // A gap more than the cell's own, as the last digit is not to touch the line of the next head.
            chars(uid, info, form, (last_row, has_limits)) as f32 * digit_points + gap.x + tokens.space.xs
        });
        let view = self.scroll.rows();
        self.pages.want(&view, count, &self.heads.read());

        let layout = Layout::top_down(Align::Min);
        let mut inner = ui.new_child(UiBuilder::new().id_salt("rows").max_rect(table).layout(layout));
        inner.set_clip_rect(table.intersect(ui.clip_rect()));
        if self.table.source.columns().is_empty() {
            hint(&mut inner, "This table has no columns.");
        } else if self.heads.shown().is_empty() {
            hint(&mut inner, "Every column is hidden. The button below shows them again.");
        } else {
            inner.spacing_mut().item_spacing = gap;
            self.heads.config.minimum_row_height = text_points;
            self.draw(&mut inner, table, view, picked);
            if count == RowCount::new(0) {
                let place = UiBuilder::new().id_salt("no rows").max_rect(body.shrink(gap.x)).layout(layout);
                let is_growing = state == TableState::Growing;
                let text = if is_growing {
                    "No row has come yet."
                } else {
                    "This table has no rows."
                };
                hint(&mut ui.new_child(place), text);
            }
        }
        ui.advance_cursor_after_rect(area);
    }

    /// Takes the keys while the pointer is over the rows and no field has the keyboard.
    fn hands(&mut self, ui: &Ui, area: Rect, count: RowCount, picked: &mut Picked) {
        if !ui.rect_contains_pointer(area) || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        self.hand.keys(ui, picked, &mut self.scroll, count);
        if !picked.rows().is_empty() && pick::take_copy(ui) {
            self.copying.ask(&self.table, self.heads.copied(), picked);
        }
    }

    /// The table widget over the rows `view`, and what the person did with it.
    fn draw(&mut self, ui: &mut Ui, area: Rect, view: Range<RowIndex>, picked: &mut Picked) {
        if view != self.given {
            self.given = view.clone();
            self.changes = self.changes.wrapping_add(1);
        }
        let table = (&self.table.at, self.table.source.columns());
        let dragging = Dragging::before(ui, area, table);
        let before = self.heads.config.clone();
        // The widget's own picks go, as it knows only the rows in view.
        self.view.clear_selection();
        let pointed = pointed_row(ui.ctx(), &self.table.at);
        self.view.set_linked_hover(pointed.map(|row| RowUid(row.get())));
        let mut body = Body { heads: &self.heads.infos, rows: view, changes: self.changes };
        let mut cells = Cells { pages: &self.pages, checked: &self.checked, picked };
        let shown = self.view.show(ui, &mut body, &mut cells, &mut self.heads.config);
        dragging.after(ui, table);
        let hovered = shown.hovered_row.map(|row| RowIndex::new(row.0));
        point_at_row(ui.ctx(), ui.scope_id().with("pointed"), &self.table.at, hovered);
        self.heads.take_changes(&before);
        let held = ui.input(|i| i.modifiers);
        for event in shown.events {
            if let TableEvent::RowClicked { row, .. } = event {
                self.hand.click(picked, RowIndex::new(row.0), held);
            }
        }
    }
}
