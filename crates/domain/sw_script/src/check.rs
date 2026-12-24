//! The check of a script: what its language found, the rules every language shares, and the report of both.

pub mod args;

use crate::effects;
use crate::head::head;
use crate::language::{Checked, Named, Noted};
use crate::output::clipped;
use crate::table::Table;
use std::collections::BTreeSet;
use sw_api_types::{ActorId, Effects};
use sw_script_api::{
    CheckReportOwned, CommandCallOwned, FINDINGS_MAX, FindingOwned, MESSAGE_MAX, ScriptErrorOwned, ScriptRevision, ScriptUse, Severity,
    TextPlace,
};
use ww_api::prelude::MaxLen;

/// Adds to `checked` what is wrong in `text` in any language.
pub fn common(text: &str, used_as: ScriptUse, checked: &mut Checked) {
    let warn = |at, message: String| Noted { severity: Severity::Warning, at, message };
    let first = Some(TextPlace { line: 1, column: 1 });
    match head(text).version {
        Some(version) if version == sw_api::VERSION => {}
        Some(version) => {
            let now = sw_api::VERSION;
            checked
                .findings
                .push(warn(first, format!("written for version {version} of the commands, this app has {now}")));
        }
        None => checked
            .findings
            .push(warn(first, format!("the first line does not name the version: `{}`", crate::head::first_line()))),
    }
    if used_as != ScriptUse::Program {
        let refused = checked.calls.drain(..).map(|call| Noted {
            severity: Severity::Error,
            at: Some(call.at),
            message: "an analysis and a decoder have no commands".to_owned(),
        });
        checked.findings.extend(refused);
    }
}

/// Whether `checked` lets the script run.
#[must_use]
pub fn first_error(checked: &Checked) -> Option<&Noted> {
    checked
        .findings
        .iter()
        .filter(|noted| noted.severity == Severity::Error)
        .min_by_key(|noted| noted.at)
}

/// `message` as the contract holds it, cut to its longest.
#[must_use]
pub fn message(message: &str) -> MaxLen<String, MESSAGE_MAX> {
    MaxLen::new(clipped(message, MESSAGE_MAX).to_owned()).expect("it is cut to MESSAGE_MAX")
}

/// `path` as a script writes it: a device by its role alone.
#[must_use]
pub fn as_written(path: &str) -> &str {
    path.strip_prefix("devices.").unwrap_or(path)
}

/// What a check says about `path`, which names nothing: with the name that was meant by its first wrong part, when one
/// is near.
#[must_use]
pub fn no_such(path: &str, table: &Table) -> String {
    let written = as_written(path);
    match table.nearest(path) {
        Some(near) => format!("`{written}` names no command, did you mean `{near}`?"),
        None => format!("`{written}` names no command"),
    }
}

/// Warns in `checked` about each command that switches something on, when the script gives no `on_end`: a stop or an
/// error would leave it on.
pub fn left_on(checked: &mut Checked, table: &Table) {
    if checked.has_on_end {
        return;
    }
    let mut told = BTreeSet::new();
    for Named { at, path, .. } in &checked.calls {
        let Some(path) = path else { continue };
        let Some(off) = crate::end::off_for(path, table).filter(|_| told.insert(path)) else {
            continue;
        };
        let (path, off) = (as_written(path), as_written(&off));
        checked.findings.push(Noted {
            severity: Severity::Warning,
            at: Some(*at),
            message: format!("`{path}` is still on after a stop or an error: add `on_end(|| {off}())`"),
        });
    }
}

/// Adds to `checked` what an agent took away since the person last ran the script: no line that is left shows it.
pub fn taken_away(checked: &mut Checked, taken_away: Option<String>) {
    let of_all = |message| Noted { severity: Severity::Warning, at: None, message };
    checked.findings.extend(taken_away.map(of_all));
}

