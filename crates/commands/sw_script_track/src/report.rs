//! What the checks of a project found, as one page of HTML and as JSON.
//!
//! Every name, value and message is a text of the project, which may come from anybody: the page holds each as text. It has
//! no script, no link and no other file, and forbids a browser to load any.

use serde_json::{Value, json};
use sw_api_types::{SessionTime, TimeRange};
use sw_script_api::{CheckFoundOwned, CheckLaneStateOwned, CheckResultOwned, ChecksOwned, NotRunWhy, ScriptErrorOwned};

/// The look of the page: it stays readable printed in black and white, where the word beside the colour says it all.
const STYLE: &str = "body{font:15px/1.5 system-ui,sans-serif;max-width:64rem;margin:2rem auto;padding:0 1rem;color:#111;background:#fff}\
h1{margin:0;font-size:1.5rem;overflow-wrap:anywhere}\
table{width:100%;border-collapse:collapse;margin-top:1rem}\
th,td{padding:.35rem .6rem;border-bottom:1px solid #bbb;text-align:left;vertical-align:top;overflow-wrap:anywhere}\
tr{break-inside:avoid}\
.word{font-weight:bold;white-space:nowrap}\
.ok{color:#176b2c}\
.failed,.error,.nothing{color:#a31515}\
.stale{color:#7a4b00}";

/// How a check stands, the ones to look at first before the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CheckState {
    /// Some of its stretch is not as it should be.
    Failed,
    /// It could not run, or did not.
    Error,
    /// Its stretch holds no data.
    Nothing,
    /// What it found is of older data, or of an older script or settings.
    Stale,
    /// All of its stretch is as it should be: the only one that passes.
    Ok,
}

impl CheckState {
    /// How `check` stands.
    #[must_use]
    pub const fn of(check: &CheckResultOwned) -> Self {
        match &check.found {
            CheckFoundOwned::NotRun { .. } | CheckFoundOwned::Running | CheckFoundOwned::Unknown(_) => Self::Error,
            _ if check.is_stale => Self::Stale,
            CheckFoundOwned::Ok => Self::Ok,
            CheckFoundOwned::Bad { .. } => Self::Failed,
            CheckFoundOwned::Nothing => Self::Nothing,
            CheckFoundOwned::Error(_) => Self::Error,
        }
    }

    /// Its word, the same on the page, in the JSON and on the command line.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Error => "error",
            Self::Nothing => "nothing",
            Self::Stale => "stale",
            Self::Ok => "ok",
        }
    }
}

/// Whether all of `checks` passed. No check at all is no pass.
#[must_use]
pub fn passed(checks: &ChecksOwned) -> bool {
    !checks.checks.is_empty() && checks.checks.iter().all(|check| CheckState::of(check) == CheckState::Ok)
}

/// How many of `checks` passed, as a sentence.
#[must_use]
pub fn summary(checks: &ChecksOwned) -> String {
    let all = checks.checks.len();
    let good = checks.checks.iter().filter(|check| CheckState::of(check) == CheckState::Ok).count();
    match all {
        0 => "There is no check.".to_owned(),
        1 => format!("{good} of 1 check passed."),
        _ => format!("{good} of {all} checks passed."),
    }
}

/// `checks` of `project` as one page of HTML, which `made` says the date of; the ones that did not pass come first.
#[must_use]
pub fn page(project: &str, made: &str, checks: &ChecksOwned) -> String {
    let mut rows: Vec<&CheckResultOwned> = checks.checks.iter().collect();
    // stable: those of one state stay by time
    rows.sort_by_key(|check| CheckState::of(check));
    let rows: String = rows.into_iter().map(row).collect();
    let table = if rows.is_empty() {
        String::new()
    } else {
        format!(
            "<table>\n<thead><tr><th>Result</th><th>Check</th><th>Place</th><th>Value</th><th>Limit</th><th>Found</th></tr></thead>\n\
             <tbody>\n{rows}</tbody>\n</table>\n"
        )
    };
    let (class, verdict) = if passed(checks) {
        ("ok", "Passed.")
    } else {
        ("failed", "Not passed.")
    };
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n\
         <meta name=\"viewport\" content=\"width=device-width\">\n\
         <title>Checks of {project}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n\
         <h1>Checks of {project}</h1>\n<p>Made {made} with Scopewright {version}</p>\n\
         <p><span class=\"word {class}\">{verdict}</span> {summary}</p>\n{table}</body>\n</html>\n",
        project = escaped(project),
        made = escaped(made),
        version = env!("CARGO_PKG_VERSION"),
        summary = summary(checks),
    )
}

