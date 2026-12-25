//! How the text becomes lines, cells and numbers, each choice with the reason of its guess.

use super::Due;
use super::read::{Part, Read};
use egui::Ui;
use sw_data_api::{CsvDecimal, CsvEncoding, CsvQuote, CsvSeparator};
use ve_basics::fold_rest;
use ve_theme::props::{PropertyRow, Segmented, TextField, notice};
use ve_theme::{ActionButton, Tip, Tone};
use ww_api::prelude::MaxLen;
use ww_si::units::Line;
use ww_si::{Index, Minutes};

/// Width of a field for a number, in points.
const NUMBER_WIDTH: f32 = 90.0;
/// The most digits a line's number has.
const LINE_DIGITS_MAX: usize = 19;
/// The most a clock is ahead of UTC or behind it.
const CLOCK_MAX: Minutes<i16> = Minutes::new(14 * 60);

/// A choice of a few: what it chooses, its label, what it means and why it is off.
type Item<T> = (T, &'static str, &'static str, Option<&'static str>);

/// Draws the choices of the whole text; answers the preview a correction needs.
pub(super) fn show(ui: &mut Ui, read: &mut Read) -> Option<Due> {
    let mut is_changed = encoding(ui, read);
    is_changed |= separator(ui, read);
    is_changed |= decimal(ui, read);
    is_changed |= grouping(ui, read);
    is_changed |= head(ui, read);
    is_changed |= first(ui, read);
    let (header, rest) = fold_rest(ui, "sw_import_ui.text", "Quotes, comments, a line of units and the clock of dates", |ui| {
        let mut is_changed = quote(ui, read);
        is_changed |= comment(ui, read);
        is_changed |= units(ui, read);
        (is_changed, clock(ui, read))
    });
    Tip::new("More of how the text is read").text("Shows the choices few texts need").show(header);
    let (is_changed_below, is_clock_changed) = rest.unwrap_or_default();
    if is_changed || is_changed_below || is_clock_changed {
        read.not_taken = None;
    }
    not_taken(ui, read);
    // a clock alone changes no column, but where none is known yet they are to be guessed
    let is_guess = is_clock_changed && read.columns().is_empty();
    if is_changed || is_changed_below || is_guess {
        Some(Due::Columns)
    } else {
        is_clock_changed.then_some(Due::Rows)
    }
}

/// Says what was typed and not taken, with a button that goes on without it.
fn not_taken(ui: &mut Ui, read: &mut Read) {
    let Some(why) = &read.not_taken else {
        return;
    };
    notice(ui, Tone::Crit, format!("{why}."));
    if ui.add(ActionButton::new("Leave it as it was", "Goes on with what the field shows now")).clicked() {
        read.not_taken = None;
    }
}

/// Notes that `typed` was not taken. The field shows again what is used.
fn refuse(read: &mut Read, typed: &str, why: &str) {
    read.not_taken = Some(format!("\"{}\" was not taken. {why}", sw_panels::shown_name(typed)));
}

/// One choice of `items`; answers the one picked.
fn pick<T: Copy + PartialEq>(
    ui: &mut Ui,
    read: &mut Read,
    (part, name, about): (Part, &str, &str),
    now: T,
    items: &[Item<T>],
) -> Option<T> {
    let mut value = now;
    let about = read.about(part, about);
    PropertyRow::new(name).tooltip(about.clone()).inline().show(ui, |ui| {
        let choice = Segmented::new(&mut value).id_salt(("sw_import_ui.text", name));
        let choice = items.iter().fold(choice, |choice, (value, label, means, off)| {
            // the reason stands at what was guessed too, where the pointer is when a person doubts it
            let tip = if *value == now {
                format!("{means}\n{about}")
            } else {
                (*means).to_owned()
            };
            choice.item_if(*value, *label, tip, *off)
        });
        // one of a later version is shown as such, and stays until another is picked
        let is_known = items.iter().any(|(value, ..)| *value == now);
        let choice = if is_known {
            choice
        } else {
            choice.item(now, "Unknown", format!("One this version does not know\n{about}"))
        };
        choice.show(ui);
    });
    open(ui, read, (part, name));
    if value == now {
        return None;
    }
    read.chosen(part);
    Some(value)
}

/// Says that `part` is open and what else it may be, with a button that takes the guess.
fn open(ui: &mut Ui, read: &mut Read, (part, name): (Part, &str)) {
    let Some(other) = read.open(part) else {
        return;
    };
    notice(ui, Tone::Warn, format!("Look at \"{name}\": {other}"));
    let button = ActionButton::new(format!("\"{name}\" is right"), "Takes the guess as it is and stops asking");
    if ui.add(button).clicked() {
        read.chosen(part);
    }
}

fn encoding(ui: &mut Ui, read: &mut Read) -> bool {
    let items = [
        (CsvEncoding::Utf8, "UTF-8", "What most programs write", None),
        (
            CsvEncoding::Utf16Le,
            "UTF-16 LE",
            "Two bytes a character, the low one first: \"Unicode text\" of a spreadsheet",
            None,
        ),
        (CsvEncoding::Utf16Be, "UTF-16 BE", "Two bytes a character, the high one first", None),
        (CsvEncoding::Windows1252, "Windows-1252", "What older programs in western Europe write", None),
    ];
    let row = (Part::Encoding, "Encoding", "How the bytes are text.");
    let now = read.text.encoding;
    let picked = pick(ui, read, row, now, &items);
    picked.map(|encoding| read.text.encoding = encoding).is_some()
}

fn separator(ui: &mut Ui, read: &mut Read) -> bool {
    let no_comma = (read.text.decimal == CsvDecimal::Comma).then_some("A comma stands before the decimals. Change the decimal sign first");
    let items = [
        (CsvSeparator::Comma, "Comma", "Cells stand apart by ,", no_comma),
        (CsvSeparator::Semicolon, "Semicolon", "Cells stand apart by ;", None),
        (CsvSeparator::Tab, "Tab", "Cells stand apart by a tab, as a spreadsheet copies them", None),
        (CsvSeparator::Pipe, "Bar", "Cells stand apart by |", None),
        (CsvSeparator::Spaces, "Spaces", "Cells stand apart by one space or more", None),
    ];
    let row = (Part::Separator, "Separator", "What stands between two cells.");
    let now = read.text.separator;
    let picked = pick(ui, read, row, now, &items);
    picked.map(|separator| read.text.separator = separator).is_some()
}

fn decimal(ui: &mut Ui, read: &mut Read) -> bool {
    let is_comma = read.text.separator == CsvSeparator::Comma;
    let no_comma = is_comma.then_some("A comma stands between the cells. Change the separator first");
    let items = [
        (CsvDecimal::Point, "1.5", "A point stands before the decimals", None),
        (CsvDecimal::Comma, "1,5", "A comma stands before the decimals", no_comma),
    ];
    let row = (Part::Decimal, "Decimal sign", "What stands before the decimals of a number.");
    let now = read.text.decimal;
    let Some(decimal) = pick(ui, read, row, now, &items) else {
        return false;
    };
    read.text.decimal = decimal;
    // the sign can't group digits too: the two change places
    let (sign, other) = match decimal {
        CsvDecimal::Point => (".", ","),
        CsvDecimal::Comma => (",", "."),
        CsvDecimal::Unknown(_) => return true,
    };
    if read.text.grouping.as_ref().is_some_and(|grouping| grouping.as_str() == sign) {
        read.text.grouping = MaxLen::new(other.to_owned()).ok();
    }
    true
}

/// What groups digits, as a choice shows it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grouping {
    Nothing,
    By(&'static str),
    /// A character of the text that is not one of the usual.
    Other,
}

/// The usual characters that group digits.
const GROUPS: [(&str, &str, &str); 4] = [
    (",", "1,000", "A comma groups the digits before the decimals"),
    (".", "1.000", "A point groups the digits before the decimals"),
    ("'", "1'000", "An apostrophe groups the digits before the decimals"),
    (" ", "1 000", "A space groups the digits before the decimals"),
];

fn grouping(ui: &mut Ui, read: &mut Read) -> bool {
    let now = match read.text.grouping.as_ref().map(|grouping| grouping.as_str()) {
        None => Grouping::Nothing,
        Some(by) => GROUPS
            .iter()
            .find(|(group, ..)| *group == by)
            .map_or(Grouping::Other, |(group, ..)| Grouping::By(*group)),
    };
    let sign = match read.text.decimal {
        CsvDecimal::Point => Some("."),
        CsvDecimal::Comma => Some(","),
        CsvDecimal::Unknown(_) => None,
    };
    let mut items: Vec<Item<Grouping>> = vec![(Grouping::Nothing, "1000", "Nothing groups the digits before the decimals", None)];
    items.extend(GROUPS.map(|(by, label, means)| {
        let off = (Some(by) == sign).then_some("It stands before the decimals already");
        (Grouping::By(by), label, means, off)
    }));
    if now == Grouping::Other {
        items.push((now, "Other", "Another character of the text groups the digits, such as a thin space", None));
    }
    let row = (Part::Decimal, "Thousands", "What groups the digits before the decimals.");
    // an open guess stands at the decimal sign, with which this one is guessed
    let mut value = now;
    let about = read.about(row.0, row.2);
    PropertyRow::new(row.1).tooltip(about).inline().show(ui, |ui| {
        let choice = Segmented::new(&mut value).id_salt("sw_import_ui.grouping");
        let items = items.into_iter();
        items
            .fold(choice, |choice, (value, label, means, off)| choice.item_if(value, label, means, off))
            .show(ui);
    });
    if value == now {
        return false;
    }
    read.chosen(Part::Decimal);
    read.text.grouping = match value {
        Grouping::By(by) => MaxLen::new(by.to_owned()).ok(),
        Grouping::Nothing | Grouping::Other => None,
    };
    true
}

fn quote(ui: &mut Ui, read: &mut Read) -> bool {
    let items = [
        (CsvQuote::Double, "Double", "A cell may stand in \"double quotes\"", None),
        (CsvQuote::Single, "Single", "A cell may stand in 'single quotes'", None),
        (CsvQuote::Off, "No quotes", "A quote is a character like any other", None),
    ];
    let row = (Part::Quote, "Quotes", "What a cell with a separator or a line end in it stands between.");
    let now = read.text.quote;
    let picked = pick(ui, read, row, now, &items);
    picked.map(|quote| read.text.quote = quote).is_some()
}

/// The number of a line as a person counts it, 1 the first.
fn counted(line: Index<Line, u64>) -> String {
    line.get().saturating_add(1).to_string()
}

/// The line a person wrote, 1 the first.
fn line_of(text: &str) -> Option<Index<Line, u64>> {
    text.trim().parse::<u64>().ok()?.checked_sub(1).map(Index::new)
}

/// What a field for a line answers: a line, or none where the text may have no such line.
type LineTyped = Option<Index<Line, u64>>;

/// A field for the number of a line, empty for none; answers what was typed once it is a line, or none where that
/// may be.
fn line_field(ui: &mut Ui, read: &mut Read, (label, about): (&str, &str), (now, may_be_none): (LineTyped, bool)) -> Option<LineTyped> {
    let shown = now.map(counted).unwrap_or_default();
    let field = TextField::new(&shown)
        .id_salt(("sw_import_ui.line", label))
        .label(label)
        .hint("none")
        .tooltip(about)
        .width(NUMBER_WIDTH)
        .char_limit(LINE_DIGITS_MAX)
        .trim()
        .show(ui);
    let typed = field.committed.as_deref()?;
    if typed.is_empty() && may_be_none {
        return Some(None);
    }
    let line = line_of(typed);
    if line.is_none() {
        refuse(read, typed, "A line is a number from 1");
    }
    line.map(Some)
}

fn head(ui: &mut Ui, read: &mut Read) -> bool {
    let about = read.about(
        Part::Head,
        "The line with the names of the columns, 1 the first of the text. Empty for a text without names.",
    );
    let now = read.text.head;
    let row = PropertyRow::new("Line with the names").tooltip(about.clone()).inline();
    let typed = row.show(ui, |ui| line_field(ui, read, ("Head line", about.as_str()), (now, true))).inner;
    open(ui, read, (Part::Head, "Line with the names"));
    let Some(head) = typed else {
        return false;
    };
    read.set_head(head);
    true
}

fn first(ui: &mut Ui, read: &mut Read) -> bool {
    let about = "The line of the first row, 1 the first of the text. What stands above it is not read.";
    let now = Some(read.text.first);
    let row = PropertyRow::new("First row").tooltip(about).inline();
    let typed = row.show(ui, |ui| line_field(ui, read, ("First row line", about), (now, false))).inner;
    let is_changed = typed.flatten().map(|first| read.set_first(first)).is_some();
    if let Some(why) = read.layout_problem() {
        notice(ui, Tone::Crit, format!("{why}."));
    }
    is_changed
}

fn units(ui: &mut Ui, read: &mut Read) -> bool {
    let about = read.about(
        Part::Units,
        "The line that holds units alone, 1 the first of the text. Empty for a text without one.",
    );
    let now = read.text.units;
    let row = PropertyRow::new("Line with the units").tooltip(about.clone()).inline();
    let typed = row.show(ui, |ui| line_field(ui, read, ("Units line", about.as_str()), (now, true))).inner;
    open(ui, read, (Part::Units, "Line with the units"));
    typed.map(|units| read.set_units(units)).is_some()
}

fn comment(ui: &mut Ui, read: &mut Read) -> bool {
    let about = "What a line begins with that is no row, such as #. Empty for a text without such lines.";
    let now = read.text.comment.as_ref().map(|comment| sw_panels::shown(comment.as_str())).unwrap_or_default();
    let row = PropertyRow::new("Comments begin with").tooltip(about).inline();
    let field = row.show(ui, |ui| {
        let field = TextField::new(&now).id_salt("sw_import_ui.comment").label("Comment sign").hint("none");
        field.tooltip(about).width(NUMBER_WIDTH).char_limit(1).trim().show(ui)
    });
    let Some(typed) = &field.inner.committed else {
        return false;
    };
    let is_sign = typed.chars().all(|c| c.is_ascii_graphic());
    match MaxLen::new(typed.clone()) {
        Ok(sign) if is_sign => read.text.comment = (!typed.is_empty()).then_some(sign),
        _ => {
            refuse(read, typed, "Comments begin with one sign of ASCII, such as #");
            return false;
        }
    }
    read.chosen(Part::Comment);
    true
}

fn clock(ui: &mut Ui, read: &mut Read) -> bool {
    let about = "How far the clock of dates without a zone of their own is ahead of UTC, in minutes: 60 for Berlin in winter.";
    let now = read.text.utc_offset.get().to_string();
    let row = PropertyRow::new("Clock ahead of UTC, min").tooltip(about).inline();
    let field = row.show(ui, |ui| {
        let field = TextField::new(&now).id_salt("sw_import_ui.clock").label("Clock offset in minutes");
        field.tooltip(about).width(NUMBER_WIDTH).trim().show(ui)
    });
    let Some(typed) = &field.inner.committed else {
        return false;
    };
    let offset = typed.parse::<i16>().ok().filter(|minutes| minutes.unsigned_abs() <= CLOCK_MAX.get().unsigned_abs());
    let Some(offset) = offset else {
        refuse(read, typed, "A clock is at most 840 min ahead of UTC or behind it");
        return false;
    };
    read.text.utc_offset = Minutes::new(offset);
    read.chosen(Part::Clock);
    true
}
