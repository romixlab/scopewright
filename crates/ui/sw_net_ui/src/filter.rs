//! The line of the filter: the text with what is wrong in it marked, and the names that can be written at the cursor.

use crate::complete::{Offers, offers, wrong_part};
use crate::fields::Fields;
use egui::text::{CCursor, CharIndex, LayoutJob, TextFormat};
use egui::{
    Align, Area, Context, EventFilter, Frame, Id, Key, Layout, Modifiers, Order, Pos2, Response, RichText, Role, ScrollArea, Stroke,
};
use egui::{TextBuffer, TextEdit, TextStyle, Ui, WidgetInfo, vec2};
use std::ops::Range;
use sw_net::{Filter, FilterError};
use sw_net_api::PACKET_FILTER_MAX;
use ve_theme::{Tip, Tokens, Tone, UiExt as _};

/// The height of the list of names, in points; it scrolls.
const OFFERS_HEIGHT_MAX: f32 = 220.0;

/// The filter as it is typed.
pub(crate) struct FilterLine {
    typed: String,
    offers: Option<Offers>,
    /// Where the cursor stood when the names were offered.
    offered_at: Option<CharIndex>,
    /// It takes the keyboard as it is drawn next.
    takes_keys: bool,
}

/// What the keyboard says to the list of names.
enum Pick {
    Write(usize),
    Close,
}

/// The field as this frame drew it.
struct Drawn {
    id: Id,
    response: Response,
    cursor: Option<CharIndex>,
    /// Below the word that a name would replace.
    below: Option<Pos2>,
}

impl FilterLine {
    /// The line with `filter` in it, which `takes_keys` at once where the person is asked for one.
    pub(crate) fn new(filter: String, takes_keys: bool) -> Self {
        Self { typed: filter, offers: None, offered_at: None, takes_keys }
    }

    /// Draws the line with what `beside` puts right of it, and under it what is wrong with the filter. Gives the filter that
    /// Enter applies.
    pub(crate) fn ui(&mut self, ui: &mut Ui, fields: &Fields, beside: impl FnOnce(&mut Ui, &str)) -> Option<String> {
        let id = ui.scope_id().with("packet filter");
        if core::mem::take(&mut self.takes_keys) {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        let pick = self.keys(ui.ctx(), id);
        let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
        let drawn = ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            beside(ui, &self.typed);
            self.field(ui, id)
        });
        let drawn = drawn.inner;
        let is_entered = drawn.response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        self.offer(ui, fields, (&drawn, pick));
        if let Some(why) = fields.failed() {
            ve_theme::props::notice(ui, Tone::Warn, format!("No names are offered, the fields could not be read: {why}"));
        }
        match Filter::parse(&self.typed) {
            Ok(_) => is_entered.then(|| self.typed.clone()),
            Err(why) => {
                ve_theme::props::notice(ui, Tone::Warn, why.to_string());
                if is_entered {
                    ui.memory_mut(|memory| memory.request_focus(id));
                }
                None
            }
        }
    }

    /// Takes the keys of the list of names before the field gets them. Enter is the filter's, until an arrow key chose a name.
    fn keys(&mut self, ctx: &Context, id: Id) -> Option<Pick> {
        let offers = self.offers.as_mut()?;
        if !ctx.memory(|memory| memory.has_focus(id)) {
            return None;
        }
        let pressed = |key| ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key));
        if pressed(Key::ArrowDown) {
            offers.step(true);
        }
        if pressed(Key::ArrowUp) {
            offers.step(false);
        }
        if let Some(chosen) = offers.chosen
            && pressed(Key::Enter)
        {
            return Some(Pick::Write(chosen));
        }
        if pressed(Key::Tab) {
            return Some(Pick::Write(offers.chosen.unwrap_or(0)));
        }
        pressed(Key::Escape).then_some(Pick::Close)
    }

    fn field(&mut self, ui: &mut Ui, id: Id) -> Drawn {
        let has_offers = self.offers.is_some();
        // while names are offered, Tab writes one and Escape closes them; else both leave the field
        let keys = EventFilter {
            tab: has_offers,
            escape: has_offers,
            horizontal_arrows: true,
            vertical_arrows: true,
        };
        let mut layouter = |ui: &Ui, text: &dyn TextBuffer, _wrap_width: f32| {
            let job = marked(ui, text.as_str());
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let output = TextEdit::singleline(&mut self.typed)
            .id(id)
            .hint_text("Filter, as udp.port == 53")
            .char_limit(PACKET_FILTER_MAX)
            .desired_width(f32::INFINITY)
            .event_filter(keys)
            .layouter(&mut layouter)
            .show(ui);
        let response = output.response.response.clone();
        response.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Packet filter"));
        let about = "Shows the packets that pass, by the field names of Wireshark: udp.port == 53. Enter applies it; empty shows \
                     all. Tab writes the name offered first, the arrow keys choose another, Ctrl+Space offers names again.";
        let response = Tip::new("Packet filter").key("Enter").text(about).show(response);
        let cursor = output.cursor_range.map(|range| range.primary.index);
        if response.changed() {
            self.offers = None;
        }
        let word = self.offers.as_ref().map(|offers| offers.word.start);
        let below = word.or_else(|| Some(byte_of(&self.typed, cursor?))).map(|at| {
            let letters = self.typed.get(..at).map_or(0, |before| before.chars().count());
            output.galley_pos + output.galley.pos_from_cursor(CCursor::new(letters)).left_bottom().to_vec2()
        });
        Drawn { id, response, cursor, below }
    }

    /// Keeps the list of names at the cursor, draws it, and writes the one the person picks.
    fn offer(&mut self, ui: &Ui, fields: &Fields, (field, pick): (&Drawn, Option<Pick>)) {
        let is_asked = field.response.has_focus() && ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::Space));
        if field.response.changed() || is_asked {
            self.offered_at = field.cursor;
            self.offers = field.cursor.and_then(|at| offers(&self.typed, byte_of(&self.typed, at), fields.names()));
        }
        let (Some(offers), Some(below)) = (&self.offers, field.below) else {
            return;
        };
        let mut written = match pick {
            Some(Pick::Close) => {
                self.offers = None;
                return;
            }
            Some(Pick::Write(chosen)) => Some(chosen),
            None => None,
        };
        let area = Area::new(field.id.with("offers")).order(Order::Foreground).fixed_pos(below).constrain(true);
        let drawn = area.show(ui.ctx(), |ui| Frame::popup(ui.style()).show(ui, |ui| list(ui, offers)).inner);
        written = drawn.inner.or(written);
        if let Some((text, at)) = written.and_then(|chosen| offers.written(chosen)) {
            let letters = text.get(..at).map_or(0, |before| before.chars().count());
            self.typed = text;
            self.offers = None;
            sw_panels::put_cursor(ui.ctx(), field.id, CharIndex(letters));
            ui.ctx().request_repaint();
        } else if field.cursor != self.offered_at && !drawn.response.contains_pointer() {
            self.offers = None;
        }
    }
}