/// The row of `check`.
fn row(check: &CheckResultOwned) -> String {
    let state = CheckState::of(check);
    let (value, limit) = broke(check).unwrap_or_default();
    format!(
        "<tr><td class=\"word {word}\">{word}</td><td>{name}</td><td>{place}</td><td>{value}</td><td>{limit}</td><td>{found}</td></tr>\n",
        word = state.word(),
        name = escaped(&check.name),
        place = escaped(&place_of(check)),
        value = escaped(value),
        limit = escaped(limit),
        found = escaped(&found(check)),
    )
}

/// `checks` of `project` for a program: one object, its times in whole nanoseconds.
#[must_use]
pub fn json(project: &str, checks: &ChecksOwned) -> Value {
    let all: Vec<Value> = checks.checks.iter().map(one).collect();
    json!({ "project": project, "passed": passed(checks), "checks": all })
}

/// One check for a program.
fn one(check: &CheckResultOwned) -> Value {
    let state = CheckState::of(check);
    let mut told = json!({
        "name": check.name.as_str(),
        "state": state.word(),
        "start_ns": check.range.start.raw(),
        "end_ns": check.range.end.raw(),
    });
    match (&check.found, state) {
        (CheckFoundOwned::Bad { first, value, limit, .. }, CheckState::Failed) => {
            told["value"] = json!(value.as_str());
            told["limit"] = json!(limit.as_str());
            told["first_ns"] = json!(first.raw());
        }
        (_, CheckState::Error) => told["message"] = json!(found(check)),
        _ => {}
    }
    if let Some(lane) = &check.lane {
        told["lane"] = json!(lane.name.as_str());
    }
    if let Some(was) = changed_from(check) {
        told["lane_was"] = json!(was);
    }
    told
}

/// The value that broke the limit and the limit, for a check that failed; texts of the project.
#[must_use]
pub fn broke(check: &CheckResultOwned) -> Option<(&str, &str)> {
    match &check.found {
        CheckFoundOwned::Bad { value, limit, .. } if !check.is_stale => Some((value.as_str(), limit.as_str())),
        _ => None,
    }
}

/// What the lane of an analysis that `check` reads was called when the check was put, where its settings changed since; a
/// text of the project.
#[must_use]
pub fn changed_from(check: &CheckResultOwned) -> Option<&str> {
    match &check.lane.as_ref()?.state {
        CheckLaneStateOwned::Changed { was } => Some(was.as_str()),
        _ => None,
    }
}

/// What `check` found, beside its word; empty when the word says it all. It may hold a text of the project.
#[must_use]
pub fn found(check: &CheckResultOwned) -> String {
    let found = of_result(check);
    let changed = changed_from(check).map(|was| format!("its lane was {was} when the check was put"));
    match changed {
        None => found,
        Some(changed) if found.is_empty() => changed,
        Some(changed) => format!("{found}; {changed}"),
    }
}

/// [found], whatever became of the lane it reads.
fn of_result(check: &CheckResultOwned) -> String {
    match &check.found {
        CheckFoundOwned::NotRun { why } => format!("it did not run: {}", not_run(*why)),
        CheckFoundOwned::Running => "it still runs".to_owned(),
        CheckFoundOwned::Unknown(_) => "this version does not know what it found".to_owned(),
        _ if check.is_stale => "found in older data, or by an older script or settings".to_owned(),
        CheckFoundOwned::Ok => String::new(),
        CheckFoundOwned::Bad { count, first, .. } if count.get() > 1 => {
            format!("{} places, the first at {}", count.get(), time(*first))
        }
        CheckFoundOwned::Bad { first, .. } => format!("at {}", time(*first)),
        CheckFoundOwned::Nothing => "no data there".to_owned(),
        CheckFoundOwned::Error(ScriptErrorOwned { at: Some(at), message }) => format!("line {}: {}", at.line, message.as_str()),
        CheckFoundOwned::Error(ScriptErrorOwned { at: None, message }) => message.as_str().to_owned(),
    }
}

/// Why a check did not run, in words that go on a sentence.
#[must_use]
pub const fn not_run(why: NotRunWhy) -> &'static str {
    match why {
        NotRunWhy::NotAsked => "nobody asked for it since the project was opened",
        NotRunWhy::Off => "it is switched off",
        NotRunWhy::Stopped => "it was stopped before its end",
        NotRunWhy::NoResult => "its run left no result, or the result was removed",
        NotRunWhy::Unknown(_) => "for a reason this version does not know",
    }
}

