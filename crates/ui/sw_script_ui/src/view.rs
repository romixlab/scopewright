//! What the script tile shows and asks, apart from how it is drawn.

use std::collections::VecDeque;
use sw_script_api::{
    CheckReportOwned, OutputLineOwned, ScriptId, ScriptRevision, ScriptRunEventOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned,
    ScriptTextOwned,
};

/// Most lines the tile keeps of a run; `scripts.output` has those before.
const LINES_MAX: usize = 10_000;

/// What the person asks of a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptAsk {
    /// Keep the edited text, made from the revision `base`.
    Save {
        /// The revision the person edited.
        base: ScriptRevision,
        /// The whole text.
        text: String,
    },
    /// Run this revision.
    Run {
        /// The revision shown.
        revision: ScriptRevision,
        /// The session's devices or the demo.
        on: ScriptRunOn,
        /// The person saw the list of its commands.
        seen: bool,
    },
    /// Hold a run before its next step, or let it go on.
    Pause {
        /// The run.
        run: ScriptRunId,
        /// Held or going on.
        paused: bool,
    },
    /// End a run.
    Stop {
        /// The run.
        run: ScriptRunId,
    },
}

/// A script as its tile shows it.
#[derive(Debug)]
pub struct ScriptView {
    script: ScriptId,
    /// The script as the app has it.
    kept: ScriptTextOwned,
    /// The text in the editor.
    text: String,
    report: Option<CheckReportOwned>,
    run: Option<ScriptRunOwned>,
    lines: VecDeque<OutputLineOwned>,
}

impl ScriptView {
    /// A view of the script `kept`.
    #[must_use]
    pub fn new(kept: ScriptTextOwned) -> Self {
        Self {
            script: kept.info.script,
            text: kept.text.to_string(),
            kept,
            report: None,
            run: None,
            lines: VecDeque::new(),
        }
    }

    /// The script shown.
    #[must_use]
    pub fn script(&self) -> ScriptId {
        self.script
    }

    /// The text in the editor.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text for the editor to change.
    pub fn text_mut(&mut self) -> &mut String {
        &mut self.text
    }

    /// Whether the editor holds changes the app does not have.
    #[must_use]
    pub fn is_edited(&self) -> bool {
        self.text != self.kept.text.as_str()
    }

    /// The check of the text shown; `None` while the text is edited or not checked yet.
    #[must_use]
    pub fn report(&self) -> Option<&CheckReportOwned> {
        self.report
            .as_ref()
            .filter(|report| report.revision == self.kept.info.revision && !self.is_edited())
    }

    /// The run shown.
    #[must_use]
    pub fn run(&self) -> Option<&ScriptRunOwned> {
        self.run.as_ref()
    }

    /// The lines the run printed, the last [LINES_MAX] of them.
    pub fn lines(&self) -> impl ExactSizeIterator<Item = &OutputLineOwned> {
        self.lines.iter()
    }

    /// Takes the script as another writer left it. A text the person is editing stays in the editor, still made from
    /// the revision before, so saving it is refused with `Changed` instead of losing the other edit.
    pub fn take(&mut self, kept: ScriptTextOwned) {
        if !self.is_edited() {
            self.text = kept.text.to_string();
            self.kept = kept;
        }
    }

    /// Takes the answer of `scripts.check`.
    pub fn checked(&mut self, report: CheckReportOwned) {
        self.report = Some(report);
    }

    /// Takes what `scripts.follow` tells. A run other than the one shown starts with no lines.
    pub fn follow(&mut self, event: ScriptRunEventOwned) {
        match event {
            ScriptRunEventOwned::Info(run) => {
                if self.run.as_ref().is_none_or(|shown| shown.run != run.run) {
                    self.lines.clear();
                }
                self.run = Some(run);
            }
            ScriptRunEventOwned::Printed(line) => {
                if self.lines.len() >= LINES_MAX {
                    self.lines.pop_front();
                }
                self.lines.push_back(line);
            }
            // what a newer app tells and this build cannot show
            ScriptRunEventOwned::Unknown(_) => {}
        }
    }

    /// The ask that keeps the edited text; `None` when nothing changed.
    #[must_use]
    pub fn save(&self) -> Option<ScriptAsk> {
        self.is_edited().then(|| ScriptAsk::Save { base: self.kept.info.revision, text: self.text.clone() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_script_api::{ScriptInfoOwned, ScriptUse};
    use ww_api::prelude::MaxLen;

    fn kept(revision: u32, text: &str) -> ScriptTextOwned {
        ScriptTextOwned {
            info: ScriptInfoOwned {
                script: ScriptId(1),
                name: MaxLen::new("sweep".to_owned()).expect("a name"),
                used_as: ScriptUse::Program,
                revision: ScriptRevision(revision),
                changed_by: None,
                waits: false,
            },
            text: MaxLen::new(text.to_owned()).expect("a text"),
        }
    }

    #[test]
    fn an_edit_of_another_writer_is_shown() {
        let mut view = ScriptView::new(kept(1, "a"));
        view.take(kept(2, "b"));
        assert_eq!(view.text(), "b");
        assert_eq!(view.save(), None);
    }

    #[test]
    fn an_edit_under_way_keeps_its_base() {
        let mut view = ScriptView::new(kept(1, "a"));
        view.text_mut().push('!');
        view.take(kept(2, "b"));
        assert_eq!(view.save(), Some(ScriptAsk::Save { base: ScriptRevision(1), text: "a!".to_owned() }));
    }
}
