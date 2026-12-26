//! What the person is told a script does: the entries of its list, which of them are new, and which calls their word
//! lets through.

use std::collections::BTreeSet;
use sw_actors::Trust;
use sw_api_types::ActorId;
use sw_script::{Named, effects};
use sw_script_api::TextPlace;
use sw_settings::ConfirmScript;

/// In the list a person saw, with its number: a call whose command the text does not name.
const UNNAMED: &str = "?";

/// What the person has to see of `calls`: the risky ones by path, and one entry for each that is not named, so the list
/// grows with one more of them. A list the report does not show whole counts as grown each time.
pub(super) fn listed(calls: &[Named]) -> BTreeSet<String> {
    let mut listed = effects::risky(calls);
    let unnamed = calls.iter().filter(|call| call.path.is_none() && !effects::is_harmless(None, call.effects));
    listed.extend((1_u32..).zip(unnamed).map(|(number, _)| format!("{UNNAMED}{number}")));
    listed
}

/// Whether `call` is among `new`, the entries of its list that no run before had. One without a name is when there are
/// more of them.
pub(super) fn is_new(new: &BTreeSet<String>, call: &Named) -> bool {
    match &call.path {
        Some(path) => new.contains(path),
        None => !effects::is_harmless(None, call.effects) && new.iter().any(|entry| entry.starts_with(UNNAMED)),
    }
}

/// The agent behind the line of `at`, from `lines`, those of the text that was checked.
pub(super) fn writer_of(lines: &[Option<ActorId>], at: TextPlace) -> Option<ActorId> {
    let line = usize::try_from(at.line).ok()?.checked_sub(1)?;
    lines.get(line).copied().flatten()
}

/// Which of its `calls` a script makes without a question. Nobody saw a call the report does not show, so it asks.
pub(super) fn trust(confirm: ConfirmScript, calls: &[Named]) -> Trust {
    match confirm {
        ConfirmScript::WhenNew => Trust::Listed(effects::risky(calls).into_iter().filter(|path| path != effects::MORE).collect()),
        ConfirmScript::EachRisky => Trust::Asks,
        ConfirmScript::Never => Trust::Every,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::Effects;
    use sw_script_api::CALLS_MAX;

    fn call(line: u32, effects: Effects) -> Named {
        Named {
            at: TextPlace { line, column: 1 },
            path: Some(format!("devices.pw0.command{line}")),
            effects,
        }
    }

    /// The paths a script with `calls` calls without a question.
    fn trusted(calls: &[Named]) -> Vec<String> {
        match trust(ConfirmScript::WhenNew, calls) {
            Trust::Listed(paths) => paths,
            other => panic!("a list: {other:?}"),
        }
    }

    #[test]
    fn a_command_past_the_end_of_the_report_is_never_trusted() {
        let count = u32::try_from(CALLS_MAX).expect("a small number") + 1;
        // the last one of the text is the first one found
        let calls: Vec<_> = (1..=count).rev().map(|line| call(line, Effects::ACTUATE)).collect();
        let last = calls[0].path.clone().expect("it is named");
        let trusted = trusted(&calls);
        assert_eq!(trusted.len(), CALLS_MAX, "all that the report shows");
        assert!(!trusted.contains(&last), "the one nobody saw asks when it is called");
        let listed = listed(&calls);
        assert!(effects::grew(&listed, &listed), "and the list is shown before each run");
    }

    #[test]
    fn many_reads_take_no_trust_from_a_command_the_report_shows() {
        let count = u32::try_from(CALLS_MAX).expect("a small number") + 1;
        let mut calls: Vec<_> = (1..=count).map(|line| call(line, Effects::READ)).collect();
        calls.push(call(count + 1, Effects::ACTUATE));
        assert_eq!(trusted(&calls), [format!("devices.pw0.command{}", count + 1)]);
    }
}
