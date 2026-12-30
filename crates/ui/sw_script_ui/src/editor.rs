//! The text of a script: its colours, its line numbers, what may be written next, the docs of a command, and what is
//! wrong with it below the line it is on.

mod message;
mod spot;

use crate::editor::message::message;
use crate::editor::spot::Spot;
use crate::view::{Fault, ScriptView};
use crate::words::{Word, byte_of, index_of, path_before, place_of, words};
use egui::text::{CCursor, CCursorRange, CharIndex, LayoutJob, TextFormat};
use egui::{Align, Align2, Area, Color32, Context, FontId, Frame, Galley, Id, Key, Margin, Modifiers, Order, Pos2, Rect, Response};
use egui::{RichText, Role, ScrollArea, Sense, Shape, Stroke, TextBuffer, TextEdit, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::sync::Arc;
use sw_agent::TileId;
use sw_script::complete::{Completion, Offer, complete};
use sw_script::help::{Help, help};
use sw_script::{CommandKind, Table};
use ve_theme::{Tip, Tokens, UiExt as _};

/// The name of the text to a screen reader and to a test.
pub(crate) const TEXT: &str = "Script text";

/// The height of the list of what may be written next, in points; it scrolls.
const OFFERS_HEIGHT_MAX: f32 = 220.0;

/// How strongly the ground of a marked line is coloured.
const GROUND: f32 = 0.16;

/// The editor of one tile.
#[derive(Default)]
pub(crate) struct Editor {
    coloured: Coloured,
    offers: Option<Offers>,
}

/// What may be written at the cursor.
struct Offers {
    /// The text the places below are places of.
    of: String,
    /// The character the cursor is at.
    at: CharIndex,
    /// The character the part begun starts at: what is picked replaces the text from here to the cursor.
    from: CharIndex,
    list: Vec<Completion>,
    /// There are more than the list holds.
    is_cut: bool,
    chosen: usize,
}

/// What the keyboard says to the list of offers.
enum Pick {
    Write(usize),
    Close,
}

/// The text laid out, kept until the text, what is wrong with it or the theme changes.
#[derive(Default)]
struct Coloured {
    key: u64,
    job: LayoutJob,
    /// Where something is wrong, the errors last: they are drawn over the warnings.
    spots: Vec<Spot>,
}

/// The colours and measures of the text.
struct Look {
    font: FontId,
    /// The height of a line.
    row: f32,
    /// The height of a message below a line.
    message: f32,
    /// The thickness of the line under what is wrong.
    under: f32,
    inks: Inks,
}

/// The colour of each kind of word, and of the line under what is wrong.
#[derive(Hash)]
struct Inks {
    plain: Color32,
    keyword: Color32,
    call: Color32,
    text: Color32,
    number: Color32,
    comment: Color32,
    error: Color32,
    warning: Color32,
}

/// An agent of the project: its tile and its name.
pub(crate) type Agent = (TileId, String);

/// A fault the person asks about, and the agent they ask.
pub(crate) type Asked = (Fault, TileId);

/// What is drawn into the text.
struct Marks<'a> {
    faults: &'a [Fault],
    look: &'a Look,
    /// The agents that can be asked about a fault.
    agents: &'a [Agent],
}

/// The lines of the text as they stand in the window. No line is broken, so each is one row.
struct Rows {
    galley: Arc<Galley>,
    at: Pos2,
    /// From the left to the right edge of the text, its line numbers included.
    across: egui::Rangef,
}

/// The text as this frame drew it.
struct Drawn {
    id: Id,
    response: Response,
    rows: Rows,
    /// The character the cursor is at, while the text has the keyboard.
    cursor: Option<CharIndex>,
    asked: Option<Asked>,
}

