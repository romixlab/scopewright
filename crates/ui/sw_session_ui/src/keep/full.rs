//! The close ask while ended recordings hold data in RAM only, which the disk has not got (REC-27): how much there is and what
//! the disk lacks, and the ways on. Losing the data takes a second click, on a button that names how much it is.

use super::Keeper;
use super::ask::Answer;
use super::model::Command;
use egui::{ProgressBar, Ui};
use sw_api::sw_session_api::Unwritten;
use ve_basics::trim::bytes_text;
use ve_theme::{ActionButton, Tokens};

/// The ask's heading while data waits for the disk.
pub const ASK_FULL_TITLE: &str = "Not all of it is on the disk";
/// The ask's second try.
pub const ASK_TRY_AGAIN: &str = "Try again";
/// The ask's save to another disk.
pub const ASK_ELSEWHERE: &str = "Save elsewhere";

/// What the button says that gives up `bytes`.
pub fn ask_lose(bytes: u64) -> String {
    format!("Close and lose {}", bytes_text(bytes))
}

/// What the same button says once it was clicked.
pub fn ask_lose_for_good(bytes: u64) -> String {
    format!("Yes, lose {} for good", bytes_text(bytes))
}

/// What the ask says of `data` that waits for the disk of the project at `path`.
pub(super) fn text(data: &Unwritten, path: Option<&str>) -> String {
    let left = bytes_text(data.left.get());
    if data.writing {
        return format!(
            "The newest data of the recording goes from RAM to the disk: {left} of {} left.",
            bytes_text(data.of.get())
        );
    }
    let of = path.map_or_else(|| "the project".to_owned(), sw_panels::shown);
    let why = match data.missing.map(|missing| missing.get()) {
        Some(0) => format!("The disk of {of} says it has room, and refuses it."),
        Some(missing) => format!("The disk of {of} lacks {} of room.", bytes_text(missing)),
        None => format!("It is not written to {of} yet."),
    };
    format!("{left} of the recording are in RAM only. {why} Nothing is lost while the project stays open. Make room, then try again.")
}

/// How far the write of `data` is, from 0 to 1.
pub(super) fn done(data: &Unwritten) -> f32 {
    let of = data.of.get();
    let permille = of.saturating_sub(data.left.get()).saturating_mul(1_000).checked_div(of).unwrap_or(0);
    f32::from(u16::try_from(permille).unwrap_or(1_000)) / 1_000.0
}

impl Keeper {
    /// What ended recordings of the session hold in RAM only, as last read, while it is written or once the disk refused it. Before
    /// that it waits for the next save as any change does.
    pub(super) fn unwritten(&self) -> Option<Unwritten> {
        let data = self.shown.as_ref().and_then(|shown| shown.storage.unwritten);
        data.filter(|data| data.writing || data.missing.is_some())
    }

    /// The part of the ask about `data`.
    pub(super) fn unwritten_ui(&self, ui: &mut Ui, data: &Unwritten) {
        let path = self.shown.as_ref().and_then(|shown| shown.info.path.as_ref()).map(|path| path.0.as_str());
        ui.label(text(data, path));
        if data.writing {
            ui.add_space(Tokens::of_ui(ui).space.m);
            ui.add(ProgressBar::new(done(data)).show_percentage());
        }
    }

    /// Keeps an entry in `jobs` while the newest data of an ended recording is written, as a close does.
    pub(super) fn show_writing(&mut self, jobs: &ve_dash::Jobs) {
        let Some(data) = self.unwritten().filter(|data| data.writing) else {
            self.writing = None;
            return;
        };
        let start = || {
            jobs.start("Writing what was in RAM only")
                .uncancellable("It is lost if it does not get to the disk")
        };
        self.writing.get_or_insert_with(start).set(done(&data));
    }
}

/// Cancel, Close and lose, Save elsewhere and Try again, right to left from the last; `confirms` is what the person already
/// clicked to lose.
pub(super) fn buttons(ui: &mut Ui, data: &Unwritten, (busy, confirms): (bool, Option<u64>), save: Command) -> Option<Answer> {
    let wait = match (busy, data.writing) {
        (_, true) => Some("The data is being written".to_owned()),
        (true, false) => Some("The answer is on its way".to_owned()),
        (false, false) => None,
    };
    let left = data.left.get();
    let mut answer = None;
    let tooltip = "Write the data once more and close: make room on the disk first";
    if ui.add(ActionButton::new(ASK_TRY_AGAIN, tooltip).disabled_because(wait.clone())).clicked() {
        answer = Some(Answer::Save(save));
    }
    // TODO(REC-27): a store cannot move to another disk yet while data of it waits
    let why = "Data that is in RAM only goes to the disk of its project alone: make room there".to_owned();
    ui.add(ActionButton::new(ASK_ELSEWHERE, "Save the project on another disk").disabled_because(Some(why)));
    // confirmed for this much; more than that asks again
    let sure = confirms.is_some_and(|seen| left <= seen);
    let (label, tooltip) = if sure {
        (
            ask_lose_for_good(left),
            "This cannot be undone: the recording has a hole there, which says that the disk refused the data",
        )
    } else {
        (ask_lose(left), "Close without the data that the disk refuses; it asks once more")
    };
    if ui.add(ActionButton::new(&label, tooltip).danger().disabled_because(wait.clone())).clicked() {
        answer = Some(if sure { Answer::Lose(left) } else { Answer::Confirm(left) });
    }
    if ui
        .add(ActionButton::new(super::ASK_CANCEL, "Keep the project open (Esc)").disabled_because(wait))
        .clicked()
    {
        answer = Some(Answer::Cancel);
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Count;

    const MIB: u64 = 1 << 20;

    fn data(left: u64, missing: Option<u64>) -> Unwritten {
        Unwritten {
            left: Count::new(left * MIB),
            of: Count::new(40 * MIB),
            writing: false,
            missing: missing.map(|missing| Count::new(missing * MIB)),
        }
    }

    #[test]
    fn the_text_names_the_amount_the_room_missing_and_the_disk() {
        let told = text(&data(12, Some(10)), Some("/bench/long.wwt"));
        assert!(
            told.starts_with("12.0 MiB of the recording are in RAM only. The disk of /bench/long.wwt lacks 10.0 MiB of room."),
            "{told}"
        );
        let told = text(&data(12, Some(0)), None);
        assert!(told.contains("The disk of the project says it has room, and refuses it."), "{told}");
        assert!(text(&data(12, None), None).contains("not written to the project yet"));
    }

    #[test]
    fn the_progress_is_of_what_there_was_as_the_write_began() {
        let writing = Unwritten { writing: true, ..data(10, None) };
        assert!(text(&writing, None).ends_with("10.0 MiB of 40.0 MiB left."));
        assert!((done(&writing) - 0.75).abs() < f32::EPSILON);
        let empty = Unwritten { of: Count::new(0), ..data(0, None) };
        assert!(done(&empty).abs() < f32::EPSILON);
    }
}
