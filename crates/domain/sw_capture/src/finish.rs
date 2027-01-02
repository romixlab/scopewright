//! The end of runs whose newest data is in memory only (REC-27).
//!
//! A track under a keep rule holds its newest part in memory, and the close of its run writes that part to the disk. This may
//! take long, so the session ends such a run at once ([Capture::end]) and [Captures::finish] writes it, with no lock of the
//! session held. A disk that refuses the data loses nothing: the run stays here, reads on from memory, and the next finish
//! goes on where this one stopped. Only [Captures::give_up] loses what the disk refused.

use crate::{Capture, CaptureError, Captures, locked};
use eventfull_core::{RunId, TrackId};
use eventfull_store::{CloseAs, LeftInMemory, Refused, StoreError, StoreWriter};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use ww_si::Count;
use ww_si::units::Byte;

/// The ended runs of a store that wait for the disk, shared by all that hold its captures.
#[derive(Clone, Default)]
pub(crate) struct Unfinished(Arc<Shared>);

#[derive(Default)]
struct Shared {
    /// The writers of the runs to finish.
    writers: Mutex<Vec<StoreWriter>>,
    /// The tracks under a keep rule of these runs, also while [Captures::finish] has the writers.
    tracks: Mutex<Vec<(RunId, TrackId)>>,
    /// What these tracks held in memory as the finish began.
    began_with: AtomicU64,
    /// One finish at a time; held while it writes.
    finishing: Mutex<()>,
    /// Whether one writes now.
    is_writing: AtomicBool,
}

/// How much of the ended runs is in memory only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unwritten {
    /// What is in memory only now.
    pub left: Count<Byte, u64>,
    /// What was as its write began.
    pub of: Count<Byte, u64>,
    /// It is being written; else the disk refused it, or nobody asked for it yet.
    pub is_writing: bool,
}

impl Unfinished {
    /// Takes the run of `writer`, whose `tracks` are under a keep rule.
    fn add(&self, writer: StoreWriter, tracks: &[TrackId]) {
        let run = writer.id();
        locked(&self.0.tracks).extend(tracks.iter().map(|track| (run, *track)));
        locked(&self.0.writers).push(writer);
    }

    /// Forgets the run `run`, which is closed.
    fn done(&self, run: RunId) {
        locked(&self.0.tracks).retain(|(of, _)| *of != run);
    }
}

impl Capture {
    /// Ends the run as [Self::close] does, but leaves data that is in memory only to [Captures::finish]: so it never waits for
    /// more than a few writes, and may be called with a lock held.
    ///
    /// # Errors
    ///
    /// As [Self::close].
    pub fn end(self) -> Result<(), CaptureError> {
        let holds_window = self.store.upgrade().is_some_and(|store| {
            let in_memory = |track: &TrackId| store.keep_now((self.id(), *track)).is_some_and(|now| now.in_memory.get() > 0);
            self.ruled.iter().any(in_memory)
        });
        if holds_window {
            self.unfinished.add(self.writer, &self.ruled);
            return Ok(());
        }
        self.close()
    }

