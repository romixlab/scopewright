//! The span of an export: one a view has, runs of the track picked from a list, or times typed.

use crate::request::{ExportSource, RunChoice, ViewSpans};
use egui::Ui;
use sw_api_types::ww_si::units::Second;
use sw_api_types::ww_si::{Fixed, MaybeNan, Nanos, prefix};
use sw_api_types::{SessionTime, TimeRange};
use ve_theme::Tone;
use ve_theme::props::{ListRow, ListView, PropertyRow, ScalarField, Segmented, hint, notice};

/// A time as a field holds it.
type Seconds = Fixed<Second, prefix::One, f64, MaybeNan>;

/// Nanoseconds in a second.
const PER_S: f64 = 1e9;
/// Decimals of a time in seconds: to the microsecond.
const DECIMALS: usize = 6;
/// Half of the last decimal shown: a field left as it was shown changed nothing.
const SAME: f64 = 5e-7;
/// Width of a time's field, in points.
const TIME_WIDTH: f32 = 150.0;
/// Height of the list of runs, past which it scrolls, in points.
const RUNS_HEIGHT: f32 = 132.0;
/// The latest time a field takes, in seconds: what the session's clock holds.
const TIME_MAX: f64 = 9.0e9;
/// Why no run can be picked.
const NO_RUNS: &str = "Nothing is recorded on this track yet";

/// A way to say the span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Selection,
    Visible,
    All,
    Runs,
    Between,
}

/// The span chosen.
pub(crate) struct SpanPick {
    choice: Choice,
    /// The first and the last run picked, as places in the list.
    runs: (usize, usize),
    /// The times typed, of the session.
    typed: [Seconds; 2],
}

impl SpanPick {
    /// The selection where there is one, else all of the track.
    pub(crate) fn new(spans: &ViewSpans) -> Self {
        let choice = if spans.selection.is_ok() { Choice::Selection } else { Choice::All };
        Self { choice, runs: (0, 0), typed: [Seconds::bounded(0.0); 2] }
    }

    /// The span exported of `source`, `None` for all there is, as of a table; why there is none.
    pub(crate) fn span(&self, source: &ExportSource, spans: &ViewSpans) -> Result<Option<TimeRange>, String> {
        if source.table_path().is_some() {
            return Ok(None);
        }
        let Some(span) = self.chosen(source, spans)? else {
            return if source.runs.is_empty() {
                Err(NO_RUNS.to_owned())
            } else {
                Ok(None)
            };
        };
        let holds = |run: &RunChoice| run.span.start <= span.end && span.start <= run.span.end;
        if source.runs.iter().any(holds) {
            Ok(Some(span))
        } else {
            Err(format!("Nothing is recorded on this track in {}", words(span)))
        }
    }

    /// The span in full, for a picture and for the fields: that of all the runs for all there is.
    pub(crate) fn whole(&self, source: &ExportSource, spans: &ViewSpans) -> Result<TimeRange, String> {
        self.span(source, spans)?.or_else(|| source.hull()).ok_or_else(|| NO_RUNS.to_owned())
    }

    /// The span in full of a picture that covers `extent`, which is more than the track.
    pub(crate) fn within(&self, extent: TimeRange, source: &ExportSource, spans: &ViewSpans) -> Result<TimeRange, String> {
        let span = self.chosen(source, spans)?.unwrap_or(extent);
        if extent.start <= span.end && span.start <= extent.end {
            Ok(span)
        } else {
            Err(format!("Nothing is recorded in {}", words(span)))
        }
    }

    /// The span as chosen, `None` for all there is; why it cannot be taken.
    fn chosen(&self, source: &ExportSource, spans: &ViewSpans) -> Result<Option<TimeRange>, String> {
        Ok(Some(match self.choice {
            Choice::All => return Ok(None),
            Choice::Selection => spans.selection.clone()?,
            Choice::Visible => spans.visible.clone()?,
            Choice::Runs => self.picked(&source.runs).ok_or_else(|| NO_RUNS.to_owned())?,
            Choice::Between => typed(self.typed)?,
        }))
    }

    /// From the first run picked to the last.
    fn picked(&self, runs: &[RunChoice]) -> Option<TimeRange> {
        let picked = runs.get(self.runs.0..=self.runs.1.min(runs.len().checked_sub(1)?))?;
        let spans = picked.iter().map(|run| run.span);
        spans.reduce(|all, span| TimeRange { start: all.start.min(span.start), end: all.end.max(span.end) })
    }

    /// The source is another one: runs picked of the last are none of it.
    pub(crate) fn source_changed(&mut self) {
        self.runs = (0, 0);
    }

