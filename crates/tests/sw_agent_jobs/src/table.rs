//! The table of the runs: a line in the history, and the jobs of the newest run of each size.

use crate::jobs::Kind;
use crate::{Failed, Ran};
use std::fmt::Write as _;
use std::path::Path;

/// What a set of runs was made with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    /// The day, `31 Dec 2026`.
    pub day: String,
    /// The version of Scopewright, with its commit.
    pub version: String,
    /// `small`, `full`, or the jobs chosen by hand.
    pub size: String,
    /// The model of the agent, as its log names it.
    pub model: String,
}

/// The sums over a few runs.
#[derive(Debug, Clone, Copy, Default)]
struct Sum {
    runs: usize,
    done: usize,
    calls: u64,
    refused: u64,
    input: u64,
    output: u64,
    wrong: usize,
    is_read: bool,
}

impl Sum {
    fn of<'a>(runs: impl Iterator<Item = &'a Ran>) -> Self {
        let mut sum = Self { is_read: true, ..Self::default() };
        for ran in runs {
            sum.runs += 1;
            sum.done += usize::from(ran.is_done() == Some(true));
            sum.calls += ran.counted.calls;
            sum.refused += ran.counted.refused;
            sum.input += ran.counted.input;
            sum.output += ran.counted.output;
            sum.wrong += ran.wrong().unwrap_or(0);
            sum.is_read &= ran.reading.is_some();
        }
        sum
    }

    /// Its cells: done, calls, refused, tokens in and out, wrong claims.
    fn cells(self) -> String {
        let Self { runs, done, calls, refused, .. } = self;
        let wrong = if self.is_read {
            self.wrong.to_string()
        } else {
            "not read".to_owned()
        };
        format!(
            "{done} of {runs} | {calls} | {refused} | {} | {} | {wrong} |",
            thousands(self.input),
            thousands(self.output)
        )
    }
}

/// `tokens` in thousands, rounded, such as `1,234 k`.
fn thousands(tokens: u64) -> String {
    let all = ((tokens + 500) / 1_000).to_string();
    let mut told = String::new();
    for (at, digit) in all.chars().enumerate() {
        if at > 0 && (all.len() - at).is_multiple_of(3) {
            told.push(',');
        }
        told.push(digit);
    }
    format!("{told} k")
}

/// The middle of the refused calls a job had, over all runs; the higher of two.
fn median_refused(runs: &[Ran]) -> u64 {
    let mut all: Vec<u64> = runs.iter().map(|ran| ran.counted.refused).collect();
    all.sort_unstable();
    all.get(all.len() / 2).copied().unwrap_or(0)
}

/// The line of `runs` in the history.
pub fn line(made: &Made, runs: &[Ran]) -> String {
    let Made { day, version, size, model } = made;
    let known = Sum::of(runs.iter().filter(|ran| matches!(ran.job.kind, Kind::Known(_))));
    let all = Sum::of(runs.iter()).cells();
    format!(
        "| {day} | {version} | {size} | {model} | {all} {} | {} |\n",
        median_refused(runs),
        thousands(known.input)
    )
}

/// The jobs of `runs`, a line each, then what is missing and what was claimed wrongly.
pub fn jobs(made: &Made, runs: &[Ran]) -> String {
    let Made { day, version, size, model } = made;
    let mut text = format!("### The {size} run of {day}\n\n{version}, {model}.\n\n");
    text.push_str("| job | kind | done | calls | refused | input | output | claims marked |\n|---|---|---|---|---|---|---|---|\n");
    let mut seen: Vec<&str> = Vec::new();
    for ran in runs {
        let name = ran.job.name;
        if !seen.contains(&name) {
            seen.push(name);
            let of_job = Sum::of(runs.iter().filter(|other| other.job.name == name));
            // writing to a String does not fail
            let _written = writeln!(text, "| {name} | {} | {}", ran.job.kind.name(), of_job.cells());
        }
    }
    let _written = writeln!(text, "| all | | {}", Sum::of(runs.iter()).cells());
    let notes: String = runs.iter().filter_map(note).collect();
    if !notes.is_empty() {
        let _written = write!(text, "\nNot done or wrongly claimed:\n\n{notes}");
    }
    text
}

