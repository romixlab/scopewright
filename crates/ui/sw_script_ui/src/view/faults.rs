//! What is wrong with the text shown, also while the person edits it: what was found stays at its line until that line
//! changes, so the first key typed does not take away what the person is about to mend.

use super::{ScriptAsk, ScriptView, hidden};
use sw_agent::TileId;
use sw_script_api::{FindingOwned, ScriptRunStateOwned, Severity, TextPlace};

/// What a message ends with that was found before the last edits.
const BEFORE_EDITS: &str = " (in the text last saved)";

/// Something wrong with the text shown: a finding of its check, or what ended its run.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Fault {
    /// Where; `None` when it has no place in the text.
    pub(crate) at: Option<TextPlace>,
    /// What is wrong.
    pub(crate) message: String,
    /// The script cannot run, or ended; else it is a warning.
    pub(crate) is_error: bool,
}

impl Fault {
    fn of(finding: &FindingOwned) -> Self {
        Self {
            at: finding.error.at,
            message: finding.error.message.to_string(),
            is_error: matches!(finding.severity, Severity::Error),
        }
    }
}

/// Which lines of a text are still in the one made from it: those before and those after what was edited.
struct Lines {
    /// How many at the start are the same.
    head: usize,
    /// How many at the end are the same.
    tail: usize,
    before: usize,
    now: usize,
}

impl Lines {
    fn between(before: &str, now: &str) -> Self {
        let head = before.lines().zip(now.lines()).take_while(|(a, b)| a == b).count();
        let (before_count, now_count) = (before.lines().count(), now.lines().count());
        let room = before_count.min(now_count) - head;
        let tail = before.lines().rev().zip(now.lines().rev()).take(room).take_while(|(a, b)| a == b).count();
        Self { head, tail, before: before_count, now: now_count }
    }

    /// Where `at` of the text before is now; `None` when its line was edited.
    fn moved(&self, at: TextPlace) -> Option<TextPlace> {
        let index = usize::try_from(at.line).ok()?.checked_sub(1)?;
        if index < self.head {
            return Some(at);
        }
        let to_end = self.before.checked_sub(index).filter(|to_end| *to_end <= self.tail)?;
        let line = u32::try_from(self.now - to_end + 1).ok()?;
        Some(TextPlace { line, ..at })
    }
}

impl ScriptView {
    /// What is wrong with the text shown: what ended its run first, then what its check found, then the lines with
    /// characters that do not show.
    pub(crate) fn faults(&self) -> Vec<Fault> {
        let revision = self.kept.info.revision;
        let run = self.run.as_ref().filter(|run| run.revision == revision);
        let failed = run.and_then(|run| match &run.state {
            ScriptRunStateOwned::Failed { error } => Some(Fault { at: error.at, message: error.message.to_string(), is_error: true }),
            _ => None,
        });
        let report = self.report.as_ref().filter(|report| report.revision == revision);
        let found = report.into_iter().flat_map(|report| report.findings.iter()).map(Fault::of);
        let mut faults: Vec<Fault> = failed.into_iter().chain(found).collect();
        if self.is_edited() {
            let lines = Lines::between(&self.kept.text, &self.text);
            faults.retain_mut(|fault| {
                fault.message.push_str(BEFORE_EDITS);
                let Some(at) = fault.at else { return true };
                fault.at = lines.moved(at);
                fault.at.is_some()
            });
        }
        self.add_as_start(&mut faults);
        faults.extend(hidden::faults(&self.text));
        faults
    }

    /// Adds to `faults` what a start page may not do. Its check reads the text as it is typed, so it is newer than that of
    /// the script, and says again what that one found.
    fn add_as_start(&self, faults: &mut Vec<Fault>) {
        let Some((of, found)) = &self.as_start else { return };
        let lines = Lines::between(of, &self.text);
        for mut fault in found.iter().map(Fault::of) {
            if let Some(at) = fault.at {
                fault.at = lines.moved(at);
                if fault.at.is_none() {
                    continue;
                }
            }
            let is_same = |other: &Fault| other.at == fault.at && other.message.trim_end_matches(BEFORE_EDITS) == fault.message;
            if !faults.iter().any(is_same) {
                faults.push(fault);
            }
        }
    }