impl Editor {
    /// Draws the text of `view` and what is wrong with it. Returns the fault the person asks one of the
    /// `agents` about.
    pub(crate) fn ui(&mut self, ui: &mut Ui, view: &mut ScriptView, (table, agents): (Option<&Table>, &[Agent])) -> Option<Asked> {
        let faults = view.faults();
        let mut ask = None;
        for fault in faults.iter().filter(|fault| fault.at.is_none()) {
            if let Some(agent) = ui.horizontal(|ui| message(ui, fault, agents)).inner {
                ask = Some((fault.clone(), agent));
            }
        }
        // a text of another writer has other characters at the places of the list
        self.offers.take_if(|offers| offers.of != view.text());
        let id = ui.scope_id().with("script text");
        let pick = self.keys(ui.ctx(), id);
        let look = Look::of(ui);
        let mut shown = None;
        ScrollArea::both().id_salt("script text").auto_shrink([false; 2]).show(ui, |ui| {
            shown = Some(self.text(ui, id, view, &Marks { faults: &faults, look: &look, agents }));
        });
        let Some(mut text) = shown else { return ask };
        ask = text.asked.take().or(ask);
        self.offer(ui, view, table, (&text, pick));
        docs(view.text(), table, &text);
        ask
    }

    /// Takes the keys of the list of offers before the text gets them.
    fn keys(&mut self, ctx: &Context, id: Id) -> Option<Pick> {
        let offers = self.offers.as_mut()?;
        let pressed = |key| ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key));
        let last = offers.list.len().saturating_sub(1);
        if pressed(Key::ArrowDown) {
            offers.chosen = if offers.chosen >= last { 0 } else { offers.chosen + 1 };
        }
        if pressed(Key::ArrowUp) {
            offers.chosen = offers.chosen.checked_sub(1).unwrap_or(last);
        }
        if pressed(Key::Enter) || pressed(Key::Tab) {
            return Some(Pick::Write(offers.chosen));
        }
        pressed(Key::Escape).then(|| {
            // Escape takes the keyboard from the text too; here it only closes the list
            ctx.memory_mut(|memory| memory.request_focus(id));
            Pick::Close
        })
    }

    /// The text with its line numbers and marks, and the messages below its lines.
    fn text(&mut self, ui: &mut Ui, id: Id, view: &mut ScriptView, marks: &Marks<'_>) -> Drawn {
        let Marks { faults, look, .. } = *marks;
        let gutter = gutter(ui, view.text(), look);
        let wide = self.coloured.galley(ui, view.text(), (faults, look)).size().x + gutter.sum().x;
        let room = ui.available_size();
        // the grounds of the marked lines stand behind the text
        let behind = ui.painter().add(Shape::Noop);
        let coloured = &mut self.coloured;
        let mut layouter = |ui: &Ui, text: &dyn TextBuffer, _wrap_width: f32| coloured.galley(ui, text.as_str(), (faults, look));
        let output = TextEdit::multiline(view.text_mut())
            .id(id)
            .font(look.font.clone())
            .frame(Frame::new().inner_margin(gutter))
            .desired_width(wide.max(room.x))
            .min_size(vec2(0.0, room.y))
            .lock_focus(true)
            .layouter(&mut layouter)
            .show(ui);
        let response = output.response.response.clone();
        response.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, TEXT));
        if response.changed() {
            view.accept();
        }
        let rows = Rows {
            galley: output.galley,
            at: output.galley_pos,
            across: response.rect.x_range(),
        };
        ui.painter().set(behind, Shape::Vec(grounds(ui, view, faults, &rows)));
        ui.painter().extend(self.coloured.unders(&rows, look));
        numbers(ui, view, &rows, look);
        let asked = messages(ui, marks, &rows);
        Drawn {
            id,
            response,
            rows,
            cursor: output.cursor_range.map(|range| range.primary.index),
            asked,
        }
    }

    /// Keeps the list of what may be written next to the cursor, draws it, and writes what the person picks.
    fn offer(&mut self, ui: &Ui, view: &mut ScriptView, table: Option<&Table>, (text, pick): (&Drawn, Option<Pick>)) {
        let is_asked = text.response.has_focus() && ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::Space));
        if text.response.changed() || is_asked {
            self.offers = text.cursor.zip(table).and_then(|(at, table)| Offers::at(view, at, (table, is_asked)));
        }
        let Some(offers) = &mut self.offers else { return };
        let mut written = match pick {
            Some(Pick::Close) => return self.offers = None,
            // the key came with a text that has other offers by now
            Some(Pick::Write(chosen)) => (chosen < offers.list.len()).then_some(chosen),
            None => None,
        };
        let below = text.rows.of_character(offers.at).left_bottom();
        let area = Area::new(text.id.with("offers")).order(Order::Foreground).fixed_pos(below).constrain(true);
        let drawn = area.show(ui.ctx(), |ui| Frame::popup(ui.style()).show(ui, |ui| offers.ui(ui)).inner);
        written = drawn.inner.or(written);
        if let Some(offer) = written.and_then(|chosen| offers.list.get(chosen)) {
            let at = write(view, (offers.from, offers.at), &offer.name);
            put_cursor(ui.ctx(), text.id, at);
            self.offers = None;
        } else if text.cursor != Some(offers.at) && !drawn.response.contains_pointer() {
            self.offers = None;
        }
    }
}