/// Where `check` is: its stretch, and the lane of an analysis it reads, whose name may hold a text of the project.
#[must_use]
pub fn place_of(check: &CheckResultOwned) -> String {
    let stretch = place(check.range);
    check
        .lane
        .as_ref()
        .map_or_else(|| stretch.clone(), |lane| format!("{stretch} of {}", lane.name.as_str()))
}

/// The stretch `range` in words: `1 s to 2.5 s`.
#[must_use]
pub fn place(range: TimeRange) -> String {
    format!("{} to {}", time(range.start), time(range.end))
}

/// `at` in seconds with every nanosecond it has: `2.5 s`.
fn time(at: SessionTime) -> String {
    const SECOND: u64 = 1_000_000_000;
    let (sign, size) = (if at.raw() < 0 { "-" } else { "" }, at.raw().unsigned_abs());
    let (whole, rest) = (size / SECOND, size % SECOND);
    if rest == 0 {
        return format!("{sign}{whole} s");
    }
    let rest = format!("{rest:09}");
    format!("{sign}{whole}.{} s", rest.trim_end_matches('0'))
}

/// `text` as HTML shows it, in an element as in an attribute. A character that steers instead of being seen, such as one
/// that turns the order of reading round, is written out.
fn escaped(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => shown.push_str("&amp;"),
            '<' => shown.push_str("&lt;"),
            '>' => shown.push_str("&gt;"),
            '"' => shown.push_str("&quot;"),
            '\'' => shown.push_str("&#39;"),
            c if steers(c) => shown.extend(c.escape_unicode()),
            c => shown.push(c),
        }
    }
    shown
}

