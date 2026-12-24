//! The person's yes to the commands of a script (SCR-1).

use sw_script_api::{CallListId, ScriptRevision, ScriptRunOn};

/// The list of a script's commands, shown before a run that waits for the person's yes.
pub(crate) struct Card {
    pub(crate) on: ScriptRunOn,
    /// The revision that is to run.
    pub(crate) revision: ScriptRevision,
    /// The list as it was first shown: the yes counts for this one alone.
    pub(crate) list: Option<CallListId>,
}

impl Card {
    /// The list a yes given now counts for, with `list` on the screen.
    pub(crate) fn yes_for(&mut self, list: CallListId) -> CallListId {
        *self.list.get_or_insert(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
