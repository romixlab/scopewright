//! The columns of the table: their heads, and the cells of a line under them.

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Button, Id, Label, Layout, Rect, Response, RichText, Role, Sense, Stroke, TextStyle, Ui, UiBuilder, WidgetInfo, WidgetText,
    pos2, vec2,
};
use sw_can::table::{Order, Row};
use ve_theme::{Tip, Tokens};

/// Most bytes in a line; the others of a CAN FD frame stand below it.
pub(super) const LINE_BYTES: usize = 8;
/// Width of the fold's triangle before the first column, in characters.
const FOLD: f32 = 2.5;

/// A column.
pub(super) struct Column {
    /// Its head.
    pub(super) head: &'static str,
    /// What it holds, for the tooltip.
    pub(super) about: &'static str,
    /// Its width in characters.
    pub(super) chars: f32,
    /// The order a click on the head gives; `None` for a column that gives none.
    pub(super) order: Option<Order>,
}

/// The columns laid out in a font of one width.
#[derive(Clone, Copy)]
pub(super) struct Grid {
    columns: &'static [Column],
    /// Width of a character, in points.
    glyph: f32,
    /// Height of a line, in points.
    pub(super) height: f32,
}

/// The room of a line in the list.
#[derive(Clone, Copy)]
pub(super) struct Line {
    area: Rect,
    /// Which line of the list it is; it tells its cells from those of the others.
    nth: usize,
}

impl Grid {
    pub(super) fn new(ui: &Ui, columns: &'static [Column]) -> Self {
        let font = TextStyle::Monospace.resolve(ui.style());
        Self {
            columns,
            glyph: ui.ctx().fonts_mut(|fonts| fonts.glyph_width(&font, '0')),
            height: ui.text_style_height(&TextStyle::Monospace),
        }
    }

    /// Makes `ui` as wide as all columns, or as the panel where that is wider.
    pub(super) fn widen(&self, ui: &mut Ui) {
        let columns: f32 = self.columns.iter().map(|column| column.chars).sum();
        ui.set_width(ui.available_width().max((FOLD + columns) * self.glyph));
    }

    /// Where the column `at` begins, in characters.
    pub(super) fn start(&self, at: usize) -> f32 {
        FOLD + self.columns.iter().take(at).map(|column| column.chars).sum::<f32>()
    }

    /// Draws the heads, the one of `sorted` picked; the order of the one that was clicked.
    pub(super) fn heads(&self, ui: &mut Ui, sorted: Option<Order>) -> Option<Order> {
        let height = ui.text_style_height(&TextStyle::Body).max(self.height);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let mut clicked = None;
        for (at, column) in self.columns.iter().enumerate() {
            let mut cell = child(ui, self.room(area, self.start(at), column.chars), ("can.head", at));
            let Some(order) = column.order else {
                let head = cell.add(Label::new(RichText::new(column.head).strong()).truncate());
                head.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{} column", column.head)));
                Tip::new(column.head).text(column.about).show(head);
                continue;
            };
            let is_sorted = sorted == Some(order);
            let head = cell.add(Button::selectable(is_sorted, RichText::new(column.head).strong()).truncate());
            let name = format!("Sort by {}", column.head.to_lowercase());
            head.widget_info(|| WidgetInfo::selected(Role::Button, true, is_sorted, &name));
            let now = if is_sorted { "sorted by it" } else { "" };
            if Tip::new(column.head).value(now).text(column.about).show(head).clicked() {
                clicked = Some(order);
            }
        }
        clicked
    }

    /// Takes the room of the line `nth` of the list, called `name`.
    pub(super) fn line(&self, ui: &mut Ui, nth: usize, name: &str) -> Line {
        let (area, line) = ui.allocate_exact_size(vec2(ui.available_width(), self.height), Sense::hover());
        line.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
        Line { area, nth }
    }

    /// Draws `text` in the column `at` of `line`; the last column goes to the line's end.
    pub(super) fn cell(&self, ui: &mut Ui, line: Line, at: usize, text: impl Into<WidgetText>) -> Response {
        let chars = self
            .columns
            .get(at)
            .filter(|_| at + 1 < self.columns.len())
            .map_or(f32::INFINITY, |column| column.chars);
        self.stretch(ui, line, (self.start(at), chars), text)
    }

    /// Draws `text` in `line` from the character `start` on, `chars` wide.
    pub(super) fn stretch(&self, ui: &mut Ui, line: Line, (start, chars): (f32, f32), text: impl Into<WidgetText>) -> Response {
        let salt = ("can.cell", line.nth, start.to_bits());
        child(ui, self.room(line.area, start, chars), salt).add(Label::new(text).truncate())
    }

