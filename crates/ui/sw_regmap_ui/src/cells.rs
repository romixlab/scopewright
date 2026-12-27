//! The bits of a register as cells, the highest first: each with its number, its value and its name.

use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, vec2};
use sw_regmap::{Access, ChipField, ChipRegister};
use ve_device::State;
use ve_theme::{Tip, Tokens, number_font, shows_focus};

use crate::words::NOTHING;

/// The least width of a cell in a row of eight, in points; in less room a row holds four.
const CELL_LEAST: f32 = 44.0;
/// The most width of a cell, in points.
const CELL_MOST: f32 = 88.0;
/// The height of a cell, in points: a line of the number and the value, and one of the name.
const CELL_HEIGHT: f32 = 38.0;
/// How high the font of a bit's value is, in points.
const VALUE_FONT: f32 = 13.0;

/// The cells of one register.
pub(crate) struct BitCells<'a> {
    pub register: &'a ChipRegister,
    /// The value shown: once the change is written, or as last read; `None` before.
    pub shown: Option<u32>,
    /// The bits changed and not written, each a 1.
    pub changed: u32,
    /// Whether the value still holds, as far as the editor knows.
    pub is_live: bool,
    /// Whether a bit can be changed now.
    pub state: State,
}

/// A bit of the register.
#[derive(Clone, Copy)]
struct Bit<'a> {
    /// Its number, from 0.
    place: u16,
    /// Its place in the register's value: a 1 there alone.
    mask: u32,
    /// The field it belongs to; `None` for one the chip reserves.
    field: Option<&'a ChipField>,
}

