//! The check of a script: what its language found, the rules every language shares, and the report of both.

pub mod args;

use crate::effects;
use crate::head::head;
use crate::language::{Checked, Named, Noted};
use crate::output::clipped;
use crate::safe;
use crate::table::Table;
use std::collections::BTreeSet;
use sw_api_types::{ActorId, Effects, is_hidden};
use sw_script_api::{
    CallListId, CheckReportOwned, CommandCallOwned, FINDINGS_MAX, FindingOwned, MESSAGE_MAX, ScriptErrorOwned, ScriptRevision, ScriptUse,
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
    checked.findings.extend(hidden(text));
    if used_as != ScriptUse::Program {
        let refused = checked.calls.drain(..).map(|call| Noted {
            severity: Severity::Error,
            at: Some(call.at),
            message: "an analysis, a decoder and a look have no commands".to_owned(),
        });
        checked.findings.extend(refused);
    }
}

/// The warning about the characters of `text` that do not show, or that change how the text around them reads: it may do
/// something else than it seems to. One for all of them, so they push no other finding out of the report.
fn hidden(text: &str) -> Option<Noted> {
    let (mut line, mut column, mut count) = (1_u32, 0_u32, 0_usize);
    let mut first = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        column = column.saturating_add(1);
        match c {
            '\n' => {
                line = line.saturating_add(1);
                column = 0;
            }
            '\t' => {}
            '\r' if chars.peek() == Some(&'\n') => {}
            c if c.is_control() || is_hidden(c) => {
                count += 1;
                first = first.or(Some((TextPlace { line, column }, u32::from(c))));
            }
            _ => {}
        }
    }
    let (at, code) = first?;
    let many = if count > 1 {
        format!("{count} hidden characters, the first is")
    } else {
        "a hidden character,".to_owned()
    };
    Some(Noted {
        severity: Severity::Warning,
        at: Some(at),
        message: format!("{many} U+{code:04X}: the text may do something else than it seems to"),
    })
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

/// `path` as a script writes it: a device by its role alone, or by `devices["bench-left"]` when the role is no name.
#[must_use]
pub(crate) fn as_written(path: &str, table: &Table) -> String {
    let spelled = table.spelled(path);
    spelled.strip_prefix("devices.").map_or_else(|| spelled.clone(), str::to_owned)
}

/// What a check says about `path`, which names nothing: with the name that was meant by its first wrong part, when one
/// is near.
#[must_use]
pub fn no_such(path: &str, table: &Table) -> String {
    let written = as_written(path, table);
    let near = table.nearest(path).map(|near| format!(", did you mean `{near}`?"));
    let cut = if table.is_cut_at(path) {
        " (some commands there were left out: too many, or with a name no script can write)"
    } else {
        ""
    };
    format!("`{written}` names no command{cut}{}", near.unwrap_or_default())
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
        let (path, off) = (as_written(path, table), as_written(&off, table));
        checked.findings.push(Noted {
            severity: Severity::Warning,
            at: Some(*at),
            message: format!("`{path}` is still on after a stop or an error: add `on_end(|| {off}())`"),
        });
    }
}

/// Adds to `checked` what agents did to the script since the person last ran it: the list of its commands does not show
/// a line that went, nor one that came and calls none.
pub fn by_agents(checked: &mut Checked, by_agents: Vec<String>) {
    let of_all = |message| Noted { severity: Severity::Warning, at: None, message };
    checked.findings.extend(by_agents.into_iter().map(of_all));
}

/// What is known of a call since the person last ran the script.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Marks {
    /// The agent that changed its line.
    pub changed_by: Option<ActorId>,
    /// The script did it in no run of the person.
    pub is_new: bool,
}

/// The first findings of `checked`, by their places, as the contract holds them.
#[must_use]
pub fn told(checked: &Checked) -> MaxLen<Vec<FindingOwned>, FINDINGS_MAX> {
    let mut findings: Vec<_> = checked.findings.iter().collect();
    findings.sort_by_key(|noted| noted.at);
    let finding = |noted: &&Noted| FindingOwned {
        severity: noted.severity,
        error: ScriptErrorOwned { at: noted.at, message: message(&noted.message) },
    };
    MaxLen::new(findings.iter().take(FINDINGS_MAX).map(finding).collect()).expect("at most FINDINGS_MAX were taken")
}

