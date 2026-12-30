//! What a program may add to the session: its runs, and the bytes in them, counted before each write.

use crate::analysis::added::{RUN_BYTES, held};
use crate::analysis::whole;
use crate::work::{Host, locked};
use std::sync::{Arc, Mutex};
use sw_api_types::RunId;
use sw_capture::Captures;
use sw_session::AddedBy;
use ww_si::Count;
use ww_si::units::Byte;

/// How much is counted at once, so that not each item asks the session.
const PIECE: Count<Byte, u64> = Count::new(1 << 18);

/// The room of one job's program.
///
/// All it writes counts among what scripts and agents add to the session, whoever began the job: nobody of the app wrote
/// the program.
pub(super) struct Room<H> {
    host: Arc<H>,
    taken: Mutex<Taken>,
}

/// What a program took.
#[derive(Default)]
struct Taken {
    /// Counted in the session and not in a run yet.
    counted: u64,
    /// The part of it the program wrote.
    used: u64,
    /// The runs it began, the broken ones included.
    runs: Vec<RunId>,
    /// Why the session took no more.
    full: Option<String>,
}

impl<H: Host> Room<H> {
    /// The room of a program that wrote nothing yet.
    pub(super) fn of(host: Arc<H>) -> Self {
        Self { host, taken: Mutex::default() }
    }

    /// Notes that the program began run `run`.
    pub(super) fn begun(&self, run: RunId) {
        locked(&self.taken).runs.push(run);
    }

    /// Takes `bytes` more: whether the session has room for them. After a no there is none any more.
    pub(super) fn take(&self, bytes: Count<Byte, u64>) -> bool {
        let need = {
            let mut taken = locked(&self.taken);
            if taken.full.is_some() {
                return false;
            }
            taken.used = taken.used.saturating_add(bytes.get());
            taken.used.saturating_sub(taken.counted)
        };
        if need == 0 {
            return true;
        }
        // where a whole piece does not fit, what is needed may
        let piece = need.max(PIECE.get());
        let counted = self.count(piece).map(|()| piece).or_else(|_| self.count(need).map(|()| need));
        let mut taken = locked(&self.taken);
        match counted {
            Ok(more) => taken.counted = taken.counted.saturating_add(more),
            Err(full) => taken.full = Some(full),
        }
        taken.full.is_none()
    }

    /// Counts `more` bytes in the session.
    fn count(&self, more: u64) -> Result<(), String> {
        let max = self.host.added_max();
        let counted = self.host.tapes().count_added((AddedBy::Analyses, max), Count::new(more));
        counted.map_err(|full| format!("the program sent more than the session takes: {full}"))
    }

    /// Why the session took no more; `None` where it had room for all.
    pub(super) fn full(&self) -> Option<String> {
        locked(&self.taken).full.clone()
    }

    /// Notes what the result `run` of `captures` takes, from what was counted for the program.
    pub(super) fn keep(&self, captures: &Captures, run: RunId) {
        let mut taken = locked(&self.taken);
        let counted = taken.counted;
        // the store packs what came, so it takes less than was counted
        let bytes = held(captures, run).map_or(counted, |held| held.get().saturating_add(RUN_BYTES.get()).min(counted));
        taken.counted = counted.saturating_sub(bytes);
        taken.used = taken.used.min(taken.counted);
        drop(taken);
        self.host.tapes().note_run(run, Count::new(bytes));
    }

    /// Ends the program's room: drops the runs it began but `kept`, and gives back what no result takes.
    pub(super) fn end(&self, captures: &Captures, kept: Option<RunId>) {
        let taken = core::mem::take(&mut *locked(&self.taken));
        for run in taken.runs.into_iter().filter(|run| Some(*run) != kept) {
            whole::drop_run(&*self.host, captures, run);
        }
        self.host.tapes().uncount_added(AddedBy::Analyses, Count::new(taken.counted));
    }
}