/// Draws the names of `offers`; the one clicked.
fn list(ui: &mut Ui, offers: &Offers) -> Option<usize> {
    let mut clicked = None;
    ScrollArea::vertical().id_salt("offers").max_height(OFFERS_HEIGHT_MAX).show(ui, |ui| {
        for (at, name) in offers.list.iter().enumerate() {
            let is_chosen = offers.chosen == Some(at);
            let row = ui.push_id(at, |ui| {
                ui.horizontal(|ui| {
                    let row = ui.selectable_label(is_chosen, RichText::new(&name.text).monospace());
                    ui.muted_label(&name.about);
                    row
                })
                .inner
            });
            let row = Tip::new(name.text.as_str())
                .key("Tab")
                .text(format!("{}. A click writes it.", name.about))
                .show(row.inner);
            if is_chosen {
                row.scroll_to_me(None);
            }
            if row.clicked() {
                clicked = Some(at);
            }
        }
        if offers.is_cut {
            ui.muted_label("The list is cut here: write on to narrow it down.");
        }
    });
    clicked
}

/// `text` as the field draws it, what is wrong in it underlined.
fn marked(ui: &Ui, text: &str) -> LayoutJob {
    let tokens = Tokens::of_ui(ui);
    let plain = TextFormat::simple(TextStyle::Body.resolve(ui.style()), tokens.colors.text);
    let wrong = TextFormat {
        underline: Stroke::new(tokens.stroke.medium, tokens.colors.crit),
        ..plain.clone()
    };
    let range = wrong_range(text).unwrap_or(0..0);
    let mut job = LayoutJob { break_on_newline: false, ..LayoutJob::default() };
    let parts = [(0..range.start, &plain), (range.clone(), &wrong), (range.end..text.len(), &plain)];
    for (part, format) in parts {
        if let Some(part) = text.get(part).filter(|part| !part.is_empty()) {
            job.append(part, 0.0, format.clone());
        }
    }
    if text.is_empty() {
        job.append("", 0.0, plain);
    }
    job
}

/// The bytes of `text` to mark, where it is no filter.
fn wrong_range(text: &str) -> Option<Range<usize>> {
    let (FilterError::Wrong { at, .. } | FilterError::NotYet { at, .. }) = Filter::parse(text).err()?;
    Some(wrong_part(text, usize::try_from(at.get()).unwrap_or(usize::MAX)))
}

/// The byte of `text` that the letter `at` begins at.
fn byte_of(text: &str, at: CharIndex) -> usize {
    text.char_indices().nth(at.0).map_or(text.len(), |(byte, _)| byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_no_field_has_is_marked() {
        assert_eq!(wrong_range("udp.prot"), Some(0..8));
        assert_eq!(wrong_range("udp.port == 53"), None);
        assert_eq!(wrong_range(""), None);
    }

    #[test]
    fn a_letter_past_the_end_is_the_end() {
        assert_eq!([0, 1, 2, 9].map(|at| byte_of("éa", CharIndex(at))), [0, 2, 3, 3]);
    }
}
