//! The person's yes to the commands of a script (SCR-1).

use crate::view::ScriptView;
use sw_script_api::{CallListId, ScriptRevision, ScriptRunOn};

/// The list of a script's commands, shown before a run that waits for the person's yes.
pub(crate) struct Card {
    pub(crate) on: ScriptRunOn,
    /// The revision that is to run.
    pub(crate) revision: ScriptRevision,
    /// The list as it was first shown: the yes counts for this one alone.
    list: Option<CallListId>,
}

impl Card {
    /// The card for the run of `revision` that was refused because the person had not seen its list. The list `view`
    /// holds may be the refused one, so the card waits for the next read.
    pub(crate) fn refused(view: &mut ScriptView, on: ScriptRunOn, revision: ScriptRevision) -> Self {
        view.unchecked();
        Self { on, revision, list: None }
    }

    /// The list a yes given now counts for, with `list` on the screen.
    pub(crate) fn yes_for(&mut self, list: CallListId) -> CallListId {
        *self.list.get_or_insert(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_script_api::CheckReportOwned;

    #[test]
    fn a_yes_counts_for_the_list_first_shown() {
        let mut card = Card {
            on: ScriptRunOn::Session,
            revision: ScriptRevision(1),
            list: None,
        };
        assert_eq!(card.yes_for(CallListId(7)), CallListId(7));
        assert_eq!(card.yes_for(CallListId(8)), CallListId(7), "the list grew under the person's hand");
    }

    #[test]
    fn after_a_refusal_the_next_yes_counts_for_the_list_of_now() {
        let mut view = ScriptView::new(crate::view::tests::kept(1, "a"));
        let report = crate::ask::tests::report(Vec::new());
        let (old, now) = (report.list, CallListId(8));
        view.checked(report.clone());
        let mut card = Card::refused(&mut view, ScriptRunOn::Session, ScriptRevision(1));
        // a frame drawn before the next read
        let early = view.report().map(|report| card.yes_for(report.list));
        assert_eq!(early, None, "the refused list {old:?} is not offered again");
        view.checked(CheckReportOwned { list: now, ..report });
        assert_eq!(view.report().map(|report| card.yes_for(report.list)), Some(now));
    }
}
