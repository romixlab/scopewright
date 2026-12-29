//! What a file says beside its curve: notes, and what is left out.

use std::collections::BTreeSet;

use eventfull_reader_module::api::{Extent, LeftOutOwned};
use eventfull_reader_module::tables::{NoteLevel, NoteOwned, Place, SENTENCE_MAX, sentence};
use sw_import_labspec::{Cells, CodePage, Date, Field, Spectrum, Step, Table, TableColumn};

use super::Texts;

/// The most steps of the history told, each a note.
const STEPS_MAX: usize = 500;
/// The most notes of further texts.
const TEXT_NOTES_MAX: usize = 200;
/// The most things named as left out, one by one.
const LEFT_OUT_NAMED_MAX: usize = 200;

/// The notes of `spectrum`, whose `texts` were read so, and what of its file is not given: `blank` fields and all else.
pub(super) fn said(spectrum: &Spectrum, texts: &Texts, blank: Vec<LeftOutOwned>) -> (Vec<NoteOwned>, Vec<LeftOutOwned>) {
    let mut notes = vec![code_page(spectrum.undecided.get(), texts)];
    history(&spectrum.history, &mut notes);
    let (further, mut left_out) = tables(&spectrum.tables);
    let mut further_texts = units_of_texts(spectrum);
    further_texts.extend(further);
    more(further_texts, TEXT_NOTES_MAX, &mut notes, |count| {
        told(format!("{count} further texts of the file are not listed."))
    });
    let mut all = unknown(spectrum);
    all.append(&mut left_out);
    all.extend(blank);
    let mut named = Vec::new();
    more(all, LEFT_OUT_NAMED_MAX, &mut named, |count| LeftOutOwned {
        text: format!("{count} further things of the file are left out."),
        at: None,
    });
    (notes, named)
}

/// Adds at most `max` of `all` to `into`, and then one that says how many are not there.
fn more<T>(all: Vec<T>, max: usize, into: &mut Vec<T>, rest: impl FnOnce(usize) -> T) {
    let over = all.len().saturating_sub(max);
    into.extend(all.into_iter().take(max));
    if over > 0 {
        into.push(rest(over));
    }
}

fn told(text: String) -> NoteOwned {
    NoteOwned { level: NoteLevel::Told, place: Place::All, text: sentence(&text) }
}

const fn named(page: CodePage) -> &'static str {
    match page {
        CodePage::Windows1251 => "Windows-1251",
        CodePage::Windows1252 => "Windows-1252",
    }
}

/// How many places of the texts would read otherwise in the other code page, and what speaks for the one used.
fn code_page(undecided: u64, texts: &Texts) -> NoteOwned {
    let speaks_for = texts.letters.page();
    let why = match speaks_for {
        _ if undecided == 0 => String::new(),
        None => " Too few letters of the texts and of the file's name make words to tell which it is.".to_owned(),
        Some(page) => {
            let example = texts.letters.words(page).example.as_deref().unwrap_or_default();
            let but = if page == texts.page { "The" } else { "But the" };
            let named = named(page);
            format!(" {but} letters of the texts and of the file's name make words in {named}, such as \"{example}\".")
        }
    };
    let used = named(texts.page);
    let text = format!(
        "The texts were read as {used}, which the file does not name. {undecided} places of them would be other characters in \
         the other code page.{why}"
    );
    let is_clear = undecided == 0 || speaks_for == Some(texts.page);
    let level = if is_clear { NoteLevel::Told } else { NoteLevel::Doubtful };
    NoteOwned { level, place: Place::All, text: sentence(&text) }
}

/// A note for each step of the history, with its time and settings.
fn history(steps: &[Step], notes: &mut Vec<NoteOwned>) {
    let all: Vec<NoteOwned> = steps.iter().take(STEPS_MAX).map(step).collect();
    notes.extend(all);
    let over = steps.len().saturating_sub(STEPS_MAX);
    if over > 0 {
        notes.push(told(format!("{over} further steps of the history are not listed.")));
    }
}

fn step(step: &Step) -> NoteOwned {
    let at = step.at.map_or_else(|| "at a time the file does not give".to_owned(), time);
    let settings = if step.parameters_text.is_empty() {
        String::new()
    } else {
        format!(" with {}", step.parameters_text)
    };
    told(format!("History, {at}: {}{settings}.", step.operation))
}

