//! `_Tracks`: the tracks of a program in the running app, as `scopewright/_live.py` calls them. Every call releases the
//! interpreter, so one that waits holds up no other thread.

use crate::quantity::quantity_of;
use crate::told::{raised, refused};
use core::num::NonZeroU16;
use numpy::PyReadonlyArray1;
use pyo3::prelude::*;
use sw_api_types::WallTime;
use sw_client::Options;
use sw_own_tracks::{LogError, Mode, OpenError, OwnTracks, Samples, Unit, Value};
use ww_quantity::{DynQuantity, float_number, parse_quantity};
use ww_si::{Hertz, Millis, Nanos};

/// The tracks of a program.
#[pyclass(frozen, module = "scopewright", name = "_Tracks")]
pub(crate) struct Tracks {
    of: OwnTracks,
}

#[pymethods]
impl Tracks {
    /// Connects as `name`. With `wait_ms` a call waits that long for the app, without it drops what the app does not take.
    #[new]
    #[pyo3(signature = (name, version, project, wait_ms))]
    // spirit-level: allow(exact-units-quantity) Python gives an int, its unit in the name
    fn new(py: Python<'_>, name: &str, version: &str, project: Option<&str>, wait_ms: Option<u32>) -> PyResult<Self> {
        let mut options = Options::new(name).version(version);
        if let Some(project) = project {
            options = options.project(project);
        }
        let mode = wait_ms.map_or(Mode::Live, |wait| Mode::Record { wait: Millis::new(wait) });
        let of = py.detach(|| OwnTracks::open(&options, mode)).map_err(|error| not_open(py, &error))?;
        Ok(Self { of })
    }

    /// Puts each value, a float, a text or a quantity, on the track of its name, all at `at_ns` or now.
    // spirit-level: allow(exact-units-quantity) Python gives an int, its unit in the name
    fn log(&self, py: Python<'_>, values: Vec<(String, Bound<'_, PyAny>)>, at_ns: Option<i64>) -> PyResult<()> {
        let values = values.iter().map(|(name, value)| Ok((name.as_str(), value_of(value)?)));
        let values = values.collect::<PyResult<Vec<_>>>()?;
        self.done(py, |of| of.log_all(values, at_ns.map(wall)))
    }

    /// Puts each of `values` on the track `name`, at its time in `times_ns`, which only rise.
    fn log_at(
        &self,
        py: Python<'_>,
        name: &str,
        values: PyReadonlyArray1<'_, f64>,
        unit: Option<&str>,
        times_ns: PyReadonlyArray1<'_, i64>,
    ) -> PyResult<()> {
        let (values, times) = (values.as_slice()?.to_vec(), times_ns.as_slice()?.to_vec());
        let one = unit.map(|unit| one_of(py, unit)).transpose()?;
        self.done(py, |of| {
            for (number, at) in values.into_iter().zip(times) {
                of.log(name, number_of(number, one.as_ref())?, Some(wall(at)))?;
            }
            Ok(())
        })
    }

    /// Puts `values` on the track `name` as samples. `pace` is the rate in Hz and the channels, whose samples take turns.
    // spirit-level: allow(exact-units-quantity) Python gives an int, its unit in the name
    fn log_samples(
        &self,
        py: Python<'_>,
        name: &str,
        values: PyReadonlyArray1<'_, f64>,
        unit: Option<&str>,
        pace: (f64, u16),
        at_ns: Option<i64>,
    ) -> PyResult<()> {
        let (rate_hz, channels) = pace;
        let unit = Unit::read(unit.unwrap_or_default()).map_err(|error| not_logged(py, &error))?;
        let channels = NonZeroU16::new(channels).ok_or_else(|| refused(py, "samples have at least one channel"))?;
        let samples = Samples {
            values: values.as_slice()?.to_vec(),
            unit,
            rate: Hertz::base(rate_hz),
            channels,
        };
        self.done(py, |of| of.log_samples(name, samples, at_ns.map(wall)))
    }

    /// Puts the line `text` on the track `name`, or on `log`.
    // spirit-level: allow(exact-units-quantity) Python gives an int, its unit in the name
    fn line(&self, py: Python<'_>, name: Option<&str>, text: String, at_ns: Option<i64>) -> PyResult<()> {
        self.done(py, |of| of.line(name, text, at_ns.map(wall)))
    }

    /// How many values were dropped.
    #[getter]
    fn dropped(&self) -> u64 {
        self.of.dropped().get()
    }

    /// Why values were dropped, the last time any were.
    #[getter]
    fn trouble(&self) -> Option<String> {
        self.of.trouble()
    }

    /// Whether the app takes values now.
    #[getter]
    fn connected(&self) -> bool {
        self.of.is_connected()
    }

    /// Waits until nothing waits any more, at most `limit_ms`: whether all of it arrived.
    // spirit-level: allow(exact-units-quantity) Python gives an int, its unit in the name
    fn flush(&self, py: Python<'_>, limit_ms: u32) -> bool {
        py.detach(|| self.of.flush(Millis::new(limit_ms)))
    }

    /// Sends what waits, at most for `limit_ms`, and ends the connection: whether all of it arrived.
    // spirit-level: allow(exact-units-quantity) Python gives an int, its unit in the name
    fn close(&self, py: Python<'_>, limit_ms: u32) -> bool {
        py.detach(|| self.of.close(Millis::new(limit_ms)))
    }
}

impl Tracks {
    /// Runs `call` with the interpreter released, its error as Python's.
    fn done(&self, py: Python<'_>, call: impl FnOnce(&OwnTracks) -> Result<(), LogError> + Send) -> PyResult<()> {
        py.detach(|| call(&self.of)).map_err(|error| not_logged(py, &error))
    }
}

/// `at`, nanoseconds since 1970, as a time of the calendar.
// spirit-level: allow(exact-units-quantity) Python writes the time as an int, its unit in the name of the argument
fn wall(at: i64) -> WallTime {
    WallTime::new(Nanos::new(at))
}

/// A value as the program wrote it.
fn value_of(value: &Bound<'_, PyAny>) -> PyResult<Value> {
    if let Some(quantity) = quantity_of(value)? {
        return Ok(Value::Quantity(Box::new(quantity)));
    }
    if let Ok(text) = value.extract::<String>() {
        return Ok(Value::Text(text));
    }
    Ok(Value::Number(value.extract()?))
}

/// One of the unit `text`.
fn one_of(py: Python<'_>, text: &str) -> PyResult<DynQuantity> {
    parse_quantity(&format!("1 {text}"), None).map_err(|why| refused(py, &why))
}

/// `number` of the unit of `one`; a plain one without it.
fn number_of(number: f64, one: Option<&DynQuantity>) -> Result<Value, LogError> {
    let Some(one) = one else { return Ok(Value::Number(number)) };
    let scaled = one.checked_scale(&float_number(number));
    scaled.map(|of| Value::Quantity(Box::new(of))).map_err(|_a_point| LogError::NoUnit(one.symbol()))
}

fn not_open(py: Python<'_>, error: &OpenError) -> PyErr {
    raised(py, "NotConnectedError", &error.to_string())
}

fn not_logged(py: Python<'_>, error: &LogError) -> PyErr {
    let class = match error {
        LogError::Waited(_) => "WaitedError",
        LogError::Lost(_) => "LostError",
        _ => "RefusedError",
    };
    raised(py, class, &error.to_string())
}
