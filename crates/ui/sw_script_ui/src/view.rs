//! What the script tile shows and asks, apart from how it is drawn.

use std::collections::{BTreeSet, VecDeque};
use sw_script_api::{
    CheckReportOwned, OutputLineOwned, SCRIPT_TEXT_MAX, ScriptId, ScriptInfoOwned, ScriptRevision, ScriptRunEventOwned, ScriptRunId,
    ScriptRunOn, ScriptRunOwned, ScriptRunStateOwned, ScriptTextOwned, ScriptUse, Severity, TextPlace,
};

/// Most lines the tile keeps of a run; `scripts.output` has those before.
pub(crate) const LINES_MAX: usize = 10_000;

/// Most pairs of lines compared to find what another writer changed. Above it every line between the first and the last
/// change counts as changed.
const COMPARED_MAX: usize = 1_000_000;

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
    /// Run this revision, or the one a [ScriptAsk::Save] sent with it makes.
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
    /// Switch off what a run left on.
    SwitchOff {
        /// The path of the command that does.
        off: String,
    },
    /// Put a fault, its line and its message at the prompt of the agent.
    AskAgent {
        /// The fault.
        fault: Fault,
    },
}

/// Something wrong with the text shown: a finding of its check, or what ended its run.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Fault {
    /// Where; `None` when it has no place in the text.
    pub at: Option<TextPlace>,
    /// What is wrong.
    pub message: String,
    /// The script cannot run, or ended; else it is a warning.
    pub is_error: bool,
}

/// What another writer changed in the text shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// The text before.
    before: String,
    /// The lines of the text shown that were not in it, from 1.
    pub lines: BTreeSet<u32>,
    /// How many of its lines are gone.
    pub removed: usize,
}

/// A script as its tile shows it.
#[derive(Debug)]
pub struct ScriptView {
    script: ScriptId,
    /// The script as the app had it when the text in the editor was made from it.
    kept: ScriptTextOwned,
    /// The text in the editor.
    text: String,
    /// What another writer changed, until the person edits, accepts or undoes it.
    changed: Option<Changed>,
    /// The script as another writer left it while the person edited it.
    theirs: Option<ScriptTextOwned>,
    report: Option<CheckReportOwned>,
    run: Option<ScriptRunOwned>,
    lines: VecDeque<OutputLineOwned>,
    /// The commands that switched off what the run left on.
    switched_off: BTreeSet<String>,
}

impl ScriptView {
    /// A view of the script `kept`.
    #[must_use]
    pub fn new(kept: ScriptTextOwned) -> Self {
        Self {
            script: kept.info.script,
            text: kept.text.to_string(),
            kept,
            changed: None,
            theirs: None,
            report: None,
            run: None,
            lines: VecDeque::new(),
            switched_off: BTreeSet::new(),
        }
    }

    /// The script shown.
    #[must_use]
    pub fn script(&self) -> ScriptId {
        self.script
    }

    /// What the app says of the script: its name and its use.
    #[must_use]
    pub fn info(&self) -> &ScriptInfoOwned {
        &self.kept.info
    }

    /// Takes a new name, or that the script no longer waits for the person's yes, from the list of scripts.
    pub fn told(&mut self, info: &ScriptInfoOwned) {
        self.kept.info.name = info.name.clone();
        self.kept.info.waits = info.waits;
    }

    /// The newest revision the view was told of.
    #[must_use]
    pub fn newest(&self) -> ScriptRevision {
        self.theirs.as_ref().map_or(self.kept.info.revision, |theirs| theirs.info.revision)
    }

    /// The text in the editor.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text for the editor to change; [ScriptView::typed] follows a change.
    pub fn text_mut(&mut self) -> &mut String {
        &mut self.text
    }

    /// The person changed the text: what another writer changed is no longer marked.
    pub fn typed(&mut self) {
        self.changed = None;
    }

    /// Whether the editor holds changes the app does not have.
    #[must_use]
    pub fn is_edited(&self) -> bool {
        self.text != self.kept.text.as_str()
    }

