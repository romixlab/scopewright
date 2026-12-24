//! What the person typed, as the session keeps it.

use super::ScriptView;
use sw_commands::ScriptDraft;
use sw_script_api::ScriptTextOwned;

impl ScriptView {
    /// The script as the app had it when the text in the editor was made from it.
    pub(crate) fn kept(&self) -> &ScriptTextOwned {
        &self.kept
    }

    /// Shows `draft`: typed in another tile of the script or before this one was opened, or saved with the project.
    pub(crate) fn typed(&mut self, draft: &ScriptDraft) {
        let read = core::mem::replace(&mut self.kept, draft.base.clone());
        self.changed = None;
        self.text.clone_from(&draft.text);
        // what another writer left since the person began to type, also before this tile was opened
        let newer = self.theirs.take().unwrap_or(read);
        if newer.info.revision <= draft.base.info.revision {
            return;
        }
        if draft.is_unsaved() {
            self.theirs = Some(newer);
        } else {
            // the typed text went into a script of its own, so this one shows what the other writer left
            self.show(newer, draft.text.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::tests::kept;

    #[test]
    fn a_typed_text_comes_back_with_its_base() {
        let mut view = ScriptView::new(kept(1, "a"));
        view.typed(&ScriptDraft { base: kept(1, "a"), text: "ab".to_owned() });
        assert_eq!((view.text(), view.is_edited()), ("ab", true));
        view.take(kept(2, "c"));
        assert!(view.theirs().is_some(), "the other writer's text waits beside it");
        view.typed(&ScriptDraft { base: kept(1, "a"), text: "abd".to_owned() });
        assert!(view.theirs().is_some(), "typing on keeps it there");
        view.typed(&ScriptDraft { base: kept(1, "a"), text: "a".to_owned() });
        assert_eq!((view.text(), view.is_edited()), ("c", false), "the typed text got a script of its own");
    }

    #[test]
    fn a_tile_opened_after_another_writer_shows_both_texts() {
        let mut view = ScriptView::new(kept(2, "c"));
        view.typed(&ScriptDraft { base: kept(1, "a"), text: "ab".to_owned() });
        assert_eq!((view.text(), view.is_edited()), ("ab", true));
        assert_eq!(view.theirs().map(|theirs| theirs.text.as_str()), Some("c"), "it is not lost");
    }

    #[test]
    fn a_save_with_the_project_leaves_no_edit() {
        let mut view = ScriptView::new(kept(1, "a"));
        view.text_mut().push('b');
        view.typed(&ScriptDraft { base: kept(2, "ab"), text: "ab".to_owned() });
        assert!(!view.is_edited() && view.theirs().is_none());
    }
}
