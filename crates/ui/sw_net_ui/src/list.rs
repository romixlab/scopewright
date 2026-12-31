//! The packets, a row each; only the rows in sight are laid out.
// TODO(NET-6): columns that sort and resize, and the rows linked with the timeline

use crate::model::{PacketList, Reach};
use egui::{Align, EventFilter, Id, Key, Label, Layout, Rect, Response, RichText, Role, ScrollArea, Sense, TextStyle, Ui, UiBuilder};
use egui::{WidgetInfo, pos2, vec2};
use std::ops::Range;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_capture_api::ItemPlace;
use sw_net_api::{PACKETS_PAGE_MAX, PacketLineOwned};
use ve_theme::loading::SkeletonRows;
use ve_theme::{Tip, Tokens};

/// Placeholder rows while the first packets are read.
const READING_ROWS: usize = 6;
/// How many columns there are.
const COLUMNS_MAX: usize = 7;
/// The columns: what each is called and what it says.
const COLUMNS: [(&str, &str); COLUMNS_MAX] = [
    ("No.", "The number of the packet in the capture, from 1."),
    ("Time", "When it came, in session time: hours, minutes and seconds to the microsecond."),
    ("From", "Who sent it: the innermost address that was read."),
    ("To", "Whom it is for: the innermost address that was read."),
    ("Protocol", "The innermost layer that was read."),
    ("Length", "How long it was on the wire, in bytes."),
    ("Info", "What it says in a few words."),
];
/// The fewest and the most letters a column of addresses has room for; the longest IPv6 address has 39.
const ADDRESS_LETTERS: (usize, usize) = (12, 39);
/// The letters the last column has room for at least.
const INFO_LETTERS: usize = 32;

/// What a frame of the list gave.
pub(crate) struct Drawn {
    /// The packet selected by a click or a key.
    pub(crate) picked: Option<ItemPlace>,
    /// The rows in sight are near the last one read.
    pub(crate) near_end: bool,
}

/// Where the columns stand, from the left edge of a row.
struct Places([Range<f32>; COLUMNS_MAX]);

/// Draws `list`, the packet `selected` marked. The arrow keys move the selection while the list has the keyboard.
pub(crate) fn draw(ui: &mut Ui, list: &PacketList, selected: Option<ItemPlace>) -> Drawn {
    if list.lines().is_empty() {
        if list.reach() != Reach::End && list.failed().is_none() {
            ui.add(SkeletonRows::new(READING_ROWS).waiting_for("The packets of the capture"));
        }
        return Drawn { picked: None, near_end: true };
    }
    let height = ui.text_style_height(&TextStyle::Monospace);
    let id = ui.scope_id().with("packet rows");
    let room = ui.available_rect_before_wrap();
    let page = (room.height() / (height + ui.spacing().item_spacing.y)).max(1.0) as usize;
    let moved = keys(ui, id, room).and_then(|key| {
        let current = selected.and_then(|packet| list.row_of(packet));
        stepped(key, current, (list.lines().len(), page))
    });
    let mut drawn = Drawn {
        picked: moved.and_then(|row| list.lines().get(row)).map(|line| line.packet),
        near_end: false,
    };
    let selected = drawn.picked.or(selected);
    ScrollArea::horizontal().id_salt("packets across").auto_shrink(false).show(ui, |ui| {
        let places = Places::of(ui, list);
        ui.set_width(places.width().max(ui.available_width()));
        heads(ui, &places, height);
        ScrollArea::vertical()
            .id_salt("packets")
            .auto_shrink(false)
            .show_rows(ui, height, list.lines().len(), |ui, seen| {
                if let Some(row) = moved {
                    reveal(ui, (row, seen.start), height);
                }
                drawn.near_end = seen.end.saturating_add(PACKETS_PAGE_MAX / 2) >= list.lines().len();
                for line in list.lines().get(seen).unwrap_or_default() {
                    let row = ui.push_id(line.packet, |ui| packet(ui, line, (&places, height), selected == Some(line.packet)));
                    if row.inner.clicked() {
                        ui.memory_mut(|memory| memory.request_focus(id));
                        drawn.picked = Some(line.packet);
                    }
                }
            });
    });
    drawn
}

/// The key that moves the selection, pressed while the list `id` in `room` has the keyboard.
fn keys(ui: &Ui, id: Id, room: Rect) -> Option<Key> {
    let area = ui.interact(room, id, Sense::focusable_noninteractive());
    area.widget_info(|| WidgetInfo::labeled(Role::Table, true, "Packets, the arrow keys select one"));
    if !area.has_focus() {
        return None;
    }
    let filter = EventFilter { vertical_arrows: true, ..EventFilter::default() };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
    let moving = [Key::ArrowDown, Key::ArrowUp, Key::PageDown, Key::PageUp, Key::Home, Key::End];
    moving.into_iter().find(|&key| ui.input(|input| input.key_pressed(key)))
}

/// The row that `key` selects after the row `current`, of `all` rows with `page` in sight.
fn stepped(key: Key, current: Option<usize>, (all, page): (usize, usize)) -> Option<usize> {
    let last = all.checked_sub(1)?;
    let row = match (key, current) {
        (Key::Home, _) => 0,
        (Key::End, _) => last,
        (Key::ArrowDown, Some(row)) => row.saturating_add(1),
        (Key::ArrowUp, Some(row)) => row.saturating_sub(1),
        (Key::PageDown, Some(row)) => row.saturating_add(page),
        (Key::PageUp, Some(row)) => row.saturating_sub(page),
        (_, None) => 0,
        _ => return None,
    };
    Some(row.min(last))
}