    /// Whether the text is longer than a script may be.
    #[must_use]
    pub fn is_too_long(&self) -> bool {
        self.text.len() > SCRIPT_TEXT_MAX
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

    /// The run shown, while it goes on.
    #[must_use]
    pub fn running(&self) -> Option<&ScriptRunOwned> {
        self.run.as_ref().filter(|run| run.ended.is_none())
    }

    /// The run, when it runs or ran the very text shown, so that its places are places of this text.
    fn run_of_text(&self) -> Option<&ScriptRunOwned> {
        self.run
            .as_ref()
            .filter(|run| run.revision == self.kept.info.revision && !self.is_edited())
    }

    /// The line the run is at, from 1; `None` when it ended or runs another text than the one shown.
    #[must_use]
    pub fn running_line(&self) -> Option<u32> {
        let run = self.run_of_text().filter(|run| run.ended.is_none())?;
        run.at.map(|at| at.line)
    }

    /// What is wrong with the text shown: what ended its run first, then what its check found.
    #[must_use]
    pub fn faults(&self) -> Vec<Fault> {
        let failed = self.run_of_text().and_then(|run| match &run.state {
            ScriptRunStateOwned::Failed { error } => Some(Fault { at: error.at, message: error.message.to_string(), is_error: true }),
            _ => None,
        });
        let found = self.report().into_iter().flat_map(|report| report.findings.iter());
        let found = found.map(|finding| Fault {
            at: finding.error.at,
            message: finding.error.message.to_string(),
            is_error: matches!(finding.severity, Severity::Error),
        });
        failed.into_iter().chain(found).collect()
    }

    /// The lines the run printed, the last `LINES_MAX` of them.
    pub fn lines(&self) -> impl ExactSizeIterator<Item = &OutputLineOwned> {
        self.lines.iter()
    }

    /// The line `index` of those kept, the oldest first.
    pub(crate) fn line(&self, index: usize) -> Option<&OutputLineOwned> {
        self.lines.get(index)
    }

    /// What another writer changed and the person did not yet accept.
    #[must_use]
    pub fn changed(&self) -> Option<&Changed> {
        self.changed.as_ref()
    }

    /// The script as another writer left it while the person edited it.
    #[must_use]
    pub fn theirs(&self) -> Option<&ScriptTextOwned> {
        self.theirs.as_ref()
    }

    /// Takes the script as another writer left it. The lines that writer changed are marked, over several such edits
    /// from the text the person saw last. A text the person is editing stays in the editor and the other one waits
    /// beside it.
    pub fn take(&mut self, kept: ScriptTextOwned) {
        if kept.info.revision <= self.newest() {
            return;
        }
        if self.is_edited() && self.text != kept.text.as_str() {
            self.theirs = Some(kept);
            return;
        }
        let before = self.changed.take().map_or_else(|| self.text.clone(), |changed| changed.before);
        self.show(kept, before);
    }

    /// Shows `kept` in the editor, its lines that are not in `before` marked.
    fn show(&mut self, kept: ScriptTextOwned, before: String) {
        self.text = kept.text.to_string();
        self.theirs = None;
        self.changed = Changed::between(before, &self.text);
        self.kept = kept;
    }

    /// The app kept `text`, which this tile sent, as `revision`.
    pub fn saved(&mut self, revision: ScriptRevision, text: &str) {
        // a text the app took is no longer than a script may be
        if let Ok(text) = ww_api::prelude::MaxLen::new(text.to_owned()) {
            self.kept.text = text;
            self.kept.info.revision = revision;
            self.changed = None;
        }
    }

    /// The person is fine with what another writer changed.
    pub fn accept(&mut self) {
        self.changed = None;
    }

    /// Puts the text before the other writer's change back in the editor, where it waits to be saved.
    pub fn undo(&mut self) {
        if let Some(changed) = self.changed.take() {
            self.text = changed.before;
        }
    }

    /// Keeps the person's text where another writer changed the script: a save now replaces the other text.
    pub fn keep_mine(&mut self) {
        if let Some(theirs) = self.theirs.take() {
            self.kept = theirs;
        }
    }

    /// Shows the other writer's text; [ScriptView::undo] brings the person's back.
    pub fn take_theirs(&mut self) {
        if let Some(theirs) = self.theirs.take() {
            let mine = std::mem::take(&mut self.text);
            self.show(theirs, mine);
        }
    }

    /// Takes the answer of `scripts.check`.
    pub fn checked(&mut self, report: CheckReportOwned) {
        self.report = Some(report);
    }

    /// The revision last checked.
    #[must_use]
    pub fn checked_revision(&self) -> Option<ScriptRevision> {
        self.report.as_ref().map(|report| report.revision)
    }

    /// Takes what `scripts.follow` tells. A run other than the one shown starts with no lines.
    pub fn follow(&mut self, event: ScriptRunEventOwned) {
        match event {
            ScriptRunEventOwned::Info(run) => {
                if self.run.as_ref().is_none_or(|shown| shown.run != run.run) {
                    self.restart();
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

    /// Forgets the run and its lines: `scripts.follow` is about to tell them from the start.
    pub fn restart(&mut self) {
        self.run = None;
        self.lines.clear();
        self.switched_off.clear();
    }

    /// The command at `off` was called.
    pub fn switched(&mut self, off: &str) {
        let is_listed = |run: &ScriptRunOwned| run.left_on.iter().any(|left| left.off.as_ref().is_some_and(|path| path.as_str() == off));
        if self.run.as_ref().is_some_and(is_listed) {
            self.switched_off.insert(off.to_owned());
        }
    }

    /// Whether the command at `off` was called after the run.
    #[must_use]
    pub fn is_switched_off(&self, off: &str) -> bool {
        self.switched_off.contains(off)
    }

    /// The ask that keeps the edited text; `None` when nothing changed.
    #[must_use]
    pub fn save(&self) -> Option<ScriptAsk> {
        self.is_edited().then(|| ScriptAsk::Save { base: self.kept.info.revision, text: self.text.clone() })
    }

    /// The asks that run the text shown `on` a session, an edited one saved first.
    #[must_use]
    pub fn start(&self, on: ScriptRunOn, seen: bool) -> Vec<ScriptAsk> {
        let run = ScriptAsk::Run { revision: self.kept.info.revision, on, seen };
        self.save().into_iter().chain([run]).collect()
    }

    /// Why the text shown cannot be saved now; `None` when it can.
    #[must_use]
    pub fn why_no_save(&self) -> Option<&'static str> {
        if self.theirs.is_some() {
            Some("the script changed elsewhere too: choose a text first")
        } else if self.is_too_long() {
            Some("the text is longer than the 48 KiB a script may be")
        } else if !self.is_edited() {
            Some("nothing changed since it was saved")
        } else {
            None
        }
    }

    /// Why the text shown cannot run `on` a session now; `None` when it can.
    #[must_use]
    pub fn why_no_run(&self, on: ScriptRunOn) -> Option<&'static str> {
        let is_session = matches!(on, ScriptRunOn::Session);
        if cfg!(target_arch = "wasm32") {
            Some("a browser runs no scripts: open the project in the app")
        } else if self.running().is_some() {
            Some("it runs already: stop it first")
        } else if self.theirs.is_some() || self.is_too_long() {
            self.why_no_save()
        } else if self.faults_of_check() {
            Some("the script has an error, see its red line")
        } else if is_session && !self.kept.info.waits {
            match self.kept.info.used_as {
                ScriptUse::Analysis => Some("an analysis runs on the tracks it is given: add it to a track"),
                ScriptUse::Decoder => Some("a decoder runs on the tracks it is given: attach it in the Decoders panel"),
                _ => None,
            }
        } else {
            None
        }
    }

    fn faults_of_check(&self) -> bool {
        self.report()
            .is_some_and(|report| report.findings.iter().any(|finding| matches!(finding.severity, Severity::Error)))
    }

    /// Whether the first run is the person's yes to a script that came with a project and runs on tracks.
    #[must_use]
    pub fn waits_for_yes(&self) -> bool {
        self.kept.info.waits && matches!(self.kept.info.used_as, ScriptUse::Analysis | ScriptUse::Decoder)
    }
}

impl Changed {
    /// What differs in `after` from `before`; `None` when nothing does.
    fn between(before: String, after: &str) -> Option<Self> {
        if before == after {
            return None;
        }
        let (old, new): (Vec<&str>, Vec<&str>) = (before.lines().collect(), after.lines().collect());
        let head = old.iter().zip(&new).take_while(|(old, new)| old == new).count();
        let (old, new) = (&old[head..], &new[head..]);
        let tail = old.iter().rev().zip(new.iter().rev()).take_while(|(old, new)| old == new).count();
        let (old, new) = (&old[..old.len() - tail], &new[..new.len() - tail]);
        let same = common(old, new);
        let lines = same.iter().enumerate().filter(|(_, is_same)| !**is_same);
        let lines: BTreeSet<u32> = lines.filter_map(|(at, _)| u32::try_from(head + at + 1).ok()).collect();
        let removed = old.len() - same.iter().filter(|is_same| **is_same).count();
        Some(Self { before, lines, removed })
    }
}

/// For each line of `new`, whether it is one of the longest run of lines `old` and `new` have in the same order.
fn common(old: &[&str], new: &[&str]) -> Vec<bool> {
    let mut same = vec![false; new.len()];
    if old.len().saturating_mul(new.len()) > COMPARED_MAX {
        return same;
    }
    // longest[o][n]: how many lines `old[o..]` and `new[n..]` have in common
    let width = new.len() + 1;
    let mut longest = vec![0_u32; width * (old.len() + 1)];
    for o in (0..old.len()).rev() {
        for n in (0..new.len()).rev() {
            longest[o * width + n] = if old[o] == new[n] {
                longest[(o + 1) * width + n + 1] + 1
            } else {
                longest[(o + 1) * width + n].max(longest[o * width + n + 1])
            };
        }
    }
    let (mut o, mut n) = (0, 0);
    while o < old.len() && n < new.len() {
        if old[o] == new[n] {
            same[n] = true;
            (o, n) = (o + 1, n + 1);
        } else if longest[(o + 1) * width + n] >= longest[o * width + n + 1] {
            o += 1;
        } else {
            n += 1;
        }
    }
    same
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_script_api::{FindingOwned, ScriptErrorOwned};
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

    fn lines(view: &ScriptView) -> Vec<u32> {
        view.changed().map(|changed| changed.lines.iter().copied().collect()).unwrap_or_default()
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
        assert_eq!(view.theirs().map(|theirs| theirs.text.as_str()), Some("b"));
        assert!(view.why_no_save().is_some());
    }

    #[test]
    fn the_lines_of_another_writer_are_marked_over_several_edits() {
        let mut view = ScriptView::new(kept(1, "a\nb\nc\nd"));
        view.take(kept(2, "a\nB\nc\nd"));
        assert_eq!(lines(&view), [2]);
        view.take(kept(3, "a\nB\nc\nd\ne"));
        assert_eq!(lines(&view), [2, 5]);
        assert_eq!(view.changed().map(|changed| changed.removed), Some(1));
        view.accept();
        assert_eq!(lines(&view), []);
        assert!(!view.is_edited());
    }

    #[test]
    fn undo_brings_the_text_before_back_as_an_edit() {
        let mut view = ScriptView::new(kept(1, "a\nb"));
        view.take(kept(2, "a"));
        view.undo();
        assert_eq!(view.save(), Some(ScriptAsk::Save { base: ScriptRevision(2), text: "a\nb".to_owned() }));
    }

    #[test]
    fn neither_choice_in_a_conflict_loses_a_text() {
        let conflict = || {
            let mut view = ScriptView::new(kept(1, "a"));
            view.text_mut().push('!');
            view.take(kept(2, "b"));
            view
        };
        let mut view = conflict();
        view.keep_mine();
        assert_eq!(view.save(), Some(ScriptAsk::Save { base: ScriptRevision(2), text: "a!".to_owned() }));
        let mut view = conflict();
        view.take_theirs();
        assert_eq!(view.text(), "b");
        view.undo();
        assert_eq!(view.text(), "a!");
    }

    #[test]
    fn typing_after_a_save_was_sent_stays_an_edit() {
        let mut view = ScriptView::new(kept(1, "a"));
        view.text_mut().push('b');
        view.text_mut().push('c');
        view.saved(ScriptRevision(2), "ab");
        assert_eq!(view.save(), Some(ScriptAsk::Save { base: ScriptRevision(2), text: "abc".to_owned() }));
    }

    #[test]
    fn a_read_from_before_a_save_changes_nothing() {
        let mut view = ScriptView::new(kept(1, "a"));
        view.text_mut().push('b');
        view.saved(ScriptRevision(2), "ab");
        view.take(kept(1, "a"));
        assert_eq!(view.text(), "ab");
    }

    #[test]
    fn a_run_of_an_edited_text_saves_it_first() {
        let mut view = ScriptView::new(kept(4, "a"));
        assert_eq!(view.start(ScriptRunOn::Session, false).len(), 1);
        view.text_mut().push('b');
        assert!(matches!(view.start(ScriptRunOn::Demo, false).as_slice(), [ScriptAsk::Save { .. }, ScriptAsk::Run { .. }]));
    }

    #[test]
    fn a_fault_goes_with_the_text_it_was_found_in() {
        let mut view = ScriptView::new(kept(1, "a"));
        let error = ScriptErrorOwned { at: Some(TextPlace { line: 1, column: 1 }), message: MaxLen::new("no".to_owned()).expect("short") };
        view.checked(CheckReportOwned {
            revision: ScriptRevision(1),
            findings: MaxLen::new(vec![FindingOwned { severity: Severity::Error, error }]).expect("one"),
            calls: MaxLen::new(Vec::new()).expect("none"),
            more: false,
            seen: true,
        });
        assert_eq!(view.faults().len(), 1);
        assert!(view.why_no_run(ScriptRunOn::Session).is_some());
        view.text_mut().push('b');
        assert_eq!(view.faults(), []);
    }

    #[test]
    fn only_a_script_that_waits_and_is_no_program_is_run_by_a_yes() {
        let mut analysis = kept(1, "a");
        analysis.info.used_as = ScriptUse::Analysis;
        assert!(ScriptView::new(analysis.clone()).why_no_run(ScriptRunOn::Session).is_some());
        analysis.info.waits = true;
        let view = ScriptView::new(analysis);
        assert!(view.waits_for_yes());
        assert_eq!(view.why_no_run(ScriptRunOn::Session), None);
    }

    #[test]
    fn a_rewrite_too_large_to_compare_is_marked_whole() {
        let old: Vec<String> = (0..1_100).map(|n| format!("a{n}")).collect();
        let new: Vec<String> = (0..1_100).map(|n| format!("b{n}")).collect();
        let changed = Changed::between(old.join("\n"), &new.join("\n")).expect("a change");
        assert_eq!((changed.lines.len(), changed.removed), (1_100, 1_100));
    }
}
