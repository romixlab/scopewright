//! Dates and times as programs write them.

use crate::fuzzed::{Table, read};
use sw_import_csv::{DateForm, Guessed, Kind, Sample, Sureness, UtcOffset, guess};

fn guessed(text: &str) -> Guessed {
    guess(Sample { bytes: text.as_bytes(), whole: true }).expect("a table")
}

/// Reads `cells`, each a line, as dates in one form with the clock of dates without a zone.
fn dates(cells: &[&str], form: DateForm, utc_offset: Option<UtcOffset>) -> Table {
    let mut choices = guessed("at\n2026-12-25\n").choices;
    choices.columns[0].kind = Kind::Date(form);
    choices.dialect.separator = sw_import_csv::Separator::Tab;
    choices.utc_offset = utc_offset;
    read([format!("at\n{}\n", cells.join("\n")).as_bytes()], &choices)
}

/// 25 Dec 2026, 14:03:05 UTC: `date -u -d "2026-12-25 14:03:05" +%s`
const AT: i64 = 1_798_207_385;

#[test]
fn a_clock_of_twelve_hours() {
    let cells = [
        "12/25/2026 2:03:05 PM",
        "12/25/2026 02:03:05.000 pm",
        "12/25/2026, 2:03:05\u{202f}p.m.",
        "12/25/2026 12:00 AM",
        "12/25/2026 12:00PM",
        "12/25/2026 2:03:05 PM +00:00",
        "12/25/2026 13:00 PM",
        "12/25/2026 0:30 AM",
    ];
    let table = dates(&cells, DateForm::MonthFirst, None);
    let midnight = AT - (14 * 3600 + 3 * 60 + 5);
    let expected = [AT, AT, AT, midnight, midnight + 12 * 3600, AT].map(|seconds| (seconds * 1_000_000_000).to_string());
    assert_eq!(table.columns[0][..6], expected);
    assert_eq!(table.columns[0][6..], ["none", "none"]);
    let report = table.end.expect("read");
    assert_eq!((report.refused.get(), report.without_zone.get()), (2, 5));
}

#[test]
fn zones_are_kept_and_a_date_without_one_is_counted() {
    let cells = [
        "2026-12-25T14:03:05Z",
        "2026-12-25 14:03:05 UTC",
        "2026-12-25 15:03:05+0100",
        "2026-12-25 15:03:05 +01",
        "2026-12-25 9:03:05,000-05:00",
        "2026-12-25 15:03:05",
    ];
    let at = (AT * 1_000_000_000).to_string();
    let table = dates(&cells, DateForm::Iso, Some(UtcOffset::new(60)));
    assert_eq!(table.columns[0], vec![at; 6]);
    assert_eq!(table.end.map(|report| report.without_zone.get()), Ok(1));
    let wrong = [
        "2026-12-25 14:03:60",
        "2026-12-25 14:03 +01:75",
        "2026-12-25 14:03:05.0000000001",
        "2026-12-25 14:03 CET",
        "2026-+1-05",
    ];
    assert_eq!(dates(&wrong, DateForm::Iso, None).columns[0], ["none"; 5]);
}

#[test]
fn a_guess_says_that_the_zone_is_not_known() {
    let table = guessed("at,v\n2026-12-25 14:03,1\n2026-12-26,2\n");
    assert_eq!(table.choices.utc_offset, None);
    assert_eq!(table.why.columns[0].kind.text, "all 2 values in the first lines are dates, without a zone");
    let table = guessed("at,v\n2026-12-25 14:03Z,1\n2026-12-26,2\n");
    assert_eq!(
        table.why.columns[0].kind.text,
        "all 2 values in the first lines are dates, 1 of them without a zone"
    );
}

#[test]
fn a_date_with_two_readings_says_both() {
    let kind = |text: &str| {
        let table = guessed(text);
        (
            table.choices.columns[0].kind,
            table.why.columns[0].kind.sure,
            table.why.columns[0].kind.other.clone(),
        )
    };
    let (day, month) = (Kind::Date(DateForm::DayFirst), Kind::Date(DateForm::MonthFirst));
    let other = |text: &str| Some(text.to_owned());
    assert_eq!(
        kind("05/04/2026,1\n06/04/2026,2\n"),
        (day, Sureness::Open, other("\"05/04/2026\" is 4 May 2026 with the month first"))
    );
    // points: the day is first; a clock of 12 hours: the month
    assert_eq!(kind("05.04.2026,1\n06.04.2026,2\n").1, Sureness::Likely);
    let twelve = kind("05/04/2026 2:03 PM,1\n06/04/2026 2:04 PM,2\n");
    assert_eq!((twelve.0, twelve.2), (month, other("\"05/04/2026 2:03 PM\" is 5 Apr 2026 with the day first")));
    // one day past the 12th decides
    assert_eq!(kind("05/04/2026,1\n04/25/2026,2\n"), (month, Sureness::Sure, None));
}

#[test]
fn counts_since_1970_are_dates_where_the_name_says_time() {
    let text = "unix_time,v\n1798207385.25,1\n1798207386,2\n";
    let table = guessed(text);
    assert_eq!(table.choices.columns[0].kind, Kind::Date(DateForm::UnixSeconds));
    let why = &table.why.columns[0].kind;
    assert_eq!(why.to_string(), "the values are seconds since 1970, the first on 25 Dec 2026, or: plain numbers");
    let read = read([text.as_bytes()], &table.choices);
    assert_eq!(read.columns[0], ["1798207385250000000", "1798207386000000000"]);
    assert_eq!(read.end.map(|report| report.without_zone.get()), Ok(0));

    let table = guessed("Timestamp (ms);v\n1798207385250,125;1\n");
    assert_eq!(table.choices.columns[0].kind, Kind::Date(DateForm::UnixMillis));
    assert_eq!(table.times.map(|times| times.column.get()), Some(0));

    // a frequency may be such a number too
    let table = guessed("f,v\n1798207385,1\n1798207386,2\n");
    let why = &table.why.columns[0].kind;
    assert_eq!((table.choices.columns[0].kind, why.sure), (Kind::Number, Sureness::Open));
    assert_eq!(why.other.as_deref(), Some("seconds since 1970, the first on 25 Dec 2026"));
    assert_eq!(guessed("f (Hz),v\n1798207385,1\n").why.columns[0].kind.other, None);
}

#[test]
fn a_count_since_1970_is_exact_or_refused() {
    let cells = [
        "1798207385.123456789",
        "-1.5",
        "1798207385.1234567891",
        "1.798e9",
        "99999999999",
        "abc",
    ];
    let table = dates(&cells, DateForm::UnixSeconds, None);
    assert_eq!(table.columns[0], ["1798207385123456789", "-1500000000", "none", "none", "none", "none"]);
}
