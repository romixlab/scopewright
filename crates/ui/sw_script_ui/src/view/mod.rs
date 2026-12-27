//! What the script tile shows and asks, apart from how it is drawn.

mod back;
mod changed;
mod faults;
mod hidden;
mod hold;
mod typed;

pub(crate) use back::Back;
use changed::Changed;
pub(crate) use faults::Fault;
pub(crate) use hidden::written_out;

use hold::Hold;
use std::collections::VecDeque;
use sw_agent::TileId;
use sw_script_api::{
    CallListId, CheckReportOwned, FindingOwned, LeftOnOwned, OutputLineOwned, SCRIPT_TEXT_MAX, ScriptId, ScriptInfoOwned, ScriptRevision,
    ScriptRunEventOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptTextOwned, ScriptUse,
};
use ww_si::Index;
use ww_si::units::Line;

/// Most lines the tile keeps of a run; `scripts.output` has those before.
pub(crate) const LINES_MAX: usize = 10_000;

/// What the person asks of a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ScriptAsk {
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
        /// The list of its commands the person saw.
        seen: Option<CallListId>,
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
    /// Let the outputs of a run go on should the app die.
    LeaveUnguarded {
        /// The run.
        run: ScriptRunId,
    },
    /// Switch off what a run left on, or put its value back.
    TakeBack(Back),
    /// Take what a run switched on at `path` off the list: the person wants it on.
    LeaveOn {
        /// The command or the property.
        path: String,
    },
    /// Give the script another name.
    Rename {
        /// The new one.
        name: String,
    },
    /// Take the script out of the project.
    Remove,
    /// Put a fault, its line and its message at the prompt of the agent.
    AskAgent {
        /// The fault.
        fault: Fault,
        /// Its line in the text shown, which may not be saved; `None` when it has no place there.
        line: Option<String>,
        /// The tile the agent runs in.
        agent: TileId,
    },
}

/// A script as its tile shows it.
#[derive(Debug)]
pub(crate) struct ScriptView {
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
    /// What a start page may not do of the text it was found in, while the tile shows the script as one.
    as_start: Option<(String, Vec<FindingOwned>)>,
    run: Option<ScriptRunOwned>,
    /// The person held the run in a call, which the app does not tell yet.
    hold: Option<Hold>,
    /// What the run printed, by the number of the line; a line may be missing until [ScriptView::caught_up].
    lines: VecDeque<OutputLineOwned>,
    /// What the script's runs left on, until it is off or the person leaves it on.
    left: Vec<LeftOnOwned>,
}

impl ScriptView {
    /// A view of the script `kept`.
    pub(crate) fn new(kept: ScriptTextOwned) -> Self {
        Self {
            script: kept.info.script,
            text: kept.text.to_string(),
            kept,
            changed: None,
            theirs: None,
            report: None,
            as_start: None,
            run: None,
            hold: None,
            lines: VecDeque::new(),
            left: Vec::new(),
        }
    }

    /// The script shown.
    pub(crate) fn script(&self) -> ScriptId {
        self.script
    }

    /// What the app says of the script: its name and its use.
    pub(crate) fn info(&self) -> &ScriptInfoOwned {
        &self.kept.info
    }

    /// Takes a new name, that the script no longer waits for the person's yes, or that it was brought in, from the list of
    /// scripts.
    pub(crate) fn told(&mut self, info: &ScriptInfoOwned) {
        self.kept.info.name = info.name.clone();
        self.kept.info.waits = info.waits;
        self.kept.info.is_old = info.is_old;
    }

    /// The newest revision the view was told of.
    pub(crate) fn newest(&self) -> ScriptRevision {
        self.theirs.as_ref().map_or(self.kept.info.revision, |theirs| theirs.info.revision)
    }

    /// The text in the editor.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// The text for the editor to change; [ScriptView::accept] follows a change.
    pub(crate) fn text_mut(&mut self) -> &mut String {
        &mut self.text
    }

    /// Whether the editor holds changes the app does not have.
    pub(crate) fn is_edited(&self) -> bool {
        self.text != self.kept.text.as_str()
    }

    /// Whether the text is longer than a script may be.
    fn is_too_long(&self) -> bool {
        self.text.len() > SCRIPT_TEXT_MAX
    }

    /// The check of the text shown; `None` while the text is edited or not checked yet.
    pub(crate) fn report(&self) -> Option<&CheckReportOwned> {
        self.report
            .as_ref()
            .filter(|report| report.revision == self.kept.info.revision && !self.is_edited())
    }

