//! The list as text for the clipboard: lines a person reads, or a table with tabs that a spreadsheet pastes as cells
//! (TL-382). It has every row the filter lets through, also those out of sight.

use crate::reads::{self, Answer, Asked};
use crate::rows::{Group, Row};
use crate::words::{self, DASH, Difference, When};
use sw_api::Caller;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_capture_api::ValueAtOwned;
use sw_panels::{Failed, clock};

/// What a spreadsheet may take for the start of a formula, and the mark itself, so that a mark of the text is kept.
const FORMULA_STARTS: [char; 5] = ['=', '+', '-', '@', FORMULA_MARK];
/// The mark that makes a spreadsheet take what follows as text.
const FORMULA_MARK: char = '\'';
/// Where the column of the uncertainties stands: behind the value, before its unit.
// spirit-level: allow(exact-units-plain-number) a place in a Vec, used for nothing else
const UNCERTAINTY_AT: usize = 3;

/// How the list is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    /// A line per track.
    Text,
    /// A row per track, its cells apart by tabs, each number with all its digits.
    Table,
}

/// Reads what the rows of `groups` say, as `asked`, and writes them down as `form` says.
pub(crate) async fn copy(api: Caller, (groups, asked): (Vec<Group>, Asked), (form, is_live): (Form, bool)) -> Result<String, Failed> {
    let answer = reads::read(api, asked).await?;
    Ok(written(&groups, &answer, (form, is_live)))
}

fn written(groups: &[Group], answer: &Answer, (form, is_live): (Form, bool)) -> String {
    let when = When { at: answer.at, is_live };
    match form {
        Form::Text => text(groups, answer, when),
        Form::Table => table(groups, answer, when),
    }
}

/// The value of `row` now, and at the second mark.
fn values<'a>(row: &Row, answer: &'a Answer) -> (Option<&'a ValueAtOwned>, Option<&'a ValueAtOwned>) {
    let now = reads::of_row(row, &answer.now).map(|(_, value)| value);
    let then = answer.mark.as_ref().and_then(|(_, said)| reads::of_row(row, said));
    (now, then.map(|(_, value)| value))
}

/// The line of a value, a dash without one.
fn line(value: Option<&ValueAtOwned>) -> &str {
    match value {
        Some(ValueAtOwned::Held(held)) => held.line.as_str(),
        _ => DASH,
    }
}

/// The difference with all its digits: `0.25 V`.
fn difference(now: Option<&ValueAtOwned>, then: Option<&ValueAtOwned>) -> String {
    match now.map(|now| Difference::between(now, then)) {
        Some(Difference::By(by, unit)) => format!("{by} {unit}").trim_end().to_owned(),
        Some(Difference::Same) => "same".to_owned(),
        Some(Difference::Changed) => "changed".to_owned(),
        Some(Difference::Unknown) | None => DASH.to_owned(),
    }
}

fn text(groups: &[Group], answer: &Answer, when: When) -> String {
    let mut text = format!("At {}\n", clock::text(answer.at));
    for group in groups {
        text.push_str(&format!("\n{}\n", group.name));
        for row in &group.rows {
            let (now, then) = values(row, answer);
            text.push_str(&format!("  {}: {}", row.name, line(now)));
            let note = now.map(|value| words::note(value, when).text).filter(|note| !note.is_empty());
            if let Some(note) = note {
                text.push_str(&format!(" ({note})"));
            }
            if let Some((mark, _)) = &answer.mark {
                text.push_str(&format!(", {} since {}", difference(now, then), clock::text(*mark)));
            }
            text.push('\n');
        }
    }
    text
}

fn table(groups: &[Group], answer: &Answer, when: When) -> String {
    let rows = || groups.iter().flat_map(|group| &group.rows);
    // no empty column where nobody says how far off a value may be
    let has_uncertainty = rows().any(|row| !uncertainty(values(row, answer).0).is_empty());
    let mut heads = vec!["Group", "Track", "Value", "Unit", "Since (s)", "Note"];
    if has_uncertainty {
        heads.insert(UNCERTAINTY_AT, "Uncertainty (±)");
    }
    if answer.mark.is_some() {
        heads.extend(["Value at the mark", "Difference"]);
    }
    let mut table = heads.join("\t");
    table.push('\n');
    for group in groups {
        for row in &group.rows {
            let (now, then) = values(row, answer);
            let (value, unit) = parted(now);
            let since = match now {
                Some(ValueAtOwned::Held(held)) => seconds(held.since),
                _ => String::new(),
            };
            let note = now.map(|value| words::note(value, when).text).unwrap_or_default();
            let mut cells = vec![cell(&group.name), cell(&row.name), value, unit, since, cell(&note)];
            if has_uncertainty {
                cells.insert(UNCERTAINTY_AT, uncertainty(now));
            }
            if answer.mark.is_some() {
                let apart = match now.map(|now| Difference::between(now, then)) {
                    Some(Difference::By(by, _)) => by.to_string(),
                    _ => difference(now, then),
                };
                cells.extend([parted(then).0, apart]);
            }
            table.push_str(&cells.join("\t"));
            table.push('\n');
        }
    }
    table
}

