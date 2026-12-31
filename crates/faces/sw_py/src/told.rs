//! What Python is told beside the data: errors, warnings, gaps and notes; and the times it writes.

use crate::quantity::quantity_of;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyDelta, PyDict};
use std::io;
use sw_project_reader::{ErrorKind, NoteKind, ProjectError, Span, nanos_of_number, nanos_of_text};
use ww_quantity::{DynQuantity, DynUnit, same_quantity};
use ww_si::Nanos;

/// The module with the exceptions and warnings: classes with two bases, which only Python itself can define.
const ERRORS: &str = "scopewright._errors";
/// Nanoseconds a microsecond.
const NANOS_A_MICRO: i128 = 1_000;
/// Microseconds a second.
const MICROS_A_SECOND: i128 = 1_000_000;
/// Seconds a day.
const SECONDS_A_DAY: i128 = 86_400;

/// A stretch nothing was recorded over.
#[pyclass(frozen, get_all, module = "scopewright", skip_from_py_object)]
#[derive(Clone)]
pub(crate) struct Gap {
    // spirit-level: allow(exact-units-plain-number) Python reads the field as an int
    index: u64,
    // spirit-level: allow(exact-units-quantity) Python reads the field as an int, its unit in the name
    start_ns: i64,
    // spirit-level: allow(exact-units-quantity) Python reads the field as an int, its unit in the name
    duration_ns: i64,
}

#[pymethods]
impl Gap {
    fn __repr__(&self) -> String {
        let Self { index, start_ns, duration_ns } = self;
        format!("Gap(index={index}, start_ns={start_ns}, duration_ns={duration_ns})")
    }
}

/// Something to know of what was read.
#[pyclass(frozen, get_all, module = "scopewright", skip_from_py_object)]
#[derive(Clone)]
pub(crate) struct Note {
    kind: &'static str,
    text: String,
}

#[pymethods]
impl Note {
    fn __repr__(&self) -> String {
        format!("Note({:?}, {:?})", self.kind, self.text)
    }

    fn __str__(&self) -> &str {
        &self.text
    }
}

pub(crate) fn gaps(gaps: &[sw_project_reader::Gap]) -> Vec<Gap> {
    let gap = |gap: &sw_project_reader::Gap| Gap {
        index: gap.index.get(),
        start_ns: gap.start.get(),
        duration_ns: gap.duration.get(),
    };
    gaps.iter().map(gap).collect()
}

pub(crate) fn notes(notes: &[sw_project_reader::Note]) -> Vec<Note> {
    let note = |note: &sw_project_reader::Note| Note { kind: kind_of(note.kind).0, text: note.text.clone() };
    notes.iter().map(note).collect()
}

/// The name of a kind of note, and the class of its warning.
fn kind_of(kind: NoteKind) -> (&'static str, &'static str) {
    match kind {
        NoteKind::Gap => ("gap", "GapWarning"),
        NoteKind::Unfinished => ("unfinished", "UnfinishedWarning"),
        NoteKind::Damage => ("damage", "DamageWarning"),
    }
}

/// Warns the calling line of each of `notes`.
///
/// # Errors
///
/// The warning itself, where the program turned warnings into exceptions.
pub(crate) fn warn(py: Python<'_>, notes: &[sw_project_reader::Note]) -> PyResult<()> {
    for note in notes {
        let class = py.import(ERRORS)?.getattr(kind_of(note.kind).1)?;
        py.import("warnings")?.call_method1("warn", (&note.text, class))?;
    }
    Ok(())
}

/// `error` as the exception of its kind.
pub(crate) fn to_py(py: Python<'_>, error: &ProjectError) -> PyErr {
    let class = match error.kind() {
        ErrorKind::Damaged => "DamagedError",
        ErrorKind::Unfinished => "UnfinishedError",
        ErrorKind::Io(io::ErrorKind::NotFound) => "MissingFileError",
        ErrorKind::Io(_) => "FileReadError",
        ErrorKind::TooMuch => "TooMuchError",
        ErrorKind::Refused => "RefusedError",
        ErrorKind::Unknown => "UnknownNameError",
        ErrorKind::Ambiguous => "AmbiguousNameError",
    };
    raised(py, class, &error.text())
}