impl Offers {
    /// What may be written at the character `at` of the text; `None` when that is nothing. Unless the person asked for
    /// the list, something must be begun there.
    fn at(view: &ScriptView, at: CharIndex, (table, is_asked): (&Table, bool)) -> Option<Self> {
        let text = view.text();
        let found = complete(text, place_of(text, at), view.info().used_as, table);
        let from = index_of(text, found.from)?.min(at);
        let begun = &text[byte_of(text, from)..byte_of(text, at)];
        let is_begun = !begun.is_empty() || text[..byte_of(text, at)].ends_with('.');
        let is_written = matches!(found.entries.as_slice(), [only] if only.name == begun);
        let is_shown = !found.entries.is_empty() && !is_written && (is_asked || is_begun);
        is_shown.then(|| Self {
            of: text.to_owned(),
            from,
            at,
            list: found.entries,
            is_cut: found.more.get() > 0,
            chosen: 0,
        })
    }

    /// Draws the list; returns the one clicked.
    fn ui(&self, ui: &mut Ui) -> Option<usize> {
        let mut clicked = None;
        ScrollArea::vertical().id_salt("offers").max_height(OFFERS_HEIGHT_MAX).show(ui, |ui| {
            for (index, offer) in self.list.iter().enumerate() {
                ui.horizontal(|ui| {
                    let is_chosen = index == self.chosen;
                    let name = ui.selectable_label(is_chosen, RichText::new(&offer.name).monospace());
                    if is_chosen {
                        name.scroll_to_me(None);
                    }
                    let name = Tip::new(offer.name.as_str()).key("Tab").text(offer.summary.as_str()).show(name);
                    clicked = name.clicked().then_some(index).or(clicked);
                    ui.muted_label(kind_word(offer.kind));
                    if !offer.takes.is_empty() {
                        ui.muted_label(offer.takes.as_str());
                    }
                });
            }
            if self.is_cut {
                ui.muted_label("The list is cut here: write on to narrow it down.");
            }
        });
        clicked
    }
}

/// What `kind` is, in a word.
fn kind_word(kind: Offer) -> &'static str {
    match kind {
        Offer::Key => "key",
        Offer::Value => "value",
        Offer::Area => "area",
        Offer::Command(CommandKind::Method) => "command",
        Offer::Command(CommandKind::Property) => "property",
        Offer::Command(CommandKind::Stream) => "stream",
        Offer::Command(CommandKind::Sink) => "sink",
        Offer::Command(CommandKind::Array) => "array",
        Offer::Function => "function",
    }
}

/// Writes `name` in place of the characters `from` to `at`. Returns the character after it.
fn write(view: &mut ScriptView, (from, at): (CharIndex, CharIndex), name: &str) -> CharIndex {
    let bytes = byte_of(view.text(), from)..byte_of(view.text(), at);
    view.text_mut().replace_range(bytes, name);
    view.accept();
    from + name.chars().count()
}

/// Puts the cursor of the text `id` before the character `at`, and the keyboard on the text.
fn put_cursor(ctx: &Context, id: Id, at: CharIndex) {
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at))));
    state.store(ctx, id);
    ctx.memory_mut(|memory| memory.request_focus(id));
}

