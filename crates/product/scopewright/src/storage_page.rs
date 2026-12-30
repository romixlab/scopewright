//! The page "Storage" of the Settings window: the files taken off the timeline whose bytes the project in front still holds,
//! by name and size, and the button that deletes them for good (FILE-24).
//!
//! The project is asked only while the page is drawn, and again when it changes. The deletion is the command
//! `session.project.delete_off_timeline`, so an agent does the same; the button asks once and says what is lost.

use core::time::Duration;
use egui::{Context, Ui};
use sw_api::sw_session_api::{ChangeKind, FreedOwned, OffFileOwned, OffListId, OffTimelineOwned, Project as _, Session as _};
use sw_panels::{Api, Changes, Failed};
use ve_basics::actions::Action;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_basics::fold_rest;
use ve_basics::trim::bytes_text;
use ve_theme::settings::SettingsUi;
use ve_theme::{ConfirmButton, Tip, Tone, UiExt as _};
use ww_si::units::Entry;
use ww_si::{Count, Millis};

/// The key of the page in the Settings window.
pub(crate) const PAGE: &str = "storage";
/// *File → Storage…*: the page, also from the palette.
pub(crate) const OPEN: &str = "file.storage";
const TITLE: &str = "Storage";
const ABOUT: &str = "What the project in front keeps on the disk beside what its timeline shows";
const HEADING: &str = "Files taken off the timeline";
const WHY_KEPT: &str = "The project keeps the data of an imported file that was removed, so that an undo or a redo can bring it back.";
/// Files listed before the fold.
const FILES_SHOWN: usize = 8;
/// A failed read is tried again after this.
const RETRY: Millis<u32> = Millis::new(1_000);

/// The action that opens the page.
pub(crate) fn action() -> Action {
    Action::new(OPEN, "Storage…")
        .group("File")
        .order(60)
        .icon("hard-drives")
        .help("How much lies in files taken off the timeline, and a button that deletes them for good")
}

/// Whether `what` may change the files off the timeline, or whether they can be deleted now.
fn matters(what: &ChangeKind) -> bool {
    matches!(
        what,
        ChangeKind::Storage | ChangeKind::Tapes | ChangeKind::Capture | ChangeKind::Items { .. } | ChangeKind::Entry(_) | ChangeKind::Jobs
    )
}

/// The page, for one window and the project in front of it.
pub(crate) struct StoragePage {
    api: Api,
    reads: Feed<OffTimelineOwned, Failed, Changes>,
    /// The page was drawn since the last poll: only then the project is asked.
    drawn: bool,
    found: Option<OffTimelineOwned>,
    /// Why the last read failed.
    unread: Option<String>,
    deleting: Option<Promise<FreedOwned, Failed>>,
    /// What the last deletion came to.
    last: Option<Result<String, String>>,
}

impl StoragePage {
    pub(crate) fn new(api: Api) -> Self {
        Self {
            reads: sw_panels::following(api.clone(), matters),
            api,
            drawn: false,
            found: None,
            unread: None,
            deleting: None,
            last: None,
        }
    }

    /// Takes the answers, and asks the project while the page is drawn.
    pub(crate) fn poll(&mut self, ctx: &Context) {
        self.poll_deletion(ctx);
        if !core::mem::take(&mut self.drawn) {
            return;
        }
        let api = &self.api;
        let read = || {
            sw_panels::run(api, Spec::read("session.project.off_timeline"), |caller| async move {
                Ok(caller.session().project().off_timeline(&caller.cx()).await?)
            })
        };
        for found in self.reads.poll(ctx, read).into_iter().flatten() {
            self.found = Some(found);
            self.unread = None;
        }
        if let Some(why) = sw_panels::failed_read(&mut self.reads, ctx, RETRY) {
            self.unread = Some(why);
        }
    }

    fn poll_deletion(&mut self, ctx: &Context) {
        let Some(deleting) = &mut self.deleting else { return };
        if deleting.is_waiting() {
            ctx.request_repaint();
            return;
        }
        let answer = deleting.take();
        self.deleting = None;
        self.last = answer.map(|answer| match answer {
            Ok(freed) => Ok(deleted_text(&freed)),
            Err(error) => Err(format!("Not deleted: {error}")),
        });
        // a refusal may say that the list is another one
        self.reads.read_within(ctx, Duration::ZERO);
    }

    /// Declares the page on the Settings window.
    pub(crate) fn declare(&mut self, s: &mut SettingsUi<'_>) {
        let words = ["disk", "space", "size", "free", "delete", "removed", "undo", "sound"];
        s.category(PAGE, TITLE, ABOUT, |s| {
            s.custom("storage.off_timeline", &words, |ui| self.ui(ui));
        });
    }