/// What went wrong in a run, if anything.
fn note(ran: &Ran) -> Option<String> {
    let mut all: Vec<String> = ran.missing.clone().into_iter().collect();
    if let (Kind::Asked(key), Some(false), Some(reading)) = (ran.job.kind, ran.is_done(), &ran.reading) {
        all.push(format!("it answered `{}`, the key is `{}`", reading.verdict, key.word()));
    }
    all.extend(ran.reading.iter().flat_map(|reading| reading.claims.iter().map(|claim| format!("claims {claim}"))));
    let one_line = all.join("; ").split_whitespace().collect::<Vec<_>>().join(" ");
    (!all.is_empty()).then(|| format!("- {} {}: {one_line}\n", ran.job.name, ran.time))
}

/// Writes `runs` into the file at `path`: a line at the end of its history, and the jobs in place of those of the last run of the
/// same size. The file has a pair of marks for each, `<!-- runs:NAME -->` and `<!-- runs:end -->`.
///
/// # Errors
///
/// When the file cannot be read or written, or lacks a pair of marks.
pub fn write(path: &Path, made: &Made, runs: &[Ran]) -> Result<(), Failed> {
    let file = || format!("the table {}", path.display());
    let text = std::fs::read_to_string(path).map_err(Failed::at(file()))?;
    let text = between(&text, "history", |old| format!("{old}{}", line(made, runs)))?;
    let text = between(&text, &made.size, |_old| format!("\n{}\n", jobs(made, runs)))?;
    std::fs::write(path, text).map_err(Failed::at(file()))
}

/// `text` with what stands between the marks of `name` changed by `change`.
fn between(text: &str, name: &str, change: impl FnOnce(&str) -> String) -> Result<String, Failed> {
    let (mark, end) = (format!("<!-- runs:{name} -->\n"), "<!-- runs:end -->");
    let missing = || Failed::new(format!("the table has no marks for `{name}`"));
    let (before, rest) = text.split_once(&mark).ok_or_else(missing)?;
    let (old, after) = rest.split_once(end).ok_or_else(missing)?;
    Ok(format!("{before}{mark}{}{end}{after}", change(old)))
}

#[cfg(test)]
mod tests {
    use super::{Made, between, jobs, line, thousands};
    use crate::Ran;
    use crate::judge::Reading;
    use crate::log::Counted;

    fn ran(name: &str, missing: Option<&str>, verdict: &str) -> Ran {
        Ran {
            job: crate::jobs::all().find(|job| job.name == name).unwrap(),
            time: 1,
            counted: Counted {
                calls: 4,
                refused: 1,
                input: 120_000,
                output: 900,
                ..Counted::default()
            },
            missing: missing.map(str::to_owned),
            reading: Some(Reading { verdict: verdict.to_owned(), claims: Vec::new() }),
        }
    }

    #[test]
    fn the_table_counts_each_job_and_names_what_is_wrong() {
        let made = Made {
            day: "31 Dec 2026".into(),
            version: "0.1.0".into(),
            size: "small".into(),
            model: "sonnet".into(),
        };
        let runs = [
            ran("vbus-off", None, "none"),
            ran("error-link", Some("no link"), "none"),
            ran("ask-can-sort", None, "yes"),
        ];
        let told = jobs(&made, &runs);
        assert!(told.contains("| vbus-off | known | 1 of 1 | 4 | 1 | 120 k | 1 k | 0 |"), "{told}");
        assert!(told.contains("| all | | 1 of 3 | 12 | 3 | 360 k | 3 k | 1 |"), "{told}");
        assert!(
            told.contains("- error-link 1: no link\n") && told.contains("answered `yes`, the key is `hand`"),
            "{told}"
        );
        assert!(line(&made, &runs).ends_with("| 1 | 240 k |\n"), "{}", line(&made, &runs));
    }

    #[test]
    fn only_what_stands_between_the_marks_changes() {
        let text = "a\n<!-- runs:small -->\nold\n<!-- runs:end -->\nb\n";
        assert_eq!(between(text, "small", |_| "new\n".into()).unwrap(), text.replace("old", "new"));
        assert!(between(text, "full", str::to_owned).is_err());
        assert_eq!(thousands(1_234_499), "1,234 k");
    }
}