/// Shows the docs of the command under the pointer.
fn docs(text: &str, table: Option<&Table>, drawn: &Drawn) {
    let Some((pointer, table)) = drawn.response.hover_pos().zip(table) else {
        return;
    };
    let at = drawn.rows.galley.cursor_from_pos(pointer - drawn.rows.at).index;
    if !drawn.rows.of_character(at).expand(drawn.rows.height()).contains(pointer) {
        return;
    }
    let is_name = |c: &char| c.is_alphanumeric() || *c == '_';
    let end = at + text.chars().skip(at.0).take_while(is_name).count();
    let Some(help) = help(path_before(text, end), table) else { return };
    let says = help_text(&help);
    drawn
        .response
        .clone()
        .on_hover_ui_at_pointer(|ui| Tip::new(help.path.as_str()).text(says.as_str()).ui(ui));
}

/// The docs of a command, what it takes and does, and a line that uses it.
fn help_text(help: &Help) -> String {
    let mut says = help.docs.clone();
    for argument in &help.arguments {
        let optional = if argument.is_optional { ", may be left out" } else { "" };
        says.push_str(&format!("\n{}: {}{optional}", argument.name, argument.takes));
    }
    if !help.value.is_empty() {
        says.push_str(&format!("\nHolds {}", help.value));
    }
    if !help.does.is_empty() {
        says.push_str(&format!("\nIt {}.", help.does));
    }
    says.push_str(&format!("\nExample: {}", help.example));
    says
}

impl Rows {
    /// The line `line`, from 1, over the whole width of the text.
    fn of_line(&self, line: u32) -> Option<Rect> {
        let row = self.galley.rows.get(usize::try_from(line).ok()?.checked_sub(1)?)?;
        let down = egui::Rangef::new(self.at.y + row.min_y(), self.at.y + row.max_y());
        Some(Rect::from_x_y_ranges(self.across, down))
    }

    fn of_character(&self, at: CharIndex) -> Rect {
        self.galley.pos_from_cursor(CCursor::new(at)).translate(self.at.to_vec2())
    }

    /// The height of the first line, for how near the pointer has to be.
    fn height(&self) -> f32 {
        self.galley.rows.first().map_or(0.0, |row| row.height())
    }
}

/// The room left of the text: its line numbers and the mark of a line.
fn gutter(ui: &Ui, text: &str, look: &Look) -> Margin {
    let digits = text.split('\n').count().max(100).ilog10() + 1;
    let digit = ui.fonts_mut(|fonts| fonts.glyph_width(&look.font, '0'));
    // a script has at most 49,152 lines, five digits, which fit an `i8` in any legible size
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a float cast to an integer saturates, and the room stays legible"
    )]
    let left = ((digits as f32 + 3.0) * digit) as i8;
    Margin { left, right: 8, top: 4, bottom: 4 }
}

/// The grounds of the lines that are marked: changed by another writer, running, wrong.
fn grounds(ui: &Ui, view: &ScriptView, faults: &[Fault], rows: &Rows) -> Vec<Shape> {
    let tokens = Tokens::of_ui(ui);
    let colors = &tokens.colors;
    let changed = view.changed().into_iter().flat_map(|changed| changed.lines.iter().copied());
    let changed = changed.map(|line| (line, colors.accent_alt));
    let wrong = faults.iter().filter(|fault| fault.is_error).filter_map(|fault| fault.at);
    let wrong = wrong.map(|at| (at.line, colors.crit));
    let running = view.running_line().map(|line| (line, colors.accent));
    let marked = changed.chain(running).chain(wrong);
    marked
        .filter_map(|(line, color)| Some(Shape::rect_filled(rows.of_line(line)?, 0.0, color.gamma_multiply(GROUND))))
        .collect()
}