/// The exception `class` of the package, which says `text`.
pub(crate) fn raised(py: Python<'_>, class: &str, text: &str) -> PyErr {
    let made = py.import(ERRORS).and_then(|errors| errors.getattr(class)?.call1((text,)));
    made.map_or_else(|failed| failed, PyErr::from_value)
}

/// The exception of a call that does not fit, which says `why`.
pub(crate) fn refused(py: Python<'_>, why: &str) -> PyErr {
    raised(py, "RefusedError", why)
}

/// Runs `read` with the interpreter released, its error as Python's.
///
/// # Errors
///
/// The exception of the error of `read`.
pub(crate) fn released<T: Send>(py: Python<'_>, read: impl FnOnce() -> Result<T, ProjectError> + Send) -> PyResult<T> {
    py.detach(read).map_err(|error| to_py(py, &error))
}

/// The span from `start` to `stop` as a caller writes them.
///
/// # Errors
///
/// What [time] says of either.
pub(crate) fn span(start: Option<&Bound<'_, PyAny>>, stop: Option<&Bound<'_, PyAny>>) -> PyResult<Span> {
    Ok(Span {
        start: start.map(time).transpose()?,
        stop: stop.map(time).transpose()?,
    })
}

/// A time as a caller writes it: seconds, `"2.5 ms"`, a timedelta or a quantity of time of `wire_weaver`.
///
/// # Errors
///
/// `TypeError` for anything else, `RefusedError` for what is no time.
fn time(value: &Bound<'_, PyAny>) -> PyResult<Nanos<i64>> {
    let py = value.py();
    let nanos = if let Ok(text) = value.extract::<String>() {
        nanos_of_text(&text)
    } else if let Ok(delta) = value.cast::<PyDelta>() {
        of_delta(delta)?
    } else if let Some(quantity) = quantity_of(value)? {
        of_own_quantity(&quantity)
    } else if value.hasattr("to_si")? {
        of_quantity(value)?
    } else {
        let wrong = |_not_a_number| PyTypeError::new_err("a time is seconds, a text such as '2.5 ms', a timedelta or a quantity");
        nanos_of_number(value.extract::<f64>().map_err(wrong)?)
    };
    nanos.map_err(|error| to_py(py, &error))
}

/// The time `delta` lasts: Python's error where it has no such fields, the project's where no run is that long.
fn of_delta(delta: &Bound<'_, PyDelta>) -> PyResult<Result<Nanos<i64>, ProjectError>> {
    // read by name: the stable ABI has no fields of a timedelta
    let part = |name: &str| delta.getattr(name)?.extract::<i32>().map(i128::from);
    let seconds = part("days")? * SECONDS_A_DAY + part("seconds")?;
    let micros = seconds * MICROS_A_SECOND + part("microseconds")?;
    let nanos = i64::try_from(micros * NANOS_A_MICRO).map(Nanos::new);
    Ok(nanos.map_err(|error| ProjectError::Refused(format!("{delta} is no time a run has: {error}"))))
}

/// The time `quantity` is; the project's error where it is one of something else.
fn of_own_quantity(quantity: &DynQuantity) -> Result<Nanos<i64>, ProjectError> {
    let is_time = quantity.origin.is_none() && DynUnit::from_name("Second").is_ok_and(|second| same_quantity(&quantity.unit, &second));
    let seconds = quantity.to_si_f64().filter(|_| is_time);
    nanos_of_number(seconds.ok_or_else(|| ProjectError::Refused(format!("{quantity} is no time")))?)
}

/// The time the quantity `value` is, of a `wire_weaver` too old to tell its number and unit: Python's error where it is no
/// quantity, the project's where it is one of something else.
fn of_quantity(value: &Bound<'_, PyAny>) -> PyResult<Result<Nanos<i64>, ProjectError>> {
    let second = PyDict::new(value.py());
    second.set_item("s", 1)?;
    let is_time = value.getattr("dim")?.eq(second)? && value.getattr("origin")?.is_none();
    if !is_time {
        return Ok(Err(ProjectError::Refused(format!("{value} is no time"))));
    }
    Ok(nanos_of_number(value.call_method0("to_si")?.extract()?))
}