    /// The ask about `fault` to `agent`, with its line of the text shown.
    pub(crate) fn ask_agent(&self, (fault, agent): (Fault, TileId)) -> ScriptAsk {
        let index = fault.at.and_then(|at| usize::try_from(at.line).ok()?.checked_sub(1));
        let line = index.and_then(|index| self.text.lines().nth(index)).map(str::to_owned);
        ScriptAsk::AskAgent { fault, line, agent }
    }

    /// Why the errors its check found keep it from running; `None` when it found none.
    pub(super) fn why_faulty(&self) -> Option<&'static str> {
        let found = self.report()?.findings.iter().filter(|finding| matches!(finding.severity, Severity::Error));
        let places: Vec<bool> = found.map(|finding| finding.error.at.is_some()).collect();
        if places.is_empty() {
            None
        } else if places.contains(&true) {
            Some("the script has an error, see its red line")
        } else {
            Some("the script as a whole has an error, see the message above its text")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::tests::kept;
    use sw_script_api::{CallListId, CheckReportOwned, FindingOwned, ScriptErrorOwned, ScriptRevision, ScriptRunOn};
    use ww_api::prelude::MaxLen;

    /// A script of `text` whose check found an error at each of `lines`; 0 is one without a place.
    fn faulty(text: &str, lines: &[u32]) -> ScriptView {
        let finding = |line: &u32| FindingOwned {
            severity: Severity::Error,
            error: ScriptErrorOwned {
                at: (*line > 0).then_some(TextPlace { line: *line, column: 1 }),
                message: MaxLen::new("no".to_owned()).expect("short"),
            },
        };
        let mut view = ScriptView::new(kept(1, text));
        view.checked(CheckReportOwned {
            revision: ScriptRevision(1),
            findings: MaxLen::new(lines.iter().map(finding).collect()).expect("few"),
            calls: MaxLen::new(Vec::new()).expect("none"),
            safe: MaxLen::new(Vec::new()).expect("none"),
            more: false,
            seen: true,
            list: CallListId(7),
        });
        view
    }

    fn places(view: &ScriptView) -> Vec<Option<u32>> {
        view.faults().iter().map(|fault| fault.at.map(|at| at.line)).collect()
    }

    #[test]
    fn a_fault_stays_at_its_line_until_that_is_edited() {
        let mut view = faulty("a\nb\nc", &[1, 3, 0]);
        *view.text_mut() = "a\nb\nnew\nc".to_owned();
        assert_eq!(places(&view), [Some(1), Some(4), None], "the third line moved down");
        assert!(view.faults().iter().all(|fault| fault.message.ends_with(BEFORE_EDITS)));
        *view.text_mut() = "a!\nb\nc".to_owned();
        assert_eq!(places(&view), [Some(3), None], "the first may be mended");
        assert_eq!(view.why_no_run(ScriptRunOn::Session), None, "a run saves the text and checks it");
        *view.text_mut() = String::new();
        assert_eq!(places(&view), [None]);
    }

    #[test]
    fn lines_that_repeat_are_counted_once() {
        let mut view = faulty("a\na", &[2]);
        *view.text_mut() = "a".to_owned();
        assert_eq!(places(&view), [None::<u32>; 0], "the second one went");
        *view.text_mut() = "a\na\na".to_owned();
        assert_eq!(places(&view), [Some(2)]);
    }

    #[test]
    fn an_error_without_a_place_is_not_looked_for_at_a_line() {
        let why = |lines| faulty("a", lines).why_no_run(ScriptRunOn::Session).expect("it has an error");
        assert!(why(&[1]).contains("red line") && why(&[0]).contains("above its text"));
        assert_eq!(faulty("a", &[1]).why_no_run(ScriptRunOn::Demo), None, "the demo has devices this session may lack");
    }
}