/// Whether `c` is a control character or one that changes the direction of what follows.
fn steers(c: char) -> bool {
    c.is_control() || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_api_types::{EntryRef, RunId, TrackId, TrackRef};
    use sw_script_api::{CheckLaneOwned, TextPlace};
    use ww_api::prelude::MaxLen;
    use ww_si::{Count, Nanos};

    fn at(ms: i64) -> SessionTime {
        SessionTime::new(Nanos::new(ms * 1_000_000))
    }

    fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
        MaxLen::new(text.to_owned()).expect("a short text")
    }

    /// A check from 1 s to 2.5 s.
    fn check(name: &str, found: CheckFoundOwned) -> CheckResultOwned {
        CheckResultOwned {
            entry: EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: 1 }),
            name: short(name),
            track: TrackRef { run: RunId { record: [1; 16], nonce: 0 }, track: TrackId(1) },
            range: TimeRange::new(at(1_000), at(2_500)).expect("a range"),
            found,
            is_stale: false,
            lane: None,
        }
    }

    fn bad(value: &str) -> CheckFoundOwned {
        CheckFoundOwned::Bad {
            count: Count::new(3),
            first: at(1_250),
            value: short(value),
            limit: short("5.25 V"),
        }
    }

    fn all(checks: Vec<CheckResultOwned>) -> ChecksOwned {
        ChecksOwned {
            checks: MaxLen::new(checks).expect("a few"),
            running: Count::new(0),
        }
    }

    #[test]
    fn only_checks_that_are_all_ok_pass() {
        let ok = || check("a", CheckFoundOwned::Ok);
        assert!(passed(&all(vec![ok(), ok()])));
        assert!(!passed(&all(Vec::new())), "no check is no pass");
        let error = ScriptErrorOwned { at: None, message: short("no") };
        for found in [
            CheckFoundOwned::Nothing,
            CheckFoundOwned::NotRun { why: NotRunWhy::NotAsked },
            CheckFoundOwned::Running,
            CheckFoundOwned::Error(error),
            bad("6 V"),
        ] {
            assert!(!passed(&all(vec![ok(), check("b", found.clone())])), "{found:?}");
        }
        let stale = CheckResultOwned { is_stale: true, ..ok() };
        assert!(!passed(&all(vec![stale])), "of older data");
    }

    #[test]
    fn a_text_of_the_project_stays_text_on_the_page() {
        let checks = all(vec![check("<script>alert(\"1\")</script>", bad("<b>'6 V'"))]);
        let page = page("a\"><img src=x>\u{202e}", "<i>today", &checks);
        for tag in ["<script", "<b>", "<img", "<i>", "\u{202e}"] {
            assert!(!page.contains(tag), "{tag} in {page}");
        }
        assert!(page.contains("&lt;script&gt;alert(&quot;1&quot;)&lt;/script&gt;"), "{page}");
        assert!(page.contains("&lt;b&gt;&#39;6 V&#39;"), "{page}");
        assert!(page.contains("a&quot;&gt;&lt;img src=x&gt;\\u{202e}"), "{page}");
    }

    #[test]
    fn the_page_reaches_for_nothing_outside() {
        let page = page("bench", "today", &all(vec![check("a", CheckFoundOwned::Ok)]));
        for outside in ["href", "src=", "url(", "@import", "http:", "https:", "<script"] {
            assert!(!page.contains(outside), "{outside} in {page}");
        }
    }

    #[test]
    fn what_did_not_pass_comes_first_with_its_value_limit_and_place() {
        let stale = CheckResultOwned { is_stale: true, ..check("old", bad("7 V")) };
        let checks = all(vec![check("fine", CheckFoundOwned::Ok), stale, check("high", bad("6 V"))]);
        let page = page("bench", "14 Oct 2026", &checks);
        let place = |text: &str| page.find(text).unwrap_or_else(|| panic!("no {text} in {page}"));
        assert!(place("<td>high</td>") < place("<td>old</td>"), "failed, then stale");
        assert!(place("<td>old</td>") < place("<td>fine</td>"), "ok comes last");
        let row = "<td>high</td><td>1 s to 2.5 s</td><td>6 V</td><td>5.25 V</td><td>3 places, the first at 1.25 s</td>";
        assert!(page.contains(row), "{page}");
        assert!(page.contains(">stale</td>"), "the word: {page}");
        assert!(!page.contains("7 V"), "a value of older data is not told: {page}");
        assert!(page.contains("1 of 3 checks passed."), "{page}");
        assert!(page.contains("14 Oct 2026"), "{page}");
    }

    #[test]
    fn an_empty_page_says_so() {
        let page = page("bench", "today", &all(Vec::new()));
        assert!(page.contains("Not passed.</span> There is no check."), "{page}");
        assert!(!page.contains("<table"), "{page}");
    }

    #[test]
    fn json_tells_a_program_each_check() {
        let at = Some(TextPlace { line: 3, column: 1 });
        let error = ScriptErrorOwned { at, message: short("no such level") };
        let stale = CheckResultOwned { is_stale: true, ..check("d", bad("6 V")) };
        let checks = vec![
            check("a", bad("6 V")),
            check("b", CheckFoundOwned::Nothing),
            check("c", CheckFoundOwned::Error(error)),
            stale,
            check("e", CheckFoundOwned::Ok),
        ];
        let (start, end) = (1_000_000_000_i64, 2_500_000_000_i64);
        let told = |name: &str, state: &str| json!({ "name": name, "state": state, "start_ns": start, "end_ns": end });
        let mut failed = told("a", "failed");
        failed["value"] = json!("6 V");
        failed["limit"] = json!("5.25 V");
        failed["first_ns"] = json!(1_250_000_000);
        let mut error = told("c", "error");
        error["message"] = json!("line 3: no such level");
        let checks_told = [failed, told("b", "nothing"), error, told("d", "stale"), told("e", "ok")];
        let expected = json!({ "project": "bench", "passed": false, "checks": checks_told });
        assert_eq!(json("bench", &all(checks)), expected);
    }

    #[test]
    fn a_check_on_the_lane_of_an_analysis_names_it_and_what_it_was() {
        let on = |state| CheckResultOwned {
            lane: Some(CheckLaneOwned { name: short("Rate, per <2 s>"), state }),
            ..check("a", CheckFoundOwned::Ok)
        };
        let (same, other) = (on(CheckLaneStateOwned::AsPut), on(CheckLaneStateOwned::Changed { was: short("Rate, per 1 s") }));
        assert_eq!((place_of(&same).as_str(), found(&same).as_str()), ("1 s to 2.5 s of Rate, per <2 s>", ""));
        assert_eq!(found(&other), "its lane was Rate, per 1 s when the check was put");
        assert_eq!(CheckState::of(&other), CheckState::Ok, "it ran on the lane as it is now");
        let told = one(&other);
        assert_eq!((&told["lane"], &told["lane_was"]), (&json!("Rate, per <2 s>"), &json!("Rate, per 1 s")));
        assert!(page("bench", "today", &all(vec![same])).contains("1 s to 2.5 s of Rate, per &lt;2 s&gt;"));
    }

    #[test]
    fn a_time_is_told_to_the_nanosecond() {
        let told = |nanos| time(SessionTime::new(Nanos::new(nanos)));
        assert_eq!([told(0), told(1), told(-1_500_000_000)], ["0 s", "0.000000001 s", "-1.5 s"]);
    }
}
