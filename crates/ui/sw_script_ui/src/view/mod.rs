//! What the script tile shows and asks, apart from how it is drawn.

mod back;
mod changed;
mod hidden;
mod hold;

pub use back::Back;
pub use changed::Changed;
pub(crate) use hidden::written_out;

use hold::Hold;
use std::collections::{BTreeSet, VecDeque};
use sw_script_api::{
    CheckReportOwned, OutputLineOwned, SCRIPT_TEXT_MAX, ScriptId, ScriptInfoOwned, ScriptRevision, ScriptRunEventOwned, ScriptRunId,
    ScriptRunOn, ScriptRunOwned, ScriptRunStateOwned, ScriptTextOwned, ScriptUse, Severity, TextPlace,
};
use ww_si::Index;
use ww_si::units::Line;

/// Most lines the tile keeps of a run; `scripts.output` has those before.
pub(crate) const LINES_MAX: usize = 10_000;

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
    /// Switch off what a run left on, or put its value back.
    TakeBack(Back),
    /// Put a fault, its line and its message at the prompt of the agent.
    AskAgent {
        /// The fault.
        fault: Fault,
        /// Its line in the text shown, which may not be saved; `None` when it has no place there.
        line: Option<String>,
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
    /// The person held the run in a call, which the app does not tell yet.
    hold: Option<Hold>,
    /// What the run printed, by the number of the line; a line may be missing until [ScriptView::caught_up].
    lines: VecDeque<OutputLineOwned>,
    /// What was taken back of what the run left on.
    taken_back: BTreeSet<Back>,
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
            hold: None,
            lines: VecDeque::new(),
            taken_back: BTreeSet::new(),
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

    /// The text for the editor to change; [ScriptView::accept] follows a change.
    pub fn text_mut(&mut self) -> &mut String {
        &mut self.text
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
        self.run.as_ref().filter(|run| run.revision == self.kept.info.revision && !self.is_edited())
    }

    /// The line the run is at, from 1; `None` when it ended or runs another text than the one shown.
    #[must_use]
    pub fn running_line(&self) -> Option<u32> {
        let run = self.run_of_text().filter(|run| run.ended.is_none())?;
        run.at.map(|at| at.line)
    }

    /// Whether the person held the run and the app does not tell so yet.
    pub(crate) fn is_held(&self) -> bool {
        self.hold.is_some() && self.running().is_some()
    }

    /// The person held `run`, or let it go on.
    pub(crate) fn held(&mut self, run: ScriptRunId, paused: bool) {
        self.hold = paused.then(|| Hold::new(run));
    }

    /// What is wrong with the text shown: what ended its run first, then what its check found, then the lines with
    /// characters that do not show, also in a text not saved.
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
        failed.into_iter().chain(found).chain(hidden::faults(&self.text)).collect()
    }

    /// The ask about `fault`, with its line of the text shown.
    pub(crate) fn ask_agent(&self, fault: Fault) -> ScriptAsk {
        let index = fault.at.and_then(|at| usize::try_from(at.line).ok()?.checked_sub(1));
        let line = index.and_then(|index| self.text.lines().nth(index)).map(str::to_owned);
        ScriptAsk::AskAgent { fault, line }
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

    /// Takes the script as another writer left it, with the lines changed since the person saw it last marked.
    /// A text the person is editing stays in the editor and the other one waits beside it.
    pub fn take(&mut self, kept: ScriptTextOwned) {
        if kept.info.revision <= self.newest() {
            return;
        }
        if self.is_edited() {
            if self.text == kept.text.as_str() {
                // the person's own save, read before its answer came
                (self.kept, self.theirs, self.changed) = (kept, None, None);
            } else {
                self.theirs = Some(kept);
            }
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

    /// The person accepted what another writer changed, or edited it: it is no longer marked.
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

    /// Takes what `scripts.follow` tells: lines may come before the first state of their run. A run other than the one
    /// shown starts with no lines.
    pub fn follow(&mut self, event: ScriptRunEventOwned) {
        match event {
            ScriptRunEventOwned::Info(run) => self.told_of(run),
            ScriptRunEventOwned::Printed(line) => self.printed(line),
            // what a newer app tells and this build cannot show
            ScriptRunEventOwned::Unknown(_) => {}
        }
    }

    /// Takes the state of `run`. One older than the state shown is passed over: a read and `scripts.follow` tell of the
    /// same run, in no order between the two.
    fn told_of(&mut self, run: ScriptRunOwned) {
        if let Some(shown) = &self.run {
            if shown.run != run.run {
                self.restart();
            } else if (shown.ended.is_some() && run.ended.is_none()) || run.steps.get() < shown.steps.get() {
                return;
            }
        }
        self.hold = self.hold.take().and_then(|hold| hold.after(&run));
        self.run = Some(run);
    }

    /// Takes a line in its place; one that is there already is told again by a run followed anew.
    fn printed(&mut self, line: OutputLineOwned) {
        let at = self.lines.partition_point(|kept| kept.line.get() < line.line.get());
        if self.lines.get(at).is_some_and(|kept| kept.line == line.line) {
            return;
        }
        self.lines.insert(at, line);
        if self.lines.len() > LINES_MAX {
            self.lines.pop_front();
        }
    }

    /// The first line that may be missing: the one after the lines kept without a hole.
    pub(crate) fn missing_from(&self) -> Index<Line, u32> {
        let after = |line: &OutputLineOwned| line.line.get().saturating_add(1);
        let mut pairs = self.lines.iter().zip(self.lines.iter().skip(1));
        let before_hole = pairs.find(|(line, next)| after(line) != next.line.get()).map(|(line, _)| line);
        Index::new(before_hole.or(self.lines.back()).map_or(0, after))
    }

    /// Takes `run` as a read found it, with the `lines` that `scripts.follow` told too fast to be taken.
    pub(crate) fn caught_up(&mut self, run: ScriptRunOwned, lines: Vec<OutputLineOwned>) {
        self.told_of(run);
        let mut all: Vec<OutputLineOwned> = std::mem::take(&mut self.lines).into_iter().chain(lines).collect();
        all.sort_by_key(|line| line.line.get());
        all.dedup_by_key(|line| line.line.get());
        let too_many = all.len().saturating_sub(LINES_MAX);
        self.lines = all.split_off(too_many).into();
    }

    /// Forgets the run and its lines: another run is about to be told.
    pub fn restart(&mut self) {
        (self.run, self.hold) = (None, None);
        self.lines.clear();
        self.taken_back.clear();
    }

    /// `back` was done.
    pub fn took_back(&mut self, back: Back) {
        let is_listed = |run: &ScriptRunOwned| run.left_on.iter().any(|left| Back::of(left).as_ref() == Some(&back));
        if self.run.as_ref().is_some_and(is_listed) {
            self.taken_back.insert(back);
        }
    }

    /// Whether `back` was done after the run.
    #[must_use]
    pub fn is_taken_back(&self, back: &Back) -> bool {
        self.taken_back.contains(back)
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
        } else {
            (!self.is_edited()).then_some("nothing changed since it was saved")
        }
    }

    /// Why the text shown cannot run `on` a session now; `None` when it can.
    #[must_use]
    pub fn why_no_run(&self, on: ScriptRunOn) -> Option<&'static str> {
        if cfg!(target_arch = "wasm32") {
            Some("a browser runs no scripts: open the project in the app")
        } else if self.running().is_some() {
            Some("it runs already: stop it first")
        } else if self.theirs.is_some() || self.is_too_long() {
            self.why_no_save()
        } else if matches!(on, ScriptRunOn::Session) && self.faults_of_check() {
            // the demo checks the text again: an error here may only say that a device is not plugged in
            Some("the script has an error, see its red line")
        } else {
            // the first run on the session is the yes such a script waits for
            let is_yes = matches!(on, ScriptRunOn::Session) && self.waits_for_yes();
            runs_on_tracks(self.kept.info.used_as).filter(|_| !is_yes)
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

/// Why nobody runs a script for `used_as` by itself; `None` for a program.
fn runs_on_tracks(used_as: ScriptUse) -> Option<&'static str> {
    match used_as {
        ScriptUse::Analysis => Some("an analysis runs on the tracks it is given: add it to a track"),
        ScriptUse::Decoder => Some("a decoder runs on the tracks it is given: attach it in the Decoders panel"),
        _ => None,
    }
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
    fn a_save_read_before_its_answer_is_no_change_of_another_writer() {
        let mut view = ScriptView::new(kept(1, "a"));
        view.text_mut().push('b');
        view.take(kept(2, "ab"));
        assert_eq!((view.changed(), view.is_edited()), (None, false));
        // nor does a read from before the save bring the old text back
        view.take(kept(1, "a"));
        assert_eq!(view.text(), "ab");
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
        assert!(lines(&view).is_empty());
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
        view.text_mut().push_str("bc");
        view.saved(ScriptRevision(2), "ab");
        assert_eq!(view.save(), Some(ScriptAsk::Save { base: ScriptRevision(2), text: "abc".to_owned() }));
    }

    #[test]
    fn a_run_of_an_edited_text_saves_it_first() {
        let mut view = ScriptView::new(kept(4, "a"));
        assert_eq!(view.start(ScriptRunOn::Session, false).len(), 1);
        view.text_mut().push('b');
        assert!(matches!(
            view.start(ScriptRunOn::Demo, false).as_slice(),
            [ScriptAsk::Save { .. }, ScriptAsk::Run { .. }]
        ));
    }

    #[test]
    fn a_fault_goes_with_the_text_it_was_found_in() {
        let mut view = ScriptView::new(kept(1, "a"));
        let error = ScriptErrorOwned {
            at: Some(TextPlace { line: 1, column: 1 }),
            message: MaxLen::new("no".to_owned()).expect("short"),
        };
        view.checked(CheckReportOwned {
            revision: ScriptRevision(1),
            findings: MaxLen::new(vec![FindingOwned { severity: Severity::Error, error }]).expect("one"),
            calls: MaxLen::new(Vec::new()).expect("none"),
            more: false,
            seen: true,
        });
        assert_eq!(view.faults().len(), 1);
        assert!(view.why_no_run(ScriptRunOn::Session).is_some());
        assert_eq!(view.why_no_run(ScriptRunOn::Demo), None, "the demo has devices this session may lack");
        view.text_mut().push('b');
        assert_eq!(view.faults(), []);
    }

    #[test]
    fn only_a_script_that_waits_and_is_no_program_is_run_by_a_yes() {
        let mut analysis = kept(1, "a");
        analysis.info.used_as = ScriptUse::Analysis;
        assert!(ScriptView::new(analysis.clone()).why_no_run(ScriptRunOn::Session).is_some());
        analysis.info.waits = true;
        let demo = ScriptView::new(analysis.clone()).why_no_run(ScriptRunOn::Demo);
        assert!(demo.is_some(), "no yes makes it a program");
        let view = ScriptView::new(analysis);
        assert!(view.waits_for_yes());
        assert_eq!(view.why_no_run(ScriptRunOn::Session), None);
    }
}