/// The numbers of the lines in view, with a sign at the line that runs and at those another writer changed.
fn numbers(ui: &Ui, view: &ScriptView, rows: &Rows, look: &Look) {
    let clip = ui.clip_rect();
    let digit = ui.fonts_mut(|fonts| fonts.glyph_width(&look.font, '0'));
    let running = view.running_line();
    let lines = 1..=u32::try_from(rows.galley.rows.len()).unwrap_or(u32::MAX);
    let in_view = lines.filter_map(|line| Some((line, rows.of_line(line)?)));
    for (line, rect) in in_view.filter(|(_, rect)| rect.intersects(clip)) {
        let right = pos2(rows.at.x - digit, rect.top());
        ui.painter().text(right, Align2::RIGHT_TOP, line, look.font.clone(), look.inks.comment);
        let is_changed = view.changed().is_some_and(|changed| changed.lines.contains(&line));
        let (sign, says) = if running == Some(line) {
            ("▶", format!("Line {line} runs now"))
        } else if is_changed {
            ("+", format!("Line {line} was changed elsewhere"))
        } else {
            continue;
        };
        ui.painter().text(rect.left_top(), Align2::LEFT_TOP, sign, look.font.clone(), look.inks.plain);
        let left = Rect::from_min_max(rect.left_top(), pos2(rows.at.x, rect.bottom()));
        let sign = ui.interact(left, ui.scope_id().with(("line", line)), Sense::hover());
        sign.widget_info(|| WidgetInfo::labeled(Role::Label, true, &says));
        Tip::new(says.as_str()).show(sign);
    }
}

/// The messages of the faults, each below its line. Returns the one the person asks an agent about.
fn messages(ui: &mut Ui, marks: &Marks<'_>, rows: &Rows) -> Option<Asked> {
    let mut asked = None;
    let mut above: Vec<u32> = Vec::with_capacity(marks.faults.len());
    for fault in marks.faults {
        let Some(at) = fault.at else { continue };
        let earlier = above.iter().filter(|line| **line == at.line).count();
        above.push(at.line);
        let Some(line) = rows.of_line(at.line) else { continue };
        let top = line.top() + marks.look.row + earlier as f32 * marks.look.message;
        // as wide as what is seen of the text, wherever it is scrolled to
        let left = rows.at.x.max(ui.clip_rect().left());
        let place = Rect::from_min_max(pos2(left, top), pos2(ui.clip_rect().right().max(left), top + marks.look.message));
        let builder = UiBuilder::new()
            .id_salt(("message", above.len()))
            .max_rect(place)
            .layout(egui::Layout::left_to_right(Align::Center));
        if let Some(agent) = message(&mut ui.new_child(builder), fault, marks.agents) {
            asked = Some((fault.clone(), agent));
        }
    }
    asked
}

impl Look {
    fn of(ui: &Ui) -> Self {
        let tokens = Tokens::of_ui(ui);
        let (colors, ground) = (&tokens.colors, ui.visuals().panel_fill);
        let ink = |color| tokens.legible(color, ground);
        let font = tokens.type_scale.monospace.font_id();
        Self {
            row: ui.fonts_mut(|fonts| fonts.row_height(&font)),
            message: ui.spacing().interact_size.y + ui.spacing().item_spacing.y,
            under: tokens.stroke.thick,
            font,
            inks: Inks {
                plain: colors.text,
                keyword: ink(colors.cat[0]),
                call: ink(colors.cat[1]),
                text: ink(colors.cat[2]),
                number: ink(colors.cat[3]),
                comment: ink(colors.text_muted),
                error: ink(colors.crit),
                warning: ink(colors.warn),
            },
        }
    }
}

impl Inks {
    fn of(&self, word: Word) -> Color32 {
        match word {
            Word::Plain => self.plain,
            Word::Keyword => self.keyword,
            Word::Call => self.call,
            Word::Text => self.text,
            Word::Number => self.number,
            Word::Comment => self.comment,
        }
    }
}

impl Coloured {
    /// `text` laid out, no line broken, with room for the messages below their lines.
    fn galley(&mut self, ui: &Ui, text: &str, (faults, look): (&[Fault], &Look)) -> Arc<Galley> {
        let mut hasher = DefaultHasher::new();
        (text, faults, &look.inks, look.row.to_bits(), look.message.to_bits()).hash(&mut hasher);
        let key = hasher.finish();
        if self.key != key || self.job.text != text {
            let mut spots: Vec<Spot> = faults.iter().filter_map(|fault| Spot::of(text, fault)).collect();
            spots.sort_by_key(|spot| spot.is_error);
            *self = Self { key, job: job(text, look), spots };
        }
        let mut galley = ui.fonts_mut(|fonts| fonts.layout_job(self.job.clone()));
        if !self.spots.is_empty() {
            self.make_room(Arc::make_mut(&mut galley), look.message);
        }
        galley
    }

