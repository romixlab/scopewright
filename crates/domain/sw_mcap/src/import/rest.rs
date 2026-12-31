//! What is not read of a file, with the reasons.

use super::board::{Board, Holds};
use super::topic::Field;
use crate::container::{McapError, Reader};
use eventfull_reader_module::api::{LeftOutOwned, RestOwned};
use eventfull_reader_module::tables::{NoteLevel, NoteOwned, Place, sentence};
use ww_si::Count;
use ww_si::units::Item;

/// Most things left out that are told one by one.
const TOLD_MAX: usize = 1_000;

/// Why there is no track in `file`, whose topics are on `board`.
pub(super) fn nothing(file: &Reader, board: &Board) -> String {
    let why = left_out(file, board);
    if board.topics.is_empty() && why.is_empty() {
        return "The file holds no messages.".to_owned();
    }
    sentence(&format!("Nothing in the file can be shown. {}", why.join(" ")))
}

/// What only the reading of the whole of `file` showed, whose topics are on `board`.
pub(super) fn rest(file: &Reader, board: &Board) -> RestOwned {
    let counts = &board.shared.counts;
    let sent = board.topics.iter().map(|topic| match &topic.holds {
        Holds::Frames(frames) => frames.sent.get(),
        _ => 0,
    });
    let notes = [
        (counts.late, "Items that lie behind later ones of their track, and stand later than they came"),
        (counts.rounded, "Whole numbers beyond 2^53 that are rounded"),
        (counts.not_finite, "Values that are no number or infinite, and are not drawn"),
        (counts.other_kind, "Values of another kind than the first of their field, which are left out"),
        (counts.homeless, "Values of fields past the most that a file may have, which are left out"),
        (counts.cut, "Texts that are too long and are cut"),
        (
            Count::new(sent.sum()),
            "CAN frames that the recording device sent, which look as if it had received them",
        ),
        (file.doubtful_chunks(), "Chunks whose checksum is wrong, and whose messages are read all the same"),
    ];
    let mut texts = left_out(file, board);
    let more = texts.len().saturating_sub(TOLD_MAX);
    texts.truncate(TOLD_MAX);
    if more > 0 {
        texts.push(format!("And {more} more."));
    }
    RestOwned {
        notes: notes.into_iter().filter_map(|(items, text)| note(items, text)).collect(),
        left_out: texts.iter().map(|text| LeftOutOwned { text: sentence(text), at: None }).collect(),
        ..RestOwned::default()
    }
}

/// Tells how many `items` there are of what `text` says, unless there are none.
fn note(items: Count<Item, u64>, text: &str) -> Option<NoteOwned> {
    (items.get() > 0).then(|| NoteOwned {
        level: NoteLevel::Doubtful,
        place: Place::All,
        text: format!("{text}: {}.", items.get()),
    })
}

/// Sentences on what is left out: first what is wrong with the file, then topic by topic.
fn left_out(file: &Reader, board: &Board) -> Vec<String> {
    let mut told: Vec<_> = file.faults().iter().map(fault).collect();
    let mut add = |items: Count<Item, u64>, text: &str| {
        if items.get() > 0 {
            told.push(format!("{text}: {}.", items.get()));
        }
    };
    add(file.more_faults(), "Further damaged places in the file");
    add(board.homeless, "Messages of channels that the file does not define");
    add(
        board.shared.counts.moments,
        "Fields that hold a time, as a message stands at the time it was logged",
    );
    add(file.metadata(), "Metadata records");
    let (attached, more) = file.attachments();
    add(more, "Further attached files");
    told.extend(attached.iter().map(|name| format!("The attached file {name:?}.")));
    for topic in &board.topics {
        let name = &topic.name;
        match &topic.holds {
            Holds::Nothing(why) => told.push(format!("{name}, {} messages: {why}.", topic.messages.get())),
            Holds::Values(values) => {
                let left = values.fields.iter().filter_map(|(path, field)| match field {
                    Field::Left(why) if path.is_empty() => Some(format!("{name}: {why}.")),
                    Field::Left(why) => Some(format!("{name}.{path}: {why}.")),
                    Field::Track(..) | Field::Moment => None,
                });
                told.extend(left);
            }
            Holds::Frames(frames) if frames.errors.get() > 0 => {
                told.push(format!("{name}: messages that tell of an error on the bus: {}.", frames.errors.get()));
            }
            Holds::Frames(_) | Holds::Log(_) => {}
        }
        if let Some((messages, why)) = topic.broken {
            told.push(format!("{name}: messages that do not read to their end: {}. The first: {why}.", messages.get()));
        }
    }
    told
}

/// `error` as a sentence.
fn fault(error: &McapError) -> String {
    let text = error.to_string();
    let mut letters = text.chars();
    let first: String = letters.next().map(|first| first.to_uppercase().collect()).unwrap_or_default();
    format!("{first}{}.", letters.as_str())
}
