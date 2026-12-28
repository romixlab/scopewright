//! The question `tones`: time and frequency in one small table.
//!
//! eventfull cuts the range into equal steps (`buckets`) and gives the spectrum of each one.

use crate::paged::Paged;
use crate::shapes::{bands, step, timed};
use crate::table::{Row, Spacing, Table};
use crate::{Asking, Refusal};
use eventfull_query::{Answer, ArgKind, BucketsAnswer, QueryError, SpectrumAnswer};
use serde_json::{Map, Value, json};

/// Its name.
pub(crate) const NAME: &str = "tones";

/// What it answers.
pub(crate) const ABOUT: &str = "Time and frequency of samples: per step of time the strongest tone and the level in a few bands";

/// Its arguments beside those of `buckets`: the name, what it takes and what it says.
pub(crate) const ARGS: [(&str, ArgKind, &str); 3] = [
    ("steps", ArgKind::Number, "How many steps of time, 20 unless given, 200 at most"),
    ("bands", ArgKind::Number, "How many bands of one width, 4 unless given, 16 at most"),
    ("fft", ArgKind::Number, "Samples of a frame, a power of two; as fits a step unless given"),
];

/// Steps and bands unless the question says how many, and the most.
const STEPS: (u64, u64) = (20, 200);
const BANDS: (u64, u64) = (4, 16);

/// Its columns.
const COLUMNS: [&str; 5] = ["tone", "tone_rms", "over_floor", "rms", "bands"];

/// The answer to `tones`: a row a step.
pub(crate) fn answer(asking: &Asking<'_>, mut args: Map<String, Value>, fields: Option<&[String]>) -> Result<Paged, Refusal> {
    let steps = count(&mut args, "steps", STEPS)?;
    let bands_asked = count(&mut args, "bands", BANDS)?;
    let fft = args.remove("fft").unwrap_or_default();
    let mut of_step = args.clone();
    args.insert("question".to_owned(), json!("buckets"));
    args.insert("buckets".to_owned(), json!(steps));
    let Answer::Buckets(shape) = asking.ask(&args)? else {
        return Err(Refusal::nothing("no steps of time"));
    };
    if shape.of != "samples" {
        return Err(Refusal::nothing("a tone needs samples; this track holds items"));
    }
    for (name, value) in [
        ("question", json!("spectrum")),
        ("peaks", json!(1)),
        ("bands", json!(bands_asked)),
        ("fft", fft),
    ] {
        of_step.insert(name.to_owned(), value);
    }
    let mut found = Found::default();
    let mut rows = Vec::with_capacity(shape.buckets.len());
    for (nth, row) in shape.buckets.iter().enumerate() {
        let end = shape.buckets.get(nth + 1).map_or(shape.range.end, |next| next.start);
        let spectrum = found.of(asking, &mut of_step, (row.start, end))?;
        rows.push(timed(row, cells(spectrum.as_ref(), row.rms)));
    }
    found.paged((&shape, steps), rows, fields)
}

/// The cells of a step whose level is `rms`: nothing of its tones where it has no spectrum.
fn cells(spectrum: Option<&SpectrumAnswer>, rms: Option<f64>) -> Vec<Value> {
    let tone = spectrum.and_then(|spectrum| spectrum.peaks.first());
    let bands = spectrum.map(|spectrum| spectrum.bands.iter().map(|band| band.rms).collect::<Vec<f64>>());
    vec![
        json!(tone.map(|tone| tone.frequency)),
        json!(tone.map(|tone| tone.rms)),
        json!(tone.and_then(|tone| tone.over_floor)),
        json!(rms),
        json!(bands),
    ]
}

/// What the spectra of the steps say together.
#[derive(Default)]
struct Found {
    /// The first one: its bands are those of all.
    first: Option<SpectrumAnswer>,
    /// Why the last step without a spectrum has none.
    lacking: Option<String>,
    /// Steps without one.
    without: usize,
    /// Whether a step holds more samples than one spectrum reads.
    is_cut: bool,
}

impl Found {
    /// The spectrum of the step from the first tick to the second; none where it has too few samples.
    fn of(
        &mut self,
        asking: &Asking<'_>,
        args: &mut Map<String, Value>,
        (start, end): (Option<i64>, Option<i64>),
    ) -> Result<Option<SpectrumAnswer>, Refusal> {
        let (Some(start), Some(end)) = (start, end) else {
            return Err(Refusal::nothing("the clock asked for has no time for a step"));
        };
        args.insert("from".to_owned(), json!(start.to_string()));
        args.insert("to".to_owned(), json!(end.to_string()));
        match asking.ask(args) {
            Ok(Answer::Spectrum(spectrum)) => {
                self.is_cut |= spectrum.cut_at.is_some();
                self.first.get_or_insert_with(|| spectrum.clone());
                Ok(Some(spectrum))
            }
            Ok(_) => Ok(None),
            Err(Refusal::Query(QueryError::Nothing(why))) => {
                self.without += 1;
                self.lacking = Some(why);
                Ok(None)
            }
            Err(refused) => Err(refused),
        }
    }

    /// The answer with `rows`, the steps of `shape`, of which `steps` were asked for.
    fn paged(self, (shape, steps): (&BucketsAnswer, u64), rows: Vec<Row>, fields: Option<&[String]>) -> Result<Paged, Refusal> {
        let Some(first) = &self.first else {
            let why = self.lacking.unwrap_or_else(|| "the range has no samples".to_owned());
            return Err(Refusal::nothing(format!("no step has a spectrum: {why}")));
        };
        let mut trouble = shape.trouble.clone();
        if let Some(why) = self.lacking {
            trouble.push(format!("{} steps have no spectrum: {why}.", self.without));
        }
        if self.is_cut {
            trouble.push("A step holds more samples than one spectrum reads: ask for more steps.".to_owned());
        }
        let (from, width) = bands(first);
        let head = [
            ("answer", json!(NAME)),
            ("track", json!({ "id": shape.track.id, "name": shape.track.name })),
            ("field", json!(shape.field)),
            ("unit", json!(shape.unit)),
            ("clock", json!(shape.clock)),
            ("fft", json!(first.fft)),
            ("bin", json!(first.step)),
            ("bands", json!({ "from": from, "width": width })),
            ("steps", Value::Null),
            ("cut_at", json!(shape.cut_at)),
            ("trouble", json!(trouble)),
        ];
        let mut table = Table {
            columns: COLUMNS.map(str::to_owned).to_vec(),
            rows,
            spacing: Spacing::Time(step(shape, steps)),
        };
        table.pick(fields)?;
        let head = head.into_iter().map(|(name, value)| (name.to_owned(), value)).collect();
        Ok(Paged { head, under: "steps", table })
    }
}

/// The count `name` in `args`, taken out of them: `usual` unless given, `most` at most.
fn count(args: &mut Map<String, Value>, name: &'static str, (usual, most): (u64, u64)) -> Result<u64, Refusal> {
    match args.remove(name) {
        None | Some(Value::Null) => Ok(usual),
        Some(count) => {
            let count = count.as_u64().filter(|count| (1..=most).contains(count));
            count.ok_or_else(|| Refusal::argument(name, format!("it is 1 to {most}")))
        }
    }
}