    /// The choices, the runs to pick and the times, which stay editable: a time typed is a span of its own.
    /// `extent` is what a picture covers where that is more than the track; `no_span` why it takes no span.
    pub(crate) fn ui(
        &mut self,
        ui: &mut Ui,
        (source, spans): (&ExportSource, &ViewSpans),
        (no_span, extent): (Option<&str>, Option<TimeRange>),
    ) {
        // a table is no recording over time: it is written whole
        if source.table_path().is_some() {
            return;
        }
        let why = |own: Option<String>| no_span.map(str::to_owned).or(own);
        let before = self.choice;
        PropertyRow::new("Span").tooltip("How much of it is exported").inline().show(ui, |ui| {
            Segmented::new(&mut self.choice)
                .id_salt("sw_export_ui.span")
                .item_if(Choice::Selection, "Selection", spans.about_selection, why(spans.selection.as_ref().err().cloned()))
                .item_if(
                    Choice::Visible,
                    "Visible",
                    "What the timeline shows now",
                    why(spans.visible.as_ref().err().cloned()),
                )
                .item_if(Choice::All, "All", "From the first recording of the track to the end of the last", why(None))
                .item_if(
                    Choice::Runs,
                    "Run",
                    "One recording or file on the track, or several in a row",
                    why(source.runs.is_empty().then(|| NO_RUNS.to_owned())),
                )
                .item_if(Choice::Between, "From–To", "The two times below", why(None))
                .show(ui);
        });
        if self.choice == Choice::Runs && before != Choice::Runs {
            self.runs = first_seen(&source.runs, spans);
        }
        if no_span.is_some() {
            return;
        }
        if self.choice == Choice::Runs {
            self.runs_ui(ui, &source.runs);
        }
        let whole = match extent {
            Some(extent) => self.within(extent, source, spans),
            None => self.whole(source, spans),
        };
        self.times_ui(ui, whole.as_ref().ok().copied());
        if let Err(why) = whole {
            notice(ui, Tone::Warn, why);
        }
    }

    /// The runs by number, start, length and name.
    fn runs_ui(&mut self, ui: &mut Ui, runs: &[RunChoice]) {
        ListView::new("sw_export_ui.runs").max_height(RUNS_HEIGHT).show(ui, |list| {
            for (at, run) in runs.iter().enumerate() {
                let name = run.name.as_deref().unwrap_or("recording");
                let row = ListRow::new(format!("Run {}, {name}", at + 1))
                    .selected((self.runs.0..=self.runs.1).contains(&at))
                    .trail(format!("{}, {}", at_words(run.span.start), length_words(run.span)))
                    .tooltip(
                        "When it starts in session time, and how long it is. A click takes this run, a click with Shift all up to it.",
                    );
                let clicked = list.row(row).clicked();
                if clicked && list.ui().input(|input| input.modifiers.shift) {
                    self.runs = (self.runs.0.min(at), self.runs.1.max(at));
                } else if clicked {
                    self.runs = (at, at);
                }
            }
        });
        if runs.len() > 1 {
            hint(ui, "A click takes a run; Shift and a click take all up to it.");
        }
    }

    /// The two times of `whole`, the span chosen.
    fn times_ui(&mut self, ui: &mut Ui, whole: Option<TimeRange>) {
        let shown = match whole {
            Some(whole) if self.choice != Choice::Between => seconds(whole),
            _ => self.typed,
        };
        let shown = shown.map(Seconds::get);
        let mut times = shown;
        PropertyRow::new("From, to").tooltip("The span in seconds of session time").inline().show(ui, |ui| {
            let [from, to] = &mut times;
            for (value, name, about) in as_read(ui, [(from, "from", "Where it starts"), (to, "to", "Where it ends")]) {
                let field = ScalarField::new(value).unit("s").decimals(DECIMALS).speed(0.01).range(-TIME_MAX..=TIME_MAX);
                let about = format!("{about}, in seconds of session time. A time typed here takes the place of the choice above.");
                ui.add(field.width(TIME_WIDTH).tooltip(about).id_salt(("sw_export_ui.span", name)));
            }
        });
        if times.iter().zip(&shown).any(|(now, was)| (now - was).abs() > SAME) {
            (self.choice, self.typed) = (Choice::Between, times.map(Seconds::bounded));
        } else if self.choice != Choice::Between {
            // From–To starts with what is chosen now
            self.typed = shown.map(Seconds::bounded);
        }
    }
}

/// `fields` in the order `ui` adds them, so that they stand from left to right as given: a row's controls are added from
/// its right end.
pub(crate) fn as_read<T>(ui: &Ui, mut fields: [T; 2]) -> [T; 2] {
    if ui.layout().prefer_right_to_left() {
        fields.reverse();
    }
    fields
}