/// `checked`, of the revision `revision`, as the command answers it. `marks` says what is known of each call; `list` names
/// the list, which the person `seen`.
#[must_use]
pub fn report(
    checked: &Checked,
    revision: ScriptRevision,
    (list, seen): (CallListId, bool),
    marks: &dyn Fn(&Named) -> Marks,
) -> CheckReportOwned {
    let shown = effects::shown(&checked.calls);
    let call = |call: &&Named| {
        let Marks { changed_by, is_new } = marks(call);
        CommandCallOwned {
            at: call.at,
            path: call.path.clone().and_then(|path| MaxLen::new(path).ok()),
            effects: if effects::is_too_long(call) {
                Effects::DESTRUCTIVE
            } else {
                call.effects
            },
            changed_by,
            is_new,
        }
    };
    CheckReportOwned {
        revision,
        more: checked.findings.len() > FINDINGS_MAX || shown.more,
        findings: told(checked),
        calls: MaxLen::new(shown.calls.iter().map(call).collect()).expect("at most CALLS_MAX are shown"),
        safe: safe::shown(&checked.safe),
        seen,
        list,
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
        let report = report(&checked, ScriptRevision(3), (CallListId(7), false), &|_| Marks::default());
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
    fn a_hidden_character_is_told_with_its_place() {
        let of = |text: &str| hidden(text).map(|noted| (noted.at.expect("it has a place"), noted.message));
        let (at, said) = of("let a = 1;\n// \u{202e}on\u{200b}").expect("two are hidden");
        assert_eq!(at, TextPlace { line: 2, column: 4 });
        assert!(said.starts_with("2 hidden characters") && said.contains("U+202E"), "{said}");
        assert!(of("print(1);\r// seen").is_some(), "a return alone starts a line some programs do not show");
        assert_eq!(of("let a = \"µ é 電\";\r\n\tprint(a);\n"), None, "all of it shows");
        let mut checked = Checked::default();
        common(&format!("{}\n\u{200b}", crate::head::first_line()), ScriptUse::Program, &mut checked);
        assert_eq!(checked.findings.len(), 1, "the check tells it: {checked:?}");
        assert!(first_error(&checked).is_none(), "a warning lets it run");
    }

    #[test]
    fn a_role_that_is_no_name_is_written_in_brackets() {
        let mut table = crate::fake_table();
        let model = table.iter().next().expect("a command").model.clone();
        for role in ["bench-left", "pw0"] {
            table.add(&format!("devices.{role}."), &[], &model);
        }
        assert_eq!(as_written("devices.bench-left.session.new", &table), "devices[\"bench-left\"].session.new");
        assert_eq!(as_written("devices.pw0.session.new", &table), "pw0.session.new");
        assert!(no_such("devices.bench-left.sessoin", &table).starts_with("`devices[\"bench-left\"].sessoin` names no command"));
    }

    #[test]
    fn a_name_that_may_have_been_left_out_is_told_so() {
        let mut table = crate::fake_table();
        let mut model = (*table.iter().next().expect("a command").model).clone();
        assert!(!no_such("session.qqqqqqqq", &table).contains("left out"), "the app's own are all there");
        model.root.items[0].ident = "no name".to_owned();
        table.add("devices.pw0.", &[], &std::sync::Arc::new(model));
        assert!(no_such("devices.pw0.qqqqqqqq", &table).contains("left out"), "the device has more");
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
        let report = report(&checked, ScriptRevision(1), (CallListId(7), true), &|call| Marks {
            changed_by: (call.at.line == 2).then_some(agent),
            is_new: false,
        });
        let by: Vec<_> = report.calls.iter().map(|call| call.changed_by).collect();
        assert_eq!(by, [None, Some(agent)], "only the second line is the agent's");
    }

    #[test]
    fn what_an_agent_did_is_said_first_and_lets_the_script_run() {
        let mut checked = Checked::default();
        common("print(1)", ScriptUse::Program, &mut checked);
        by_agents(&mut checked, vec!["a line went".to_owned()]);
        assert!(first_error(&checked).is_none(), "a warning lets it run");
        let report = report(&checked, ScriptRevision(1), (CallListId(7), false), &|_| Marks::default());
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
        let report = report(&checked, ScriptRevision(1), (CallListId(7), false), &|_| Marks::default());
        assert!(report.more, "the report does not show all");
        assert_eq!((report.calls[0].path.is_none(), report.calls[0].effects), (true, Effects::DESTRUCTIVE));
    }
}