/// Scrolls to the row `row` where the rows laid out in `ui` begin with the row `first`.
fn reveal(ui: &Ui, (row, first): (usize, usize), height: f32) {
    let pitch = height + ui.spacing().item_spacing.y;
    let top = ui.max_rect().top() + (row as f32 - first as f32) * pitch;
    let across = ui.clip_rect().center().x;
    ui.scroll_to_rect(Rect::from_min_size(pos2(across, top), vec2(0.0, height)), None);
}

impl Places {
    /// The places for the packets of `list`: each column as wide as its texts, the last one takes the rest.
    fn of(ui: &Ui, list: &PacketList) -> Self {
        let font = TextStyle::Monospace.resolve(ui.style());
        let letter = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
        let gap = Tokens::of_ui(ui).space.m;
        let last = list.lines().last().map_or(0, |line| line.number.get());
        let address = list.widest().clamp(ADDRESS_LETTERS.0, ADDRESS_LETTERS.1);
        let letters = [
            last.to_string().len().max(3),
            "00:00:00.000000".len(),
            address,
            address,
            10,
            9,
            INFO_LETTERS,
        ];
        let mut from = 0.0;
        let mut places = letters.map(|letters| {
            let to = from + letter * letters as f32;
            let place = from..to;
            from = to + gap;
            place
        });
        if let Some(info) = places.last_mut() {
            info.end = info.end.max(ui.available_width());
        }
        Self(places)
    }

    fn width(&self) -> f32 {
        self.0.last().map_or(0.0, |info| info.end)
    }
}

/// The names of the columns.
fn heads(ui: &mut Ui, places: &Places, height: f32) {
    let (row, _) = ui.allocate_exact_size(vec2(places.width(), height), Sense::hover());
    for ((name, about), place) in COLUMNS.into_iter().zip(&places.0) {
        Tip::new(name).text(about).show(cell(ui, (row, place, name), RichText::new(name).strong()));
    }
}

/// The row of `line`.
fn packet(ui: &mut Ui, line: &PacketLineOwned, (places, height): (&Places, f32), is_selected: bool) -> Response {
    let (row, response) = ui.allocate_exact_size(vec2(places.width(), height), Sense::CLICK);
    let name = format!("Packet {}", line.number.get());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_selected, &name));
    let tokens = Tokens::of_ui(ui);
    let ground = if is_selected {
        Some(tokens.colors.selection)
    } else {
        response.hovered().then_some(tokens.colors.hover)
    };
    if let Some(ground) = ground {
        ui.painter().rect_filled(row, tokens.radius.s, ground);
    }
    let info = info(line);
    let texts = [
        line.number.get().to_string(),
        time(line.at),
        line.source.as_str().to_owned(),
        line.destination.as_str().to_owned(),
        line.protocol.as_str().to_owned(),
        line.length.to_string(),
        info.clone(),
    ];
    for ((text, place), (column, _)) in texts.into_iter().zip(&places.0).zip(COLUMNS) {
        let text = RichText::new(text).monospace();
        let text = if line.is_damaged { text.color(tokens.colors.crit) } else { text };
        cell(ui, (row, place, column), text);
    }
    let whole = format!(
        "{} to {}. {info}\nA click shows its fields and its bytes.",
        line.source.as_str(),
        line.destination.as_str()
    );
    Tip::new(name).key("↑ ↓").text(whole).show(response)
}

/// `text` in the column `column` at `place` of `row`, cut to its room.
fn cell(ui: &mut Ui, (row, place, column): (Rect, &Range<f32>, &str), text: RichText) -> Response {
    let room = Rect::from_x_y_ranges(row.left() + place.start..=row.left() + place.end, row.y_range());
    let builder = UiBuilder::new().id_salt(column).max_rect(room).layout(Layout::left_to_right(Align::Center));
    let label = Label::new(text).truncate().selectable(false).show_tooltip_when_elided(false);
    ui.new_child(builder).add(label)
}

/// What `line` says; a damaged packet says so in a word too.
fn info(line: &PacketLineOwned) -> String {
    if line.is_damaged {
        format!("damaged: {}", line.info.as_str())
    } else {
        line.info.as_str().to_owned()
    }
}

/// `at` as the ruler reads it, to the microsecond.
fn time(at: SessionTime) -> String {
    format!("{}{:03}", sw_panels::clock::text(at), at.raw().unsigned_abs() / 1_000 % 1_000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Nanos;

    #[test]
    fn a_time_has_its_microseconds() {
        assert_eq!(time(SessionTime::new(Nanos::new(61_000_002_999))), "00:01:01.000002");
        assert_eq!(time(SessionTime::new(Nanos::new(1_234_567))), "00:00:00.001234");
    }

    #[test]
    fn a_key_moves_the_selection_and_stops_at_the_ends() {
        assert_eq!(stepped(Key::ArrowDown, Some(4), (5, 2)), Some(4));
        assert_eq!(stepped(Key::ArrowUp, Some(0), (5, 2)), Some(0));
        assert_eq!(stepped(Key::PageDown, Some(1), (5, 2)), Some(3));
        assert_eq!(stepped(Key::ArrowDown, None, (5, 2)), Some(0));
        assert_eq!(stepped(Key::End, None, (5, 2)), Some(4));
        assert_eq!(stepped(Key::Home, Some(1), (0, 2)), None);
    }
}