impl BitCells<'_> {
    /// Draws the cells; the mask of the bit clicked.
    pub(crate) fn show(&self, ui: &mut Ui) -> Option<u32> {
        let gap = Tokens::of_ui(ui).space.xs;
        let room = ui.available_width();
        let (in_a_row, gaps) = if room < 8.0 * (CELL_LEAST + gap) { (4, 3.0) } else { (8, 7.0) };
        let width = ((room - gaps * gap) / (gaps + 1.0)).clamp(0.0, CELL_MOST);
        let places: Vec<u16> = (0..self.register.width.bits()).rev().collect();
        let mut clicked = None;
        for row in places.chunks(in_a_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &place in row {
                    let bit = self.bit(place);
                    let cell = ui.push_id(place, |ui| self.cell(ui, bit, width)).inner;
                    if cell.clicked() {
                        clicked = Some(bit.mask);
                    }
                }
            });
        }
        clicked
    }

    fn bit(&self, place: u16) -> Bit<'_> {
        let mask = 1u32.checked_shl(place.into()).unwrap_or(0);
        Bit {
            place,
            mask,
            field: self.register.fields().iter().find(|field| field.mask() & mask != 0),
        }
    }

    /// Whether a click changes `bit` now.
    fn is_usable(&self, bit: Bit<'_>) -> bool {
        bit.field.is_some() && self.state.takes_input()
    }

    /// Whether `bit` is a 1 in the value shown.
    fn is_set(&self, bit: Bit<'_>) -> bool {
        self.shown.is_some_and(|shown| shown & bit.mask != 0)
    }

    fn cell(&self, ui: &mut Ui, bit: Bit<'_>, width: f32) -> Response {
        let is_usable = self.is_usable(bit) && ui.is_enabled();
        let sense = if is_usable { Sense::click() } else { Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(vec2(width, CELL_HEIGHT), sense);
        if ui.is_rect_visible(rect) {
            self.paint(ui, bit, rect, &response);
        }
        let name = name(bit);
        let is_set = self.is_set(bit);
        response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, is_usable, is_set, &name));
        self.tip(bit, &name).show(response)
    }

    /// The card of `bit`: what it says, and what a click does or why it does nothing.
    fn tip<'a>(&self, bit: Bit<'a>, name: &'a str) -> Tip<'a> {
        let tip = Tip::new(name).value(match self.shown {
            None => "not read",
            Some(_) if self.is_set(bit) => "set",
            Some(_) => "clear",
        });
        let Some(field) = bit.field else {
            return tip.text("The chip keeps this bit for itself. It is written as 0 and cannot be changed.");
        };
        let mut about = format!("{}\nBit {}", field.description, bit.place);
        if self.changed & bit.mask != 0 {
            about.push_str(", changed and not written yet");
        }
        let tip = tip.text(about);
        if self.register.access == Access::Read {
            return tip.foot(self.state.why().map(ToOwned::to_owned));
        }
        let does = if self.register.access == Access::ClearBits {
            "A click chooses whether Write clears it"
        } else {
            "A click changes the value to write"
        };
        tip.off_because(self.why_off()).foot(self.state.takes_input().then_some(does))
    }

    /// Why no bit can be changed now.
    fn why_off(&self) -> Option<String> {
        match &self.state {
            State::Busy { .. } => Some("a transfer of this register is under way. Wait until it ends".to_owned()),
            state if !state.takes_input() => state.why().map(ToOwned::to_owned),
            _ => None,
        }
    }

    fn paint(&self, ui: &Ui, bit: Bit<'_>, rect: Rect, response: &Response) {
        let t = Tokens::of_ui(ui);
        let c = &t.colors;
        let is_changed = self.changed & bit.mask != 0;
        let is_quiet = bit.field.is_none() || !(self.is_live || is_changed);
        let edge = edge(&t, shows_focus(response), is_changed, is_quiet);
        let fill = if response.hovered() && self.is_usable(bit) {
            c.hover
        } else if self.is_set(bit) && !is_quiet {
            c.surface_raised
        } else {
            c.surface
        };
        ui.painter().rect(rect, t.radius.m, fill, edge, StrokeKind::Inside);
        // the star says in the cell what its edge says in colour
        let star = if is_changed { "*" } else { "" };
        self.write(ui, bit, rect.shrink2(vec2(t.space.s, t.space.xs)), (star, is_quiet));
    }

    /// The texts of a cell in `rect`: the bit's number with `star` behind it, its value and its name.
    fn write(&self, ui: &Ui, bit: Bit<'_>, rect: Rect, (star, is_quiet): (&str, bool)) {
        let t = Tokens::of_ui(ui);
        let c = &t.colors;
        let (ink, name_ink) = if is_quiet {
            (c.text_muted, c.text_muted)
        } else {
            (c.text, c.title)
        };
        let small = FontId::monospace(t.type_scale.caption.size);
        let place = format!("{}{star}", bit.place);
        ui.painter().text(rect.left_top(), Align2::LEFT_TOP, place, small.clone(), c.text_muted);
        let value = match self.shown {
            None => NOTHING,
            Some(_) if self.is_set(bit) => "1",
            Some(_) => "0",
        };
        let font = number_font(ui.ctx(), VALUE_FONT);
        ui.painter().text(rect.right_top(), Align2::RIGHT_TOP, value, font, ink);
        let said = bit.field.map_or("reserved", |field| &*field.name);
        let mut job = LayoutJob::simple_singleline(said.to_owned(), small, name_ink);
        job.wrap = TextWrapping::truncate_at_width(rect.width().max(0.0));
        let galley = ui.painter().layout_job(job);
        let at = Align2::LEFT_BOTTOM.align_size_within_rect(galley.size(), rect);
        ui.painter().galley(at.min, galley, name_ink);
    }
}

/// The edge of a cell: the focus before a change, and a change before a cell at rest.
fn edge(t: &Tokens, has_focus: bool, is_changed: bool, is_quiet: bool) -> Stroke {
    let c = &t.colors;
    match () {
        () if has_focus => Stroke::new(t.stroke.medium, c.focus),
        () if is_changed => Stroke::new(t.stroke.medium, c.status.info.solid),
        () => Stroke::new(t.stroke.thin, if is_quiet { c.line } else { c.line_strong }),
    }
}

/// The name of `bit`: its field's, with its place in a field of several bits.
fn name(bit: Bit<'_>) -> String {
    match bit.field {
        None => format!("Reserved bit {}", bit.place),
        Some(field) if field.is_one_bit() => field.name.as_ref().to_owned(),
        Some(field) => format!("{} bit {}", field.name, bit.place.saturating_sub(field.low.into())),
    }
}