/// `13 Sep 2020 12:26:40 UTC`.
fn time(at: Date) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    const DAY: i64 = 86_400;
    let since = at.raw().div_euclid(1_000_000_000);
    let (days, in_day) = (since.div_euclid(DAY), since.rem_euclid(DAY));
    // the civil calendar from the days since 1970: years that begin in March, in eras of 400
    let shifted = days + 719_468;
    let (era, day_of_era) = (shifted.div_euclid(146_097), shifted.rem_euclid(146_097));
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * march_month + 2) / 5 + 1;
    let month = if march_month < 10 { march_month + 3 } else { march_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let month = usize::try_from(month - 1).ok().and_then(|at| MONTHS.get(at)).copied().unwrap_or("?");
    let (hours, minutes, seconds) = (in_day / 3600, in_day / 60 % 60, in_day % 60);
    format!("{day} {month} {year} {hours:02}:{minutes:02}:{seconds:02} UTC")
}

/// The blocks and numbers whose meaning is not known, each with its place.
fn unknown(spectrum: &Spectrum) -> Vec<LeftOutOwned> {
    let extent = |at: u64, len: usize| Some(Extent { at, len: len as u64 });
    let blocks = spectrum.blocks.iter().map(|block| LeftOutOwned {
        text: sentence(&format!(
            "A block of class \"{}\", kind \"{}\", name \"{}\", whose meaning is not known.",
            block.class, block.kind, block.name
        )),
        at: extent(block.at.get(), block.bytes.len()),
    });
    let numbers = spectrum.unknown.iter().map(|one| LeftOutOwned {
        text: sentence(&format!("{} bytes of {}, whose meaning is not known.", one.bytes.len(), one.part)),
        at: extent(one.at.get(), one.bytes.len()),
    });
    blocks.chain(numbers).collect()
}

/// The units of fields that are no number. Their condition is a text, which has no unit: `0,5` with a decimal comma.
fn units_of_texts(spectrum: &Spectrum) -> Vec<NoteOwned> {
    let fields = spectrum.fields().into_iter();
    let texts = fields.filter(|field| field.number.is_none() && !field.text.trim().is_empty() && !field.unit.trim().is_empty());
    let note = |field: Field| {
        told(format!(
            "The field \"{}\" is \"{}\", which is not read as a number. Its unit in the file is \"{}\".",
            field.name, field.text, field.unit
        ))
    };
    texts.map(note).collect()
}

/// The columns that are neither conditions nor history: their texts as notes, their times as left out.
fn tables(tables: &[Table]) -> (Vec<NoteOwned>, Vec<LeftOutOwned>) {
    let history = tables.iter().position(|table| table.kind == "Hist");
    let (mut notes, mut left_out) = (Vec::new(), Vec::new());
    for (at, table) in tables.iter().enumerate() {
        let is_history = history == Some(at);
        let values = table.columns.iter().find(|c| c.name == "Value");
        let has_fields = values.is_some_and(|c| matches!(c.cells, Cells::Texts(_)));
        let is_read = |c: &TableColumn| is_history && is_read_as_history(c) || has_fields && is_read_as_field(c);
        let mut names = BTreeSet::new();
        for column in &table.columns {
            // of several columns of one name the first is read
            let is_first = names.insert(column.name.as_str());
            if is_first && is_read(column) {
                continue;
            }
            match &column.cells {
                Cells::Texts(texts) => notes.extend(text_note(table, column, texts)),
                Cells::Dates(dates) if !dates.is_empty() => left_out.push(LeftOutOwned {
                    text: sentence(&format!("The times of column \"{}\" of the table \"{}\".", column.name, table.kind)),
                    at: None,
                }),
                Cells::Dates(_) => {}
            }
        }
    }
    (notes, left_out)
}

fn is_read_as_history(column: &TableColumn) -> bool {
    match column.name.as_str() {
        "Date" => matches!(column.cells, Cells::Dates(_)),
        "Operation" | "Param" => matches!(column.cells, Cells::Texts(_)),
        _ => false,
    }
}

fn is_read_as_field(column: &TableColumn) -> bool {
    matches!(column.name.as_str(), "Value" | "Unit") && matches!(column.cells, Cells::Texts(_))
}

/// The filled-in cells of a column as one note, each with the name of its row; none where all are empty.
fn text_note(table: &Table, column: &TableColumn, texts: &[String]) -> Option<NoteOwned> {
    let mut all = String::new();
    let filled = texts.iter().enumerate().filter(|(_, text)| !text.is_empty());
    for (row, text) in filled {
        // a note is cut at its limit, so no more than that is put together
        if all.len() > SENTENCE_MAX {
            break;
        }
        all.push_str(if all.is_empty() { " " } else { "; " });
        if let Some(row) = table.rows.get(row).filter(|row| !row.is_empty()) {
            all.push_str(row);
            all.push_str(": ");
        }
        all.push_str(text);
    }
    if all.is_empty() {
        None
    } else {
        Some(told(format!("Table \"{}\", column \"{}\":{all}", table.kind, column.name)))
    }
}
