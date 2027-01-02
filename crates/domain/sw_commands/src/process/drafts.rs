//! What became of the reports that were filled in: who asked for each, and no more than that of what the person did.

use std::collections::VecDeque;
use sw_actors::Arrived;
use sw_report_api::{DraftId, DraftOutcome};

/// Most drafts remembered; the oldest that is not open goes first.
pub(crate) const DRAFTS_MAX: usize = 32;

/// A report filled in by `owner`, and by nobody who gets its connection later.
struct Draft {
    id: DraftId,
    owner: Arrived,
    outcome: DraftOutcome,
}

/// The drafts, oldest first.
#[derive(Default)]
pub(crate) struct Drafts {
    known: VecDeque<Draft>,
    /// The number given last.
    given: u32,
}

impl Drafts {
    /// The draft of `owner` that is before the person, or a new one; whether it is new.
    pub(crate) fn open(&mut self, owner: Arrived) -> (DraftId, bool) {
        let open = |draft: &&Draft| draft.owner == owner && draft.outcome == DraftOutcome::Open;
        if let Some(draft) = self.known.iter().rev().find(open) {
            return (draft.id, false);
        }
        if self.known.len() >= DRAFTS_MAX {
            let gone = self.known.iter().position(|draft| draft.outcome != DraftOutcome::Open).unwrap_or(0);
            self.known.remove(gone);
        }
        self.given = self.given.saturating_add(1);
        let id = DraftId(self.given);
        self.known.push_back(Draft { id, owner, outcome: DraftOutcome::Open });
        (id, true)
    }

    /// Forgets the draft `id`, which the window did not take.
    pub(crate) fn forget(&mut self, id: DraftId) {
        self.known.retain(|draft| draft.id != id);
    }

    /// Keeps what became of the draft `id`. One that was sent or saved stays so when its window closes.
    pub(crate) fn became(&mut self, id: DraftId, outcome: DraftOutcome) {
        if let Some(draft) = self.known.iter_mut().find(|draft| draft.id == id)
            && (draft.outcome == DraftOutcome::Open || outcome != DraftOutcome::Closed)
        {
            draft.outcome = outcome;
        }
    }

    /// What became of the draft `id`, for its owner alone.
    pub(crate) fn outcome(&self, id: DraftId, owner: Arrived) -> Option<DraftOutcome> {
        self.known.iter().find(|draft| draft.id == id && draft.owner == owner).map(|draft| draft.outcome)
    }
}
