//! Several files kept as they are, one after the other: an import is a job, and a session runs only so many at once.

use super::{name_of, not_taken, on_disk};
use crate::data_import::show;
use eframe::egui::Context;
use std::collections::VecDeque;
use std::path::PathBuf;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_data_api::NewImportOwned;
use sw_data_ui::kept_as_it_is;
use sw_imports::{Imports, Picked, Running};
use sw_session_ui::Notice;
use ve_theme::Tone;

/// Files on their way into one project.
pub(super) struct Keeping {
    session: SessionId,
    imports: Imports,
    files: VecDeque<PathBuf>,
    now: Option<(String, Step)>,
    ended: Ended,
}

/// How far the file that is being kept is.
enum Step {
    Opening(Running<Picked>, Box<NewImportOwned>),
    Taking(Running<Vec<String>>),
}

/// What became of the files.
#[derive(Default)]
pub(super) struct Ended {
    session: Option<SessionId>,
    /// The paths of those that were kept.
    kept: Vec<String>,
    /// Why the others were not, a sentence each.
    refused: Vec<String>,
}

impl Keeping {
    pub(super) fn new(session: SessionId, imports: Imports, files: Vec<PathBuf>) -> Self {
        Self {
            session,
            imports,
            files: files.into(),
            now: None,
            ended: Ended { session: Some(session), ..Ended::default() },
        }
    }

    pub(super) const fn session(&self) -> SessionId {
        self.session
    }

    /// Goes on as far as it can without waiting; what became of the files once all are over. One whose project `is_open` no
    /// more ends at once.
    pub(super) fn poll(&mut self, is_open: bool) -> Option<Ended> {
        if !is_open {
            let left = self.now.take().map(|(name, _step)| name);
            let left = left.into_iter().chain(self.files.drain(..).map(|file| name_of(&file)));
            self.ended.refused.extend(left.map(|name| not_taken(&name, "its project was closed meanwhile")));
        }
        while let Some((name, step)) = self.now.take().or_else(|| self.next()) {
            match step.went() {
                Went::On(step) => {
                    self.now = Some((name, step));
                    return None;
                }
                Went::Kept(paths) => self.ended.kept.extend(paths),
                Went::Refused(why) => self.ended.refused.push(not_taken(&name, &why)),
            }
        }
        Some(std::mem::take(&mut self.ended))
    }

    /// Begins with the next file whose name a project may have; those before it are refused.
    fn next(&mut self) -> Option<(String, Step)> {
        while let Some(file) = self.files.pop_front() {
            let name = name_of(&file);
            let own = file.file_name().and_then(|name| name.to_str()).ok_or_else(|| "its name is no UTF-8".to_owned());
            match own.and_then(kept_as_it_is) {
                Ok(new) => {
                    let opening = self.imports.pick_to_keep(on_disk(file));
                    return Some((name, Step::Opening(opening, Box::new(new))));
                }
                Err(why) => self.ended.refused.push(not_taken(&name, &why)),
            }
        }
        None
    }
}

/// What became of a step.
enum Went {
    On(Step),
    Kept(Vec<String>),
    Refused(String),
}

impl Step {
    /// Goes on with it, without waiting.
    fn went(self) -> Went {
        match self {
            Self::Opening(mut opening, new) => match opening.poll() {
                None => Went::On(Self::Opening(opening, new)),
                Some(Ok(picked)) => match picked.keep(&new) {
                    Ok(taking) => Went::On(Self::Taking(taking)),
                    Err(error) => Went::Refused(error.to_string()),
                },
                Some(Err(error)) => Went::Refused(error.to_string()),
            },
            Self::Taking(mut taking) => match taking.poll() {
                None => Went::On(Self::Taking(taking)),
                Some(Ok(paths)) => Went::Kept(paths),
                Some(Err(error)) => Went::Refused(error.to_string()),
            },
        }
    }
}

impl Ended {
    /// Tells what became of the files, and has the Data page pick the first that was kept.
    pub(super) fn told(self, ctx: &Context) -> Vec<Notice> {
        if let Some(session) = self.session {
            show(ctx, session, &self.kept);
        }
        let kept = match self.kept.as_slice() {
            [] => None,
            [one] => Some(format!("Took {} in", sw_panels::shown(one))),
            kept => Some(format!("Took {} files in, under files/", kept.len())),
        };
        let kept = kept.map(|text| Notice::new(Tone::Good, text));
        kept.into_iter().chain(self.refused.into_iter().map(|why| Notice::new(Tone::Warn, why))).collect()
    }
}
