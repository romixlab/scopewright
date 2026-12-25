//! The looks at the file: one at a time, and the newest wins.

use super::FileImportWish;
use super::readers::{Readers, Refusal};
use super::words::clause;
use ww_si::Ppm;

/// The look that runs.
#[derive(Debug, Clone, Copy, Default)]
struct Run {
    is_stopping: bool,
    /// How far it is, where the reader says so.
    done: Option<Ppm<u32>>,
}

/// Which look is due, which runs, and how the last one ended.
#[derive(Debug, Default)]
pub(super) struct Look {
    /// A look with the choices as they are is still to be asked for.
    is_due: bool,
    run: Option<Run>,
    /// The person wants the one that runs stopped.
    is_unwanted: bool,
    /// Why the last one failed; ready to show, without its full stop.
    pub failed: Option<String>,
    /// The setting the last one refused.
    pub refusal: Option<Refusal>,
}

impl Look {
    /// Has the file looked at with the choices as they are; an older look is stopped, and its answer thrown away.
    pub const fn want(&mut self) {
        self.is_due = true;
        self.is_unwanted = false;
    }

    /// Forgets how the last look ended: another reader has other settings and other troubles.
    pub fn forget(&mut self) {
        (self.failed, self.refusal) = (None, None);
    }

    /// Whether what is shown is not what the choices give.
    pub const fn is_busy(&self) -> bool {
        self.is_due || self.run.is_some()
    }

    /// Whether the one that runs is being stopped for the person.
    pub const fn is_stopping(&self) -> bool {
        self.is_unwanted
    }

    pub fn done(&self) -> Option<Ppm<u32>> {
        // one that is stopped for a newer one says nothing about that
        self.run.filter(|_| !self.is_due)?.done
    }

    pub const fn went_on(&mut self, done: Option<Ppm<u32>>) {
        if let Some(run) = &mut self.run {
            run.done = done;
        }
    }

    /// Stops it for the person.
    pub const fn stop(&mut self) {
        self.is_due = false;
        self.is_unwanted = self.run.is_some();
    }

    /// The look that ran has ended. Whether its answer counts: it does not while a newer one is due.
    pub fn ended(&mut self) -> bool {
        self.run = None;
        self.is_unwanted = false;
        if self.is_due {
            return false;
        }
        self.forget();
        true
    }

    /// What to ask the app for: the newest look, once the one before it has ended.
    pub fn next(&mut self, readers: &Readers) -> Option<FileImportWish> {
        if let Some(run) = &mut self.run {
            let has_to_stop = (self.is_due || self.is_unwanted) && !run.is_stopping;
            run.is_stopping |= has_to_stop;
            return has_to_stop.then_some(FileImportWish::StopLook);
        }
        if !core::mem::take(&mut self.is_due) {
            return None;
        }
        match readers.read_as()? {
            Ok(read_as) => {
                self.run = Some(Run::default());
                Some(FileImportWish::Look(read_as))
            }
            Err(why) => {
                self.forget();
                self.failed = Some(clause(&why));
                None
            }
        }
    }
}