    /// The run shown.
    pub(crate) fn run(&self) -> Option<&ScriptRunOwned> {
        self.run.as_ref()
    }

    /// The run shown, while it goes on.
    pub(crate) fn running(&self) -> Option<&ScriptRunOwned> {
        self.run.as_ref().filter(|run| run.ended.is_none())
    }

    /// The run, when it runs or ran the very text shown, so that its places are places of this text.
    fn run_of_text(&self) -> Option<&ScriptRunOwned> {
        self.run.as_ref().filter(|run| run.revision == self.kept.info.revision && !self.is_edited())
    }

    /// The line the run is at, from 1; `None` when it ended or runs another text than the one shown.
    pub(crate) fn running_line(&self) -> Option<u32> {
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

    /// The lines the run printed, the last `LINES_MAX` of them.
    pub(crate) fn lines(&self) -> impl ExactSizeIterator<Item = &OutputLineOwned> {
        self.lines.iter()
    }

    /// What another writer changed and the person did not yet accept.
    pub(crate) fn changed(&self) -> Option<&Changed> {
        self.changed.as_ref()
    }

    /// The script as another writer left it while the person edited it.
    pub(crate) fn theirs(&self) -> Option<&ScriptTextOwned> {
        self.theirs.as_ref()
    }

    /// Takes the script as another writer left it, with the lines changed since the person saw it last marked.
    /// A text the person is editing stays in the editor and the other one waits beside it.
    pub(crate) fn take(&mut self, kept: ScriptTextOwned) {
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
    pub(crate) fn saved(&mut self, revision: ScriptRevision, text: &str) {
        // a text the app took is no longer than a script may be
        if let Ok(text) = ww_api::prelude::MaxLen::new(text.to_owned()) {
            self.kept.text = text;
            self.kept.info.revision = revision;
            self.changed = None;
        }
    }

    /// The person accepted what another writer changed, or edited it: it is no longer marked.
    pub(crate) fn accept(&mut self) {
        self.changed = None;
    }

    /// Puts the text before the other writer's change back in the editor, where it waits to be saved.
    pub(crate) fn undo(&mut self) {
        if let Some(changed) = self.changed.take() {
            self.text = changed.before;
        }
    }

    /// Keeps the person's text where another writer changed the script: a save now replaces the other text.
    pub(crate) fn keep_mine(&mut self) {
        if let Some(theirs) = self.theirs.take() {
            self.kept = theirs;
        }
    }

    /// Shows the other writer's text; [ScriptView::undo] brings the person's back.
    pub(crate) fn take_theirs(&mut self) {
        if let Some(theirs) = self.theirs.take() {
            let mine = std::mem::take(&mut self.text);
            self.show(theirs, mine);
        }
    }

    /// Takes the answer of `scripts.check`.
    pub(crate) fn checked(&mut self, report: CheckReportOwned) {
        self.report = Some(report);
    }

    /// Takes what a start page may not do, `found` in a text; `None` when the script is shown as any other.
    pub(crate) fn as_start(&mut self, found: Option<(&str, &[FindingOwned])>) {
        let is_known = match (&self.as_start, found) {
            (Some((of, _)), Some((text, _))) => of == text,
            (None, None) => true,
            _ => false,
        };
        if !is_known {
            self.as_start = found.map(|(text, found)| (text.to_owned(), found.to_vec()));
        }
    }

    /// The report is not that of now: there is none until the next one comes.
    pub(crate) fn unchecked(&mut self) {
        self.report = None;
    }

    /// Takes what `scripts.follow` tells: lines may come before the first state of their run. A run other than the one
    /// shown starts with no lines.
    pub(crate) fn follow(&mut self, event: ScriptRunEventOwned) {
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
    pub(crate) fn restart(&mut self) {
        (self.run, self.hold) = (None, None);
        self.lines.clear();
    }

    /// What the script's runs left on, as a read found it.
    pub(crate) fn left(&self) -> &[LeftOnOwned] {
        &self.left
    }

    /// Takes what the script's runs left on.
    pub(crate) fn left_is(&mut self, left: Vec<LeftOnOwned>) {
        self.left = left;
    }

    /// The ask that keeps the edited text; `None` when nothing changed.
    pub(crate) fn save(&self) -> Option<ScriptAsk> {
        self.is_edited().then(|| ScriptAsk::Save { base: self.kept.info.revision, text: self.text.clone() })
    }

    /// The asks that run the text shown `on` a session, an edited one saved first.
    pub(crate) fn start(&self, on: ScriptRunOn, seen: Option<CallListId>) -> Vec<ScriptAsk> {
        let run = ScriptAsk::Run { revision: self.kept.info.revision, on, seen };
        self.save().into_iter().chain([run]).collect()
    }

    /// Why the text shown cannot be saved now; `None` when it can.
    pub(crate) fn why_no_save(&self) -> Option<&'static str> {
        if self.kept.info.is_old {
            Some(OLD)
        } else if self.theirs.is_some() {
            Some("the script changed elsewhere too: choose a text first")
        } else if self.is_too_long() {
            Some("the text is longer than the 48 KiB a script may be")
        } else {
            (!self.is_edited()).then_some("nothing changed since it was saved")
        }
    }

    /// Why the text shown cannot run `on` a session now; `None` when it can.
    pub(crate) fn why_no_run(&self, on: ScriptRunOn) -> Option<&'static str> {
        if cfg!(target_arch = "wasm32") {
            Some("a browser runs no scripts: open the project in the app")
        } else if self.kept.info.is_old {
            Some(OLD)
        } else if self.running().is_some() {
            Some("it runs already: stop it first")
        } else if self.theirs.is_some() || self.is_too_long() {
            self.why_no_save()
        } else if matches!(on, ScriptRunOn::Session) && self.why_faulty().is_some() {
            // the demo checks the text again: an error here may only say that a device is not plugged in
            self.why_faulty()
        } else {
            // the first run on the session is the yes such a script waits for
            let is_yes = matches!(on, ScriptRunOn::Session) && self.waits_for_yes();
            runs_on_tracks(self.kept.info.used_as).filter(|_| !is_yes)
        }
    }

    /// Why it is not offered as a start page; `None` when it is. `is_shown`: the row for it shows already.
    pub(crate) fn why_no_start(&self, is_shown: bool) -> Option<&'static str> {
        if cfg!(target_arch = "wasm32") {
            Some("a browser runs no scripts: its start page is the shipped one")
        } else if is_shown {
            Some("it is shown as one already")
        } else {
            (self.kept.info.used_as != ScriptUse::Program).then_some("only a program can be a start page")
        }
    }

