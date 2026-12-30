//! What the person pressed, carried out: the files of reports, written and read on the session's pool, the page of a new
//! issue, and the start of a private send. Nothing here is called but for a click in the window or a command of the person.

use eframe::egui;
use egui::{Context, OpenUrl};
use futures_channel::oneshot::Sender;
use im_promise::Promise;
use std::path::PathBuf;
use sw_api::sw_report_api::{DraftId, DraftOutcome, ReportError};
use sw_commands::ReportAnswer;
use sw_session_ui::Notice;
use ve_report_ui::{Off, Outside, Request, Ways};
use ve_theme::Tone;
use vhrd_report::Report;

use super::desk::Answered;
use super::own::Own;
use super::{Reports, Shown, With};

/// The public repository of the app, whose issues anyone reads.
const REPOSITORY: &str = "romixlab/scopewright";

/// Most files written and read at a time.
const WORKS_MAX: usize = 4;

/// The name of the work on the session's pool.
#[cfg(not(target_arch = "wasm32"))]
const TASK: &str = "sw-report";

/// The command that waits for an answer; none for a click.
pub(super) type Heard = Option<Sender<Answered>>;

/// A file on its way, with the command that waits for it.
pub(super) struct Work {
    doing: Doing,
    heard: Heard,
}

/// A report on its way out.
pub(super) struct Leaving {
    /// Its number here.
    serial: u64,
    /// Its number as an agent's draft.
    pub(super) id: Option<DraftId>,
    /// What it said when the person pressed the button.
    pub(super) said: Report,
}

enum Doing {
    #[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a browser page saves no report yet"))]
    /// A report is written; `None` when the person closed the dialog.
    Save {
        saved: Promise<Option<PathBuf>, String>,
        /// The report as it leaves.
        of: Box<Leaving>,
        /// The page of the new issue, opened once the file is there.
        issue: Option<String>,
    },
    /// A saved report of this name is read.
    Read(Promise<Report, String>, String),
}

impl Reports {
    /// The ways out there are now.
    pub(super) fn ways(&self, with: &With<'_>) -> Ways {
        let because = |why: &str| Off::Because(why.to_owned());
        if cfg!(target_arch = "wasm32") {
            let why = "a browser page saves no report yet. Use the app on a PC";
            return Ways {
                issue: Err(because(why)),
                private: Err(Off::Browser),
                file: Err(because(why)),
            };
        }
        #[cfg(target_arch = "wasm32")]
        let private = Err(Off::Browser);
        #[cfg(not(target_arch = "wasm32"))]
        let private = self.private.to.as_ref().map(|_| ()).ok_or(Off::NoInbox);
        Ways {
            issue: match self.folder {
                Some(_) => Ok(REPOSITORY.to_owned()),
                None => Err(because("this run has no data folder to keep the file in. Save it as a file")),
            },
            private,
            file: match with.picker {
                Some(_) => Ok(()),
                None => Err(because("this build has no dialog that asks for a file")),
            },
        }
    }

