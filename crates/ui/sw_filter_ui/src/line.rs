//! The line of the filter: the text with what is wrong in it marked, and the names that can be written at the cursor.

use crate::complete::{Name, Offers, offers, wrong_part};
use egui::text::{CCursor, CharIndex, LayoutJob, TextFormat};
use egui::{
    Align, Area, Context, EventFilter, Frame, Id, Key, Layout, Modifiers, Order, Popup, Pos2, Response, RichText, Role, ScrollArea, Stroke,
};
use egui::{TextBuffer, TextEdit, TextStyle, Ui, WidgetInfo, vec2};
use std::ops::Range;
use sw_filter::{FilterError, TEXT_MAX};
use ve_theme::{Tip, Tokens, Tone, UiExt as _};

/// The height of the list of names, in points; it scrolls.
const OFFERS_HEIGHT_MAX: f32 = 220.0;

/// What a line asks for: how its field is called, how its text is checked and which names it offers.
#[derive(Clone, Copy)]
pub struct Asking<'a> {
    /// The name of the field, for its tooltip and for a screen reader.
    pub label: &'a str,
    /// What the empty field says.
    pub hint: &'a str,
    /// What the filter does and which keys the field takes, for the tooltip.
    pub about: &'a str,
    /// The names that can be written.
    pub names: &'a [Name],
    /// Why no names are there, where they could not be read.
    pub unread: Option<&'a str>,
    /// Says why a text is no filter. An empty one is the caller's to judge.
    pub check: &'a dyn Fn(&str) -> Result<(), FilterError>,
}

/// The filter as it is typed.
pub struct FilterLine {
    typed: String,
    checked: Checked,
    offers: Option<Offers>,
    /// Where the cursor stood when the names were offered.
    offered_at: Option<CharIndex>,
    /// It takes the keyboard as it is drawn next.
    takes_keys: bool,
    /// Its field, as last drawn.
    id: Option<Id>,
}

/// What the last text looked at came to: a frame asks for it several times, and a check may read a whole language.
#[derive(Default)]
struct Checked {
    text: String,
    /// How many names there were: more of them may make a text right.
    names: usize,
    wrong: Option<FilterError>,
    is_known: bool,
}

impl Checked {
    /// Why `text` is no filter as `asking` checks it.
    fn wrong(&mut self, asking: &Asking<'_>, text: &str) -> Option<&FilterError> {
        if !self.is_known || self.text != text || self.names != asking.names.len() {
            *self = Self {
                text: text.to_owned(),
                names: asking.names.len(),
                wrong: (asking.check)(text).err(),
                is_known: true,
            };
        }
        self.wrong.as_ref()
    }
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
    pub fn new(filter: String, takes_keys: bool) -> Self {
        Self {
            typed: filter,
            checked: Checked::default(),
            offers: None,
            offered_at: None,
            takes_keys,
            id: None,
        }
    }

    /// Whether the text is a filter as `asking` checks it.
    pub fn is_right(&mut self, asking: &Asking<'_>) -> bool {
        self.checked.wrong(asking, &self.typed).is_none()
    }

