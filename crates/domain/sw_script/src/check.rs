//! The check of a script: what its language found, the rules every language shares, and the report of both.

use crate::head::head;
use crate::language::{Checked, Noted};
use crate::output::clipped;
use sw_script_api::{
    CALLS_MAX, CheckReportOwned, CommandCallOwned, FINDINGS_MAX, FindingOwned, MESSAGE_MAX, ScriptErrorOwned, ScriptRevision, ScriptUse,
    Severity, TextPlace,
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

/// `checked`, of the revision `revision`, as the command answers it.
#[must_use]
pub fn report(checked: &Checked, revision: ScriptRevision, seen: bool) -> CheckReportOwned {
    let mut findings: Vec<_> = checked.findings.iter().collect();
    findings.sort_by_key(|noted| noted.at);
    let finding = |noted: &&Noted| FindingOwned {
        severity: noted.severity,
        error: ScriptErrorOwned { at: noted.at, message: message(&noted.message) },
    };
    let mut calls: Vec<_> = checked.calls.iter().collect();
    calls.sort_by_key(|call| call.at);
    let call = |call: &&crate::Named| CommandCallOwned {
        at: call.at,
        path: call.path.clone().and_then(|path| MaxLen::new(path).ok()),
        effects: call.effects,
        changed_by: None,
    };
    CheckReportOwned {
        revision,
        more: findings.len() > FINDINGS_MAX || calls.len() > CALLS_MAX,
        findings: MaxLen::new(findings.iter().take(FINDINGS_MAX).map(finding).collect()).expect("at most FINDINGS_MAX were taken"),
        calls: MaxLen::new(calls.iter().take(CALLS_MAX).map(call).collect()).expect("at most CALLS_MAX were taken"),
        seen,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Named;
    use sw_api_types::Effects;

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
        let report = report(&checked, ScriptRevision(3), false);
        assert_eq!((report.calls.len(), report.findings.len()), (0, 1), "the call is an error now");
    }

    #[test]
    fn a_text_for_another_version_is_warned_about() {
        let mut checked = Checked::default();
        common("// scopewright 1", ScriptUse::Program, &mut checked);
        assert_eq!(checked.findings[0].severity, Severity::Warning);
        assert!(first_error(&checked).is_none(), "a warning lets it run");
    }
}