/// The first of `runs` that the timeline shows, else the first.
fn first_seen(runs: &[RunChoice], spans: &ViewSpans) -> (usize, usize) {
    let seen = spans.visible.as_ref().ok();
    let at = seen.and_then(|seen| runs.iter().position(|run| run.span.start < seen.end && seen.start < run.span.end));
    let at = at.unwrap_or(0);
    (at, at)
}

/// `span` in seconds.
#[expect(clippy::cast_precision_loss, reason = "shown to the microsecond")]
fn seconds(span: TimeRange) -> [Seconds; 2] {
    [span.start, span.end].map(|at| Seconds::bounded(at.raw() as f64 / PER_S))
}

/// The span between two times in seconds.
fn typed([from, to]: [Seconds; 2]) -> Result<TimeRange, String> {
    let time = |at: Seconds| SessionTime::new(Nanos::new((at.get() * PER_S).round() as i64));
    if from.get() < to.get() {
        Ok(TimeRange { start: time(from), end: time(to) })
    } else {
        Err("The span ends before it starts: give a later time to end at".to_owned())
    }
}

/// `at` in seconds of session time.
fn at_words(at: SessionTime) -> String {
    let [at, _] = seconds(TimeRange { start: at, end: at }).map(Seconds::get);
    format!("{at:.3} s")
}

/// How long `span` is.
fn length_words(span: TimeRange) -> String {
    let [from, to] = seconds(span).map(Seconds::get);
    let length = to - from;
    match length {
        1.0.. => format!("{length:.3} s long"),
        1e-3.. => format!("{:.3} ms long", length * 1e3),
        _ => format!("{:.3} µs long", length * 1e6),
    }
}

/// `span` in seconds of session time, "3.000–5.000 s": to the microsecond where it is shorter than a second.
pub(crate) fn words(span: TimeRange) -> String {
    let [from, to] = seconds(span).map(Seconds::get);
    let decimals = if to - from < 1.0 { DECIMALS } else { 3 };
    format!("{from:.decimals$}–{to:.decimals$} s")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(from: i64, to: i64) -> TimeRange {
        let at = |s: i64| SessionTime::new(Nanos::new(s * 1_000_000_000));
        TimeRange { start: at(from), end: at(to) }
    }

    /// A track of three runs, and a view that shows the second and selects nothing.
    fn bench() -> (ExportSource, ViewSpans) {
        let runs = [(0, 2), (10, 14), (20, 21)].map(|(from, to)| RunChoice { name: None, span: span(from, to) });
        let source = ExportSource {
            name: "Hall".to_owned(),
            whats: Vec::new(),
            channels: Vec::new(),
            is_sound: false,
            sounds: Vec::new(),
            runs: runs.to_vec(),
        };
        let spans = ViewSpans {
            selection: Err("nothing".to_owned()),
            about_selection: "",
            visible: Ok(span(9, 15)),
        };
        (source, spans)
    }

    #[test]
    fn all_is_taken_first_where_nothing_is_selected() {
        let (source, mut spans) = bench();
        let pick = SpanPick::new(&spans);
        assert_eq!(pick.span(&source, &spans), Ok(None));
        assert_eq!(pick.whole(&source, &spans), Ok(span(0, 21)));
        spans.selection = Ok(span(1, 12));
        assert_eq!(SpanPick::new(&spans).span(&source, &spans), Ok(Some(span(1, 12))));
    }

    #[test]
    fn runs_in_a_row_are_taken_from_the_first_start_to_the_last_end() {
        let (source, spans) = bench();
        assert_eq!(first_seen(&source.runs, &spans), (1, 1), "the run the timeline shows");
        let pick = SpanPick {
            choice: Choice::Runs,
            runs: (1, 2),
            typed: [Seconds::bounded(0.0); 2],
        };
        assert_eq!(pick.span(&source, &spans), Ok(Some(span(10, 21))));
    }

    #[test]
    fn a_span_without_a_recording_says_so() {
        let (source, spans) = bench();
        let pick = |typed: [f64; 2]| SpanPick {
            choice: Choice::Between,
            runs: (0, 0),
            typed: typed.map(Seconds::bounded),
        };
        let why = pick([5.0, 6.0]).span(&source, &spans).expect_err("a gap");
        assert_eq!(why, "Nothing is recorded on this track in 5.000–6.000 s");
        assert!(pick([6.0, 5.0]).span(&source, &spans).is_err());
        assert_eq!(pick([1.0, 11.0]).span(&source, &spans), Ok(Some(span(1, 11))));
    }

    #[test]
    fn a_track_without_a_run_has_nothing_to_export() {
        let (mut source, spans) = bench();
        source.runs.clear();
        assert_eq!(SpanPick::new(&spans).span(&source, &spans), Err(NO_RUNS.to_owned()));
    }
}