    /// Takes Esc before what lies under the line does, unless another field or a menu has it: it closes the list of names, and
    /// without one the person leaves the line, which this says.
    pub fn leaves(&mut self, ctx: &Context) -> bool {
        let is_other = ctx.memory(|memory| memory.focused()).is_some_and(|focused| Some(focused) != self.id);
        if is_other || Popup::is_any_open(ctx) || !ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            return false;
        }
        self.offers.take().is_none()
    }

    /// Whether the keyboard writes in the line, or will once it is drawn; a list of names it shows belongs to it.
    pub fn has_keys(&self, ctx: &Context) -> bool {
        let is_focused = |id| ctx.memory(|memory| memory.has_focus(id));
        self.takes_keys || self.offers.is_some() || self.id.is_some_and(is_focused)
    }

    /// The text as it is typed, right or wrong.
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// Writes `text` in place of what was typed, and takes the keyboard.
    pub fn write(&mut self, text: String) {
        self.typed = text;
        self.offers = None;
        self.takes_keys = true;
    }

    /// Draws the line with what `beside` puts right of it, and under it what is wrong with the filter. Gives the filter that
    /// Enter applies.
    pub fn ui(&mut self, ui: &mut Ui, asking: &Asking<'_>, beside: impl FnOnce(&mut Ui, &str)) -> Option<String> {
        let id = ui.scope_id().with("filter line");
        self.id = Some(id);
        let pick = self.keys(ui.ctx(), id);
        let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
        let drawn = ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            beside(ui, &self.typed);
            self.field(ui, (id, asking))
        });
        let drawn = drawn.inner;
        // once it is drawn: egui takes the keyboard from a field that a click of this frame missed, as the one that opened it did
        if core::mem::take(&mut self.takes_keys) {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        let is_entered = drawn.response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        self.offer(ui, asking.names, (&drawn, pick));
        if let Some(why) = asking.unread {
            ve_theme::props::notice(ui, Tone::Warn, format!("No names are offered, the fields could not be read: {why}"));
        }
        match self.checked.wrong(asking, &self.typed) {
            None => is_entered.then(|| self.typed.clone()),
            Some(why) => {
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

    fn field(&mut self, ui: &mut Ui, (id, asking): (Id, &Asking<'_>)) -> Drawn {
        let has_offers = self.offers.is_some();
        // while names are offered, Tab writes one and Escape closes them; else both leave the field
        let keys = EventFilter {
            tab: has_offers,
            escape: has_offers,
            horizontal_arrows: true,
            vertical_arrows: true,
        };
        let Self { typed, checked, .. } = self;
        let mut layouter = |ui: &Ui, text: &dyn TextBuffer, _wrap_width: f32| {
            let text = text.as_str();
            let job = marked(ui, text, checked.wrong(asking, text).map(|wrong| wrong_range(text, wrong)));
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let output = TextEdit::singleline(typed)
            .id(id)
            .hint_text(asking.hint)
            .char_limit(TEXT_MAX)
            .desired_width(f32::INFINITY)
            .event_filter(keys)
            .layouter(&mut layouter)
            .show(ui);
        let response = output.response.response.clone();
        response.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, asking.label));
        let response = Tip::new(asking.label).key("Enter").text(asking.about).show(response);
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
    fn offer(&mut self, ui: &Ui, names: &[Name], (field, pick): (&Drawn, Option<Pick>)) {
        let is_asked = field.response.has_focus() && ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::Space));
        if field.response.changed() || is_asked {
            self.offered_at = field.cursor;
            self.offers = field.cursor.and_then(|at| offers(&self.typed, byte_of(&self.typed, at), names));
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

/// `text` as the field draws it, the bytes `wrong` underlined.
fn marked(ui: &Ui, text: &str, wrong: Option<Range<usize>>) -> LayoutJob {
    let tokens = Tokens::of_ui(ui);
    let plain = TextFormat::simple(TextStyle::Body.resolve(ui.style()), tokens.colors.text);
    let underlined = TextFormat {
        underline: Stroke::new(tokens.stroke.medium, tokens.colors.crit),
        ..plain.clone()
    };
    let range = wrong.unwrap_or(0..0);
    let mut job = LayoutJob { break_on_newline: false, ..LayoutJob::default() };
    let parts = [
        (0..range.start, &plain),
        (range.clone(), &underlined),
        (range.end..text.len(), &plain),
    ];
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

/// The bytes of `text` to mark, which `wrong` says is no filter.
fn wrong_range(text: &str, wrong: &FilterError) -> Range<usize> {
    wrong_part(text, usize::try_from(wrong.at().get()).unwrap_or(usize::MAX))
}

/// The byte of `text` that the letter `at` begins at.
fn byte_of(text: &str, at: CharIndex) -> usize {
    text.char_indices().nth(at.0).map_or(text.len(), |(byte, _)| byte)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use ww_si::Bytes;

    #[test]
    fn a_text_is_checked_once_until_it_or_the_names_change() {
        let asked = Cell::new(0_u32);
        let check = |text: &str| {
            asked.set(asked.get() + 1);
            if text == "id" {
                Ok(())
            } else {
                Err(FilterError::wrong(Bytes::new(0), "no field has this name"))
            }
        };
        let names = [Name { text: "id".to_owned(), about: String::new() }];
        let asking = |names| Asking {
            label: "Filter",
            hint: "",
            about: "",
            names,
            unread: None,
            check: &check,
        };
        let mut checked = Checked::default();
        let wrong = checked.wrong(&asking(&[]), "ix").map(|wrong| wrong_range("ix", wrong));
        assert_eq!(wrong, Some(0..2), "the name no field has is marked");
        assert!(checked.wrong(&asking(&[]), "ix").is_some());
        assert_eq!(asked.get(), 1);
        assert_eq!(checked.wrong(&asking(&names), "id"), None);
        assert!(checked.wrong(&asking(&names), "ix").is_some());
        assert_eq!(asked.get(), 3);
    }

    #[test]
    fn a_letter_past_the_end_is_the_end() {
        assert_eq!([0, 1, 2, 9].map(|at| byte_of("éa", CharIndex(at))), [0, 2, 3, 3]);
    }
}