    fn ui(&mut self, ui: &mut Ui) {
        if !self.drawn {
            self.drawn = true;
            // the poll of the next frame reads
            ui.ctx().request_repaint();
        }
        ui.strong(HEADING);
        ui.muted_label(WHY_KEPT);
        if let Some(why) = &self.unread {
            ve_theme::props::notice(ui, Tone::Crit, format!("Not known: {why}"));
        }
        let Some(found) = &self.found else {
            if self.unread.is_none() {
                ui.muted_label("Adding up…");
            }
            return;
        };
        let total = match found.count.get() {
            0 => "No files lie there.".to_owned(),
            _ => total_text(found),
        };
        Tip::new("Files taken off the timeline")
            .text("The bytes their data takes in the project")
            .show(ui.label(total));
        listed(ui, found);
        let why_off = match (&self.deleting, &found.refused) {
            (Some(_), _) => Some("the files are being deleted".to_owned()),
            (None, Some(why)) => Some(why.as_str().to_owned()),
            (None, None) => None,
        };
        let asked = ui.horizontal_wrapped(|ui| {
            // a question about one list goes when the list changes
            ConfirmButton::new(
                (PAGE, found.list),
                "Delete them for good…",
                "Takes the data of these files out of the project; it asks first",
            )
            .question(format!(
                "Delete {} for good? Their undo is lost: no undo or redo brings them back. The project is saved first.",
                files_text(found.count)
            ))
            .confirm("Delete for good", "Saves the project, then writes its file again without them")
            .disabled_because(why_off.clone())
            .show(ui)
        });
        if let Some(why) = why_off {
            ui.muted_label(format!("Off now: {why}."));
        }
        sw_panels::outcome(ui, self.last.as_ref());
        let list = found.list;
        if asked.inner.confirmed {
            self.delete(list);
        }
    }

    /// Sends the deletion of the files of the list `seen`.
    fn delete(&mut self, seen: OffListId) {
        self.last = None;
        self.deleting = Some(sw_panels::run(
            &self.api,
            Spec::command("session.project.delete_off_timeline"),
            move |caller| async move { Ok(caller.session().project().delete_off_timeline(&caller.cx(), seen).await?) },
        ));
    }
}

/// The files of `found`, the largest first; those past [FILES_SHOWN] under a fold.
fn listed(ui: &mut Ui, found: &OffTimelineOwned) {
    let (first, rest) = found.files.split_at(found.files.len().min(FILES_SHOWN));
    for file in first {
        row(ui, file);
    }
    if rest.is_empty() {
        return;
    }
    let bytes = rest.iter().fold(0_u64, |all, file| all.saturating_add(file.bytes.get()));
    let header = format!("{} smaller files, {}", rest.len(), bytes_text(bytes));
    let (header, _) = fold_rest(ui, "storage.rest", header, |ui| {
        for file in rest {
            row(ui, file);
        }
        let unnamed = usize::try_from(found.count.get()).unwrap_or(usize::MAX).saturating_sub(found.files.len());
        if unnamed > 0 {
            ui.muted_label(format!("The list ends here: {unnamed} still smaller files are not named, and are deleted too."));
        }
    });
    Tip::new("Smaller files").text("A click shows or hides their names").show(header);
}

/// The line of `file`: its size, its name, and whether an undo brings it back.
fn row(ui: &mut Ui, file: &OffFileOwned) {
    ui.horizontal_wrapped(|ui| {
        Tip::new("Size")
            .text("The bytes the file takes in the project")
            .show(ui.label(bytes_text(file.bytes.get())));
        let name = file
            .name
            .as_ref()
            .map_or_else(|| "a file without a name".to_owned(), |name| sw_panels::shown(name.as_str()));
        Tip::new("File")
            .text("The file it was imported from; that file itself stays where it is")
            .show(ui.label(name));
        let (back, about) = if file.comes_back {
            ("undo can bring it back", "It left the timeline by a step that Undo or Redo still holds")
        } else {
            ("dropped with its tape", "Its tape was removed, so no undo brings it back")
        };
        Tip::new("Undo").text(about).show(ui.muted_label(back));
    });
}

/// What a deletion came to. The file written again may take as much as the files deleted did.
fn deleted_text(freed: &FreedOwned) -> String {
    let files = files_text(freed.files);
    let came_to = match freed.bytes.get() {
        0 => format!("Deleted {files}: the project did not get smaller."),
        bytes => format!("Deleted {files}: the project is {} smaller.", bytes_text(bytes)),
    };
    match &freed.untidied {
        None => came_to,
        Some(why) => format!("{came_to} The project could not be tidied after that: {}. Save it again.", why.as_str()),
    }
}

/// How many files `found` names, what they take, and what deleting them frees at least where that is known.
fn total_text(found: &OffTimelineOwned) -> String {
    let files = files_text(found.count);
    let take = bytes_text(found.bytes.get());
    match found.frees_min {
        Some(min) => format!("{files}, {take}. Deleting them frees at least {}.", bytes_text(min.get())),
        None => format!("{files}, {take}."),
    }
}

fn files_text(count: Count<Entry, u32>) -> String {
    if count.get() == 1 {
        "1 file".to_owned()
    } else {
        format!("{} files", count.get())
    }
}

#[cfg(test)]
mod tests {
    use super::{Count, FreedOwned, deleted_text};
    use ww_api::prelude::MaxLen;

    #[test]
    fn what_failed_after_the_deletion_is_no_failure_of_it() {
        let freed = |bytes, why: Option<&str>| FreedOwned {
            files: Count::new(2),
            bytes: Count::new(bytes),
            untidied: why.map(|why| MaxLen::new(why.to_owned()).expect("short")),
        };
        assert_eq!(deleted_text(&freed(0, None)), "Deleted 2 files: the project did not get smaller.");
        assert_eq!(
            deleted_text(&freed(3 << 20, Some("the disk is full"))),
            "Deleted 2 files: the project is 3.0 MiB smaller. The project could not be tidied after that: the disk is full. Save it again."
        );
    }
}