    /// Does what the window asks. `to` is the path a command gave, and `heard` waits for the answer.
    pub(super) fn carry_out(&mut self, request: Request, (to, heard): (Option<PathBuf>, Heard), with: &With<'_>) {
        let Some(Shown::Own(own)) = &mut self.shown else { return };
        if let Request::Picture(wanted) = &request {
            own.draw(wanted);
            return;
        }
        let of = Box::new(Leaving { serial: own.serial, id: own.id, said: own.draft.report() });
        #[cfg(target_arch = "wasm32")]
        let _ = (to, with, of);
        let refused = match (request, self.works.len() < WORKS_MAX) {
            #[cfg(target_arch = "wasm32")]
            (Request::Send(_), _) => ReportError::NoInbox,
            #[cfg(not(target_arch = "wasm32"))]
            (Request::Send(report), _) => {
                let Err((refused, heard)) = self.private.send(own, report, (of, heard)) else {
                    return;
                };
                let _unheard = heard.map(|heard| heard.send(Err(refused)));
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            (Request::Save(report), true) => {
                let saved = write(report, (to, None), with);
                let doing = Doing::Save { saved, of, issue: None };
                return self.works.push(Work { doing, heard });
            }
            #[cfg(not(target_arch = "wasm32"))]
            (Request::Issue { report, address }, true) => {
                let saved = write(report, (None, self.folder.as_ref().map(|folder| folder.path.clone())), with);
                let doing = Doing::Save { saved, of, issue: Some(address) };
                return self.works.push(Work { doing, heard });
            }
            (Request::Picture(_) | Request::Save(_) | Request::Issue { .. }, _) => ReportError::Busy,
        };
        own.draft.not_saved(refused.to_string());
        let _unheard = heard.map(|heard| heard.send(Err(refused)));
    }

    /// Reads the saved report `path`, to show it.
    ///
    /// # Errors
    ///
    /// `heard` again, when as many files are on their way as can be.
    pub(super) fn read(&mut self, path: PathBuf, heard: Heard, with: &With<'_>) -> Result<(), Heard> {
        if self.works.len() >= WORKS_MAX {
            return Err(heard);
        }
        let name = path.file_name().map_or_else(String::new, |name| sw_panels::shown_name(&name.to_string_lossy()));
        self.works.push(Work { doing: Doing::Read(read(path, with), name), heard });
        Ok(())
    }

    /// Takes the files that are written and read.
    pub(super) fn finish_works(&mut self, ctx: &Context, with: &With<'_>, notices: &mut Vec<Notice>) {
        for Work { doing, heard } in std::mem::take(&mut self.works) {
            let answer = match doing {
                Doing::Read(mut read, name) => match read.take() {
                    None => {
                        self.works.push(Work { doing: Doing::Read(read, name), heard });
                        continue;
                    }
                    Some(read) => self.was_read(read.map_err(|failed| failed.to_string()), name, notices),
                },
                Doing::Save { mut saved, of, issue } => match saved.take() {
                    None => {
                        let doing = Doing::Save { saved, of, issue };
                        self.works.push(Work { doing, heard });
                        continue;
                    }
                    Some(saved) => self.was_saved(ctx, saved.map_err(|failed| failed.to_string()), (of, issue), (with, &mut *notices)),
                },
            };
            let _unheard = heard.map(|heard| heard.send(answer));
        }
    }

    /// Shows the report `read` from the file `name`, unless the person has one open to write.
    fn was_read(&mut self, read: Result<Report, String>, name: String, notices: &mut Vec<Notice>) -> Answered {
        let report = match read {
            Ok(report) => report,
            Err(why) => {
                notices.push(Notice::new(Tone::Crit, format!("{name} did not open as a report: {why}")));
                return Err(ReportError::NotAReport);
            }
        };
        if let Some(Shown::Own(_)) = self.shown {
            notices.push(Notice::new(Tone::Warn, format!("Close the report you write first, then open {name}")));
            return Err(ReportError::Busy);
        }
        self.shown = Some(Shown::Saved(Outside::new(report), name));
        self.is_quiet = false;
        self.is_raised = true;
        Ok(ReportAnswer::Done)
    }

    /// Follows a report that was `saved` or was not; for an issue, shows its file and opens the page.
    fn was_saved(
        &mut self,
        ctx: &Context,
        saved: Result<Option<PathBuf>, String>,
        (of, issue): (Box<Leaving>, Option<String>),
        (with, notices): (&With<'_>, &mut Vec<Notice>),
    ) -> Answered {
        let Leaving { serial, id, said } = *of;
        let own = self.known(serial);
        let path = match saved {
            Ok(Some(path)) => path,
            // the person closed the dialog
            Ok(None) => return Ok(ReportAnswer::Done),
            Err(why) => {
                say(own, notices, (Tone::Crit, format!("The report was not saved: {why}")), |own| {
                    own.draft.not_saved(why.as_str())
                });
                return Err(ReportError::NotWritten);
            }
        };
        let shown = path.display().to_string();
        say(own, notices, (Tone::Good, format!("Saved the report as {shown}")), |own| {
            own.draft.saved(shown.as_str())
        });
        let outcome = match issue {
            None => DraftOutcome::Saved,
            Some(address) => {
                if let Some(folder) = &self.folder
                    && let Err(why) = (folder.show)(&folder.path)
                {
                    notices.push(Notice::new(Tone::Warn, format!("The folder of the report did not open: {why}")));
                }
                ctx.open_url(OpenUrl::new_tab(address));
                DraftOutcome::Sent
            }
        };
        Self::became(self.known(serial), said, (id, outcome), with);
        Ok(ReportAnswer::Done)
    }
}

/// Tells in the window of `own`, or among `notices` once it is closed.
fn say(own: Option<&mut Own>, notices: &mut Vec<Notice>, (tone, text): (Tone, String), there: impl FnOnce(&mut Own)) {
    match own {
        Some(own) => there(own),
        None => notices.push(Notice::new(tone, text)),
    }
}

/// Writes `report` to the new file `to`, under its own name in `folder`, or where the person says; the path it has.
#[cfg(not(target_arch = "wasm32"))]
fn write(
    report: vhrd_report::Packed,
    (to, folder): (Option<PathBuf>, Option<PathBuf>),
    with: &With<'_>,
) -> Promise<Option<PathBuf>, String> {
    let (commands, picker) = (with.commands.clone(), with.picker.clone());
    Promise::spawn(with.calls, "report.save", async move {
        let is_new = to.is_some();
        let path = match (to, &folder, picker) {
            (Some(path), _, _) => Some(path),
            (None, Some(folder), _) => Some(folder.join(report.file_name())),
            (None, None, Some(picker)) => picker.save_report(PathBuf::from(report.file_name())).await?,
            (None, None, None) => return Err("this build has no dialog that asks for a file".to_owned()),
        };
        let Some(path) = path else { return Ok(None) };
        let write = move || put(&report, path, (is_new, folder)).map(Some);
        commands.blocking(TASK, write).await.map_err(|error| error.to_string())?
    })
}

/// Writes `report` to `path`, which must not be there when it `is_new`, its `folder` made first; the path again.
#[cfg(not(target_arch = "wasm32"))]
fn put(report: &vhrd_report::Packed, path: PathBuf, (is_new, folder): (bool, Option<PathBuf>)) -> Result<PathBuf, String> {
    if is_new && path.exists() {
        return Err("there is a file of that name already".to_owned());
    }
    if let Some(folder) = &folder {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    report.save(&path).map_err(|error| error.to_string())?;
    Ok(path)
}

/// Reads the report `path`.
#[cfg(not(target_arch = "wasm32"))]
fn read(path: PathBuf, with: &With<'_>) -> Promise<Report, String> {
    let commands = with.commands.clone();
    Promise::spawn(with.calls, "report.open", async move {
        let read = commands.blocking(TASK, move || vhrd_report::read_file(&path)).await;
        read.map_err(|error| error.to_string())?.map_err(|error| error.to_string())
    })
}

#[cfg(target_arch = "wasm32")]
fn read(_path: PathBuf, with: &With<'_>) -> Promise<Report, String> {
    Promise::spawn(with.calls, "report.open", async { Err("a browser page opens no report yet".to_owned()) })
}

#[cfg(test)]
mod tests {
    use super::REPOSITORY;

    #[test]
    fn issues_go_to_the_apps_own_repository() {
        assert_eq!(env!("CARGO_PKG_REPOSITORY"), format!("https://github.com/{REPOSITORY}"));
    }
}