    /// Whether the first run is the person's yes to a script that came with a project and runs on tracks.
    pub(crate) fn waits_for_yes(&self) -> bool {
        self.kept.info.waits
            && !self.kept.info.is_old
            && matches!(self.kept.info.used_as, ScriptUse::Analysis | ScriptUse::Decoder | ScriptUse::Look)
    }
}

/// Why a script of an older version is only read.
pub(crate) const OLD: &str = "it is from an older version: open the Data page and press Bring them in first";

/// Why nobody runs a script for `used_as` by itself; `None` for a program.
fn runs_on_tracks(used_as: ScriptUse) -> Option<&'static str> {
    match used_as {
        ScriptUse::Analysis => Some("an analysis runs on the tracks it is given: add it to a track"),
        ScriptUse::Decoder => Some("a decoder runs on the tracks it is given: attach it in the Decoders panel"),
        ScriptUse::Look => Some("a look runs on the tracks it shows: choose it in the menu of a lane"),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;

    pub(crate) fn kept(revision: u32, text: &str) -> ScriptTextOwned {
        ScriptTextOwned {
            info: ScriptInfoOwned {
                script: ScriptId(1),
                name: MaxLen::new("sweep".to_owned()).expect("a name"),
                used_as: ScriptUse::Program,
                revision: ScriptRevision(revision),
                changed_by: None,
                waits: false,
                is_old: false,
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
        assert_eq!(view.start(ScriptRunOn::Session, None).len(), 1);
        view.text_mut().push('b');
        assert!(matches!(
            view.start(ScriptRunOn::Demo, None).as_slice(),
            [ScriptAsk::Save { .. }, ScriptAsk::Run { .. }]
        ));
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

    #[test]
    fn a_script_of_an_older_version_is_only_read() {
        let mut old = kept(1, "a");
        (old.info.is_old, old.info.waits, old.info.used_as) = (true, true, ScriptUse::Analysis);
        let mut view = ScriptView::new(old.clone());
        assert_eq!(
            [
                view.why_no_save(),
                view.why_no_run(ScriptRunOn::Session),
                view.why_no_run(ScriptRunOn::Demo)
            ],
            [Some(OLD); 3]
        );
        assert!(!view.waits_for_yes(), "a yes does not run it");
        old.info.is_old = false;
        view.told(&old.info);
        assert_eq!(view.why_no_run(ScriptRunOn::Session), None, "it was brought in, and a yes runs it");
    }
}