/// How far off a value may be, with all its digits, in its unit; empty where nobody says so.
fn uncertainty(value: Option<&ValueAtOwned>) -> String {
    let number = match value {
        Some(ValueAtOwned::Held(held)) => held.number.as_ref(),
        _ => None,
    };
    let uncertainty = number.and_then(|number| number.uncertainty.as_ref());
    uncertainty.map(|uncertainty| uncertainty.plus_minus.to_string()).unwrap_or_default()
}

/// The cells of a value: a number and its unit, or its line; empty without one.
fn parted(value: Option<&ValueAtOwned>) -> (String, String) {
    let Some(ValueAtOwned::Held(held)) = value else {
        return (String::new(), String::new());
    };
    match &held.number {
        Some(number) => (number.number.to_string(), cell(number.unit.as_str())),
        None => (cell(held.line.as_str()), String::new()),
    }
}

/// `at` in seconds of the session, with all its digits.
fn seconds(at: SessionTime) -> String {
    const SECOND: u64 = 1_000_000_000;
    let (sign, since) = (if at.raw() < 0 { "-" } else { "" }, at.raw().unsigned_abs());
    format!("{sign}{}.{:09}", since / SECOND, since % SECOND)
}

/// `text` as one cell: on one line, and no formula to a spreadsheet.
fn cell(text: &str) -> String {
    let text = text.replace(['\t', '\n', '\r'], " ");
    if text.starts_with(FORMULA_STARTS) {
        format!("{FORMULA_MARK}{text}")
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reads::Said;
    use crate::reads::tests::{at, held};
    use crate::rows::tests::track;
    use sw_api::sw_api_types::TrackId;
    use sw_api::sw_capture_api::{Uncertainty, UncertaintySource};

    fn row(nth: u64, name: &str) -> Row {
        Row {
            track: TrackId(nth),
            name: name.to_owned(),
            first: track(1, nth),
            runs: vec![track(1, nth)],
            is_shown: None,
        }
    }

    fn listed() -> (Vec<Group>, Answer) {
        let rows = vec![row(1, "rail"), row(2, "mode"), row(3, "=late()")];
        let value = |line, number| ValueAtOwned::Held(held(line, number, (1_500_000_000, None)));
        let now = Said::from([
            (track(1, 1), value("3.25 V", Some((3.25, "V")))),
            (track(1, 2), value("a\tb", None)),
            (track(1, 3), ValueAtOwned::Empty),
        ]);
        let then = Said::from([(track(1, 1), value("3 V", Some((3.0, "V"))))]);
        let answer = Answer { at: at(2_000_000_000), now, mark: Some((at(0), then)) };
        (vec![Group { name: "pw0".into(), rows }], answer)
    }

    #[test]
    fn text_has_a_line_per_track() {
        let (groups, answer) = listed();
        let expected = "At 00:00:02.000\n\npw0\n  rail: 3.25 V (since 00:00:01.500), 0.25 V since 00:00:00.000\n  \
                        mode: a\tb (since 00:00:01.500), – since 00:00:00.000\n  =late(): – (nothing recorded), – since 00:00:00.000\n";
        assert_eq!(written(&groups, &answer, (Form::Text, false)), expected);
    }

    #[test]
    fn a_table_has_a_cell_per_column_and_runs_no_formula() {
        let (groups, answer) = listed();
        let table = written(&groups, &answer, (Form::Table, false));
        let lines: Vec<Vec<&str>> = table.lines().map(|line| line.split('\t').collect()).collect();
        assert!(lines.iter().all(|cells| cells.len() == 8), "{lines:?}");
        assert_eq!(lines[1], ["pw0", "rail", "3.25", "V", "1.500000000", "since 00:00:01.500", "3", "0.25"]);
        assert_eq!(lines[2][2], "a b");
        assert_eq!(lines[3][1..3], ["'=late()", ""]);
    }

    #[test]
    fn a_table_has_the_uncertainties_in_a_column_where_one_is_known() {
        let (groups, mut answer) = listed();
        let mut rail = held("3.250 ± 0.002 V", Some((3.25, "V")), (1_500_000_000, None));
        let known = Uncertainty { plus_minus: 0.002, source: UncertaintySource::Averaged };
        rail.number.as_mut().expect("a number").uncertainty = Some(known);
        answer.now.insert(track(1, 1), ValueAtOwned::Held(rail));
        let table = written(&groups, &answer, (Form::Table, false));
        let lines: Vec<Vec<&str>> = table.lines().map(|line| line.split('\t').collect()).collect();
        assert!(lines.iter().all(|cells| cells.len() == 9), "{lines:?}");
        assert_eq!(lines[0][2..5], ["Value", "Uncertainty (±)", "Unit"]);
        assert_eq!(lines[1][2..5], ["3.25", "0.002", "V"]);
        assert_eq!(lines[2][3], "", "none is made up");
        assert!(written(&groups, &answer, (Form::Text, false)).contains("rail: 3.250 ± 0.002 V (since"));
    }
}