    /// Closes the run as `how` says; one whose data the disk refuses waits with the store ([Captures::unwritten]).
    pub(crate) fn close_as(mut self, how: CloseAs<'_>) -> Result<(), CaptureError> {
        match self.writer.close(how) {
            Ok(_) => Ok(()),
            Err(StoreError::CloseWaits(_)) => {
                self.unfinished.add(self.writer, &self.ruled);
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
    }
}

impl Captures {
    /// Closes the ended runs that wait, writing what they hold in memory only. It may take long where there is much:
    /// [Self::unwritten] tells how much is left meanwhile.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] with [StoreError::CloseWaits] when the disk refuses data: nothing is lost, and the next call goes
    /// on. Another one when a run cannot be closed.
    pub fn finish(&self) -> Result<(), CaptureError> {
        let _one = locked(&self.unfinished.0.finishing);
        self.finish_by(|writer| writer.close(CloseAs::Closed).map(drop))
    }

    /// Closes the ended runs that `which` names and gives up what the disk refuses of them, after one more try. Tells how much
    /// was lost: holes now that say why.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when a run cannot be closed all the same.
    pub fn give_up(&self, which: impl Fn(RunId) -> bool) -> Result<Count<Byte, u64>, CaptureError> {
        let _one = locked(&self.unfinished.0.finishing);
        let mut lost = 0_u64;
        let done = self.finish_by(|writer| {
            if !which(writer.id()) {
                return writer.close(CloseAs::Closed).map(drop);
            }
            let closed = writer.close_losing_unwritten(CloseAs::Closed)?;
            lost = lost.saturating_add(bytes_of(&closed.lost));
            Ok(())
        });
        done.map(|()| Count::new(lost))
    }

    /// Ends each waiting run by `close`, the others also where one fails; what the disk refused is told before another failure.
    fn finish_by(&self, mut close: impl FnMut(&mut StoreWriter) -> Result<(), StoreError>) -> Result<(), CaptureError> {
        let shared = &self.unfinished.0;
        shared.began_with.store(self.in_memory_only(), Ordering::Release);
        shared.is_writing.store(true, Ordering::Release);
        let writers = core::mem::take(&mut *locked(&shared.writers));
        let (mut left, mut waits, mut failed) = (Vec::new(), None, None);
        for mut writer in writers {
            let error = close(&mut writer).err();
            if error.is_some() && self.store.is_written(writer.id()) {
                left.push(writer);
            } else {
                self.unfinished.done(writer.id());
            }
            match error {
                Some(error @ StoreError::CloseWaits(_)) => waits = waits.or(Some(error)),
                Some(error) => failed = failed.or(Some(error)),
                None => {}
            }
        }
        locked(&shared.writers).append(&mut left);
        shared.is_writing.store(false, Ordering::Release);
        // all runs that wait, not the first alone
        let waits = waits.map(|first| self.store.close_waits().map_or(first, StoreError::from));
        waits.or(failed).map_or(Ok(()), |error| Err(error.into()))
    }

    /// Bytes that the ended runs hold in memory only.
    fn in_memory_only(&self) -> u64 {
        let tracks = locked(&self.unfinished.0.tracks).clone();
        let held = tracks.into_iter().filter_map(|at| self.store.keep_now(at));
        held.fold(0, |all, now| all.saturating_add(now.in_memory.get()))
    }

    /// The ended runs that wait for [Self::finish].
    pub fn unfinished_runs(&self) -> BTreeSet<RunId> {
        locked(&self.unfinished.0.tracks).iter().map(|(run, _)| *run).collect()
    }

    /// What ended runs hold in memory only; `None` where there is no such run.
    pub fn unwritten(&self) -> Option<Unwritten> {
        let shared = &self.unfinished.0;
        if locked(&shared.tracks).is_empty() {
            return None;
        }
        let left = self.in_memory_only();
        let is_writing = shared.is_writing.load(Ordering::Acquire);
        let of = if is_writing {
            shared.began_with.load(Ordering::Acquire).max(left)
        } else {
            left
        };
        Some(Unwritten { left: Count::new(left), of: Count::new(of), is_writing })
    }

    /// Closes the store: its runs end, and its project file opens to write again, also while others hold these captures.
    /// They read what the file held; every write is refused ([CaptureError::closed]). The unsaved runs are lost, unless
    /// another store took them before ([Store::take_unsaved](eventfull_store::Store::take_unsaved)).
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when a run's end or the file's last piece cannot be written. The store may be open still
    /// ([Self::is_open]): so it is where the disk refuses what is in memory only ([CaptureError::waits]), and nothing is lost.
    pub fn close(&self) -> Result<(), CaptureError> {
        self.finish()?;
        self.store.close()?;
        Ok(())
    }

    /// Whether the store takes writes: [Self::close] did not close it. One open to read takes none.
    pub fn is_open(&self) -> bool {
        !matches!(self.store.project().flush(), Err(StoreError::Refused(Refused::ProjectClosed)))
    }
}

impl CaptureError {
    /// What is in memory only, where a close failed as the disk refuses it: the store is open and loses nothing.
    pub fn waits(&self) -> Option<Count<Byte, u64>> {
        match self {
            Self::Store(StoreError::CloseWaits(waits)) => Some(Count::new(waits.bytes().get())),
            _ => None,
        }
    }
}

fn bytes_of(lost: &[LeftInMemory]) -> u64 {
    lost.iter().fold(0, |all, left| all.saturating_add(left.bytes.get()))
}
