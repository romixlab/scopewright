//! `buckets` and `spectrum` as tables.

use crate::paged::Paged;
use crate::table::{Row, Spacing, Table};
use crate::{Asking, Refusal};
use eventfull_query::{Answer, BucketRow, BucketsAnswer, SpectrumAnswer};
use exact_units::Ratio64;
use serde_json::{Map, Value, json};

/// Buckets of an answer whose question does not say how many, as eventfull has it.
const BUCKETS_USUAL: u64 = 50;

/// The answer to `buckets`: a row a bucket.
pub(crate) fn buckets(asking: &Asking<'_>, args: Map<String, Value>, fields: Option<&[String]>) -> Result<Paged, Refusal> {
    let answer = asking.ask(&args)?;
    let head = object(&answer)?;
    let Answer::Buckets(buckets) = &answer else {
        return Err(Refusal::nothing("no buckets"));
    };
    let asked = args.get("buckets").and_then(Value::as_u64).unwrap_or(BUCKETS_USUAL);
    let cells = |row: &BucketRow| vec![json!(row.count), json!(row.least), json!(row.most), json!(row.mean), json!(row.rms)];
    let mut table = Table {
        columns: ["count", "least", "most", "mean", "rms"].map(str::to_owned).to_vec(),
        rows: buckets.buckets.iter().map(|row| timed(row, cells(row))).collect(),
        spacing: Spacing::Time(step(buckets, asked)),
    };
    table.pick(fields)?;
    Ok(Paged { head, under: "buckets", table })
}

/// The bucket `row` with `cells`.
pub(crate) fn timed(row: &BucketRow, cells: Vec<Value>) -> Row {
    Row { at: row.start, text: row.at.clone(), cells, ..Row::default() }
}

/// The exact length of one of `asked` buckets, which are as many as the range has ticks at most.
pub(crate) fn step(buckets: &BucketsAnswer, asked: u64) -> Option<Ratio64> {
    let (start, end) = (buckets.range.start?, buckets.range.end?);
    let ticks = u64::try_from(end.checked_sub(start)?).ok()?;
    Ratio64::new(ticks, asked.min(ticks))
}

/// The answer to `spectrum`: its peaks as columns, which `fields` pick, and a row a band.
pub(crate) fn spectrum(asking: &Asking<'_>, args: Map<String, Value>, fields: Option<&[String]>) -> Result<Paged, Refusal> {
    let answer = asking.ask(&args)?;
    let mut head = object(&answer)?;
    let Answer::Spectrum(spectrum) = &answer else {
        return Err(Refusal::nothing("no spectrum"));
    };
    let peak = spectrum.peaks.iter().map(|peak| Row {
        cells: vec![json!(peak.frequency), json!(peak.rms), json!(peak.level), json!(peak.over_floor)],
        ..Row::default()
    });
    let mut peaks = Table {
        columns: ["frequency", "rms", "level", "over_floor"].map(str::to_owned).to_vec(),
        rows: peak.collect(),
        spacing: Spacing::Time(None),
    };
    peaks.pick(fields)?;
    let rows: Vec<Value> = peaks.rows.into_iter().map(|row| Value::Array(row.cells)).collect();
    head.insert("peaks".to_owned(), json!({ "columns": peaks.columns, "rows": rows }));
    let (from, width) = bands(spectrum);
    let level = spectrum.bands.iter().map(|band| Row { cells: vec![json!(band.rms)], ..Row::default() });
    let table = Table {
        columns: vec!["rms".to_owned()],
        rows: level.collect(),
        spacing: Spacing::Band { from, width },
    };
    Ok(Paged { head, under: "bands", table })
}

/// The hertz where the bands of `spectrum` start, and the width of each. Their edges lie on the bin below.
pub(crate) fn bands(spectrum: &SpectrumAnswer) -> (f64, f64) {
    let (Some(first), Some(last)) = (spectrum.bands.first(), spectrum.bands.last()) else {
        return (0.0, 0.0);
    };
    let count = u32::try_from(spectrum.bands.len()).map_or(f64::INFINITY, f64::from);
    (first.from, (last.to - first.from) / count)
}

/// `answer` as an object.
fn object(answer: &Answer) -> Result<Map<String, Value>, Refusal> {
    match serde_json::to_value(answer)? {
        Value::Object(answer) => Ok(answer),
        _ => Err(Refusal::nothing("an answer that is no object")),
    }
}