    /// Makes each row of `galley` taller by the height `message` for every message below it, its text at the top. A line
    /// height of the text's format cannot: egui puts the text in the middle of it.
    fn make_room(&self, galley: &mut Galley, message: f32) {
        let mut down = 0.0;
        galley.mesh_bounds = Rect::NOTHING;
        for (line, placed) in (1..).zip(&mut galley.rows) {
            placed.pos.y += down;
            let room = self.spots.iter().filter(|spot| spot.line == line).count() as f32 * message;
            if room > 0.0 {
                Arc::make_mut(&mut placed.row).size.y += room;
                down += room;
            }
            galley.mesh_bounds |= placed.visuals.mesh_bounds.translate(placed.pos.to_vec2());
        }
        galley.rect.max.y += down;
    }

    /// The lines under what is wrong. An underline of the text itself would stand below the messages, at the foot of
    /// the taller line.
    fn unders(&self, rows: &Rows, look: &Look) -> impl Iterator<Item = Shape> {
        self.spots.iter().filter(|spot| !spot.under.is_empty()).map(move |spot| {
            let (from, to) = (rows.of_character(spot.under.start), rows.of_character(spot.under.end));
            let ink = if spot.is_error { look.inks.error } else { look.inks.warning };
            let foot = from.top() + look.row - look.under / 2.0;
            Shape::hline(from.left()..=to.left(), foot, Stroke::new(look.under, ink))
        })
    }
}

/// The layout of `text`: a section for each piece of one colour.
fn job(text: &str, look: &Look) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    for (range, word) in words(text) {
        job.append(&text[range], 0.0, TextFormat::simple(look.font.clone(), look.inks.of(word)));
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_script_api::TextPlace;

    /// A name is missing in line 2.
    fn no_name() -> Fault {
        Fault {
            at: Some(TextPlace { line: 2, column: 5 }),
            message: "no name".to_owned(),
            is_error: true,
        }
    }

    #[test]
    fn a_line_with_a_message_below_keeps_its_text_at_the_top() {
        let mut h = egui_kittest::Harness::new_ui(|ui| {
            let look = Look::of(ui);
            let galley = Coloured::default().galley(ui, "let a = 1;\nlet if = 2;\nb", (&[no_name()], &look));
            let [first, second, third] = galley.rows.as_slice() else {
                panic!("three lines")
            };
            assert_eq!(second.glyphs[0].pos.y, first.glyphs[0].pos.y, "as high as in a line without a message");
            assert_eq!(second.height(), first.height() + look.message, "the message has its room");
            assert_eq!(third.min_y(), second.max_y(), "the next line stands below the message");
            assert_eq!(galley.size().y, third.max_y());
        });
        h.run_steps(1);
    }

    #[test]
    fn what_is_wrong_is_underlined_above_its_message() {
        let mut h = egui_kittest::Harness::new_ui(|ui| {
            let (look, mut coloured) = (Look::of(ui), Coloured::default());
            let galley = coloured.galley(ui, "let a = 1;\nlet if = 2;\nb", (&[no_name()], &look));
            let rows = Rows {
                galley,
                at: pos2(20.0, 10.0),
                across: egui::Rangef::new(0.0, 100.0),
            };
            let is_plain = |job: &LayoutJob| job.sections.iter().all(|section| section.format.underline == Stroke::NONE);
            assert!(is_plain(&rows.galley.job), "an underline of the text stands below the message");
            let line = rows.of_line(2).expect("three lines");
            assert!(line.height() > look.row, "the message has its room");
            let drawn: Vec<Shape> = coloured.unders(&rows, &look).collect();
            let [Shape::LineSegment { points: [from, to], stroke }] = drawn.as_slice() else {
                panic!("{drawn:?}")
            };
            assert_eq!((from.x, to.x), (rows.of_character(CharIndex(15)).left(), rows.of_character(CharIndex(17)).left()));
            assert!(from.y == to.y && from.y > line.top() + look.row / 2.0 && from.y < line.top() + look.row);
            assert_eq!(stroke.color, look.inks.error);
        });
        h.run_steps(1);
    }
}