/// `checked`, of the revision `revision`, as the command answers it. `changed_by` gives the agent that changed the line
/// of a call since the person last ran the script.
#[must_use]
pub fn report(
    checked: &Checked,
    revision: ScriptRevision,
    seen: bool,
    changed_by: &dyn Fn(TextPlace) -> Option<ActorId>,
) -> CheckReportOwned {
    let mut findings: Vec<_> = checked.findings.iter().collect();
    findings.sort_by_key(|noted| noted.at);
    let finding = |noted: &&Noted| FindingOwned {
        severity: noted.severity,
        error: ScriptErrorOwned { at: noted.at, message: message(&noted.message) },
    };
    let shown = effects::shown(&checked.calls);
    let call = |call: &&Named| CommandCallOwned {
        at: call.at,
        path: call.path.clone().and_then(|path| MaxLen::new(path).ok()),
        effects: if effects::is_too_long(call) {
            Effects::DESTRUCTIVE
        } else {
            call.effects
        },
        changed_by: changed_by(call.at),
    };
    CheckReportOwned {
        revision,
        more: findings.len() > FINDINGS_MAX || shown.more,
        findings: MaxLen::new(findings.iter().take(FINDINGS_MAX).map(finding).collect()).expect("at most FINDINGS_MAX were taken"),
        calls: MaxLen::new(shown.calls.iter().map(call).collect()).expect("at most CALLS_MAX are shown"),
        seen,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decoder_that_names_a_command_is_refused() {
        let at = TextPlace { line: 2, column: 5 };
        let named = Named {
            at,
            path: Some("session.undo".to_owned()),
            effects: Effects::EDIT,
        };
        let mut checked = Checked { calls: vec![named], ..Checked::default() };
        common(&crate::head::first_line(), ScriptUse::Decoder, &mut checked);
        assert_eq!(first_error(&checked).and_then(|noted| noted.at), Some(at));
        let report = report(&checked, ScriptRevision(3), false, &|_| None);
        assert_eq!((report.calls.len(), report.findings.len()), (0, 1), "the call is an error now");
    }

    #[test]
    fn a_text_for_another_version_is_warned_about() {
        let mut checked = Checked::default();
        common("// scopewright 1", ScriptUse::Program, &mut checked);
        assert_eq!(checked.findings[0].severity, Severity::Warning);
        assert!(first_error(&checked).is_none(), "a warning lets it run");
    }
    #[test]
    fn a_warning_of_the_version_names_both() {
        let mut checked = Checked::default();
        common("// scopewright 1", ScriptUse::Program, &mut checked);
        let said = &checked.findings[0].message;
        assert!(said.contains("version 1 ") && said.contains(&sw_api::VERSION.to_string()), "{said}");
    }

    #[test]
    fn a_call_carries_the_agent_that_changed_its_line() {
        let named = |line| Named {
            at: TextPlace { line, column: 1 },
            path: Some("session.undo".to_owned()),
            effects: Effects::EDIT,
        };
        let checked = Checked { calls: vec![named(1), named(2)], ..Checked::default() };
        let agent = ActorId(7);
        let report = report(&checked, ScriptRevision(1), true, &|at| (at.line == 2).then_some(agent));
        let by: Vec<_> = report.calls.iter().map(|call| call.changed_by).collect();
        assert_eq!(by, [None, Some(agent)], "only the second line is the agent's");
    }

    #[test]
    fn what_an_agent_took_away_is_said_first_and_lets_the_script_run() {
        let mut checked = Checked::default();
        common("print(1)", ScriptUse::Program, &mut checked);
        taken_away(&mut checked, Some("a line went".to_owned()));
        assert!(first_error(&checked).is_none(), "a warning lets it run");
        let report = report(&checked, ScriptRevision(1), false, &|_| None);
        assert_eq!(report.findings[0].error.message.as_str(), "a line went", "a long list never pushes it out");
    }

    #[test]
    fn a_path_that_does_not_fit_is_shown_without_it_as_destructive() {
        let named = Named {
            at: TextPlace { line: 1, column: 1 },
            path: Some("a".repeat(sw_api_types::PATH_MAX + 1)),
            effects: Effects::EDIT,
        };
        let checked = Checked { calls: vec![named], ..Checked::default() };
        let report = report(&checked, ScriptRevision(1), false, &|_| None);
        assert!(report.more, "the report does not show all");
        assert_eq!((report.calls[0].path.is_none(), report.calls[0].effects), (true, Effects::DESTRUCTIVE));
    }
}