    /// The part of `line` that is `chars` characters from `start` on; it ends with the line at the latest.
    fn room(&self, line: Rect, start: f32, chars: f32) -> Rect {
        let left = line.left() + start * self.glyph;
        // half a character stays free before the next column
        let right = (left + (chars - 0.5) * self.glyph).min(line.right()).max(left);
        Rect::from_min_max(pos2(left, line.top()), pos2(right, line.bottom()))
    }

    /// Draws the fold of the row in `line`, called `name`. `id` is the row's own, so a click holds when the rows move.
    /// `why` says why there is nothing to open. True when it was clicked.
    pub(super) fn fold(&self, ui: &mut Ui, line: Line, id: Id, (name, is_open, why): (&str, bool, Option<&str>)) -> bool {
        let room = self.room(line.area, 0.0, FOLD);
        let sense = if why.is_none() { Sense::click() } else { Sense::hover() };
        let fold = ui.interact(room, id, sense);
        fold.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, why.is_none(), is_open, name));
        if why.is_none() {
            let side = room.width().min(room.height());
            let mut icon = fold.clone();
            icon.rect = Rect::from_center_size(room.center(), vec2(side, side));
            let openness = if is_open { 1.0 } else { 0.0 };
            egui::collapsing_header::paint_default_icon(ui, openness, &icon);
        }
        let does = if is_open {
            "Folds the lines below the row."
        } else {
            "Opens the signals of the frame and all of its data."
        };
        Tip::new("Fold").text(does).off_because(why).show(fold).clicked()
    }
}

/// A part of `ui` in `room`, in which one cell is drawn.
fn child(ui: &mut Ui, room: Rect, salt: impl core::hash::Hash + core::fmt::Debug) -> Ui {
    let layout = Layout::left_to_right(Align::Center);
    let mut cell = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(room).layout(layout));
    cell.spacing_mut().interact_size.y = room.height();
    cell.spacing_mut().button_padding = vec2(0.0, 0.0);
    cell
}

/// `text` in the font of the table.
pub(super) fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text).monospace()
}

/// The bytes of `data` from `from` on that go in one line, those that changed since the frame before in `row` underlined
/// and in another colour; `None` for a frame without one to compare with. Bytes past them are told by "…", which is
/// marked too when one of them changed and the line is the row's own.
pub(super) fn bytes(ui: &Ui, data: &[u8], from: usize, row: Option<&Row>) -> LayoutJob {
    let tokens = Tokens::of_ui(ui);
    let plain = TextFormat::simple(TextStyle::Monospace.resolve(ui.style()), tokens.colors.text);
    let marked = TextFormat {
        color: tokens.colors.accent,
        underline: Stroke::new(tokens.stroke.thin, tokens.colors.accent),
        ..plain.clone()
    };
    let format = |is_changed: bool| if is_changed { marked.clone() } else { plain.clone() };
    let is_changed = |at: usize| row.is_some_and(|row| row.is_changed(at));
    let mut job = LayoutJob::default();
    for (at, byte) in data.iter().enumerate().skip(from).take(LINE_BYTES) {
        if at > from {
            job.append(" ", 0.0, plain.clone());
        }
        job.append(&format!("{byte:02X}"), 0.0, format(is_changed(at)));
    }
    if from == 0 && data.len() > LINE_BYTES {
        job.append("…", 0.0, format((LINE_BYTES..data.len()).any(is_changed)));
    }
    job
}

/// What the bytes of a line that begins with the byte `from` were before, for its tooltip.
pub(super) fn changes(row: &Row, from: usize) -> String {
    let shown = from..row.last.frame.data.len().min(from + LINE_BYTES);
    let was = |at: usize| match row.byte_before(at) {
        Some(before) => format!("Byte {at} was {before:02X} before."),
        None => format!("Byte {at} was not there before."),
    };
    let mut told: Vec<_> = shown.filter(|at| row.is_changed(*at)).map(was).collect();
    match &row.before {
        None => told.push("The first frame of this identifier.".to_owned()),
        Some(_) if told.is_empty() => told.push("These bytes are as in the frame before.".to_owned()),
        Some(_) => {}
    }
    if from == 0 && row.last.frame.data.len() > LINE_BYTES {
        told.push("The fold of the row opens the other bytes.".to_owned());
    }
    told.join("\n")
}
