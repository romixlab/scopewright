//! `Samples`: decoded into numpy arrays when they are asked for.

use crate::told::{self, Gap, Note, to_py};
use numpy::{Element, PyArrayDyn, PyArrayMethods as _};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use sw_project_reader::{Number, ProjectError, Scalar};

/// The samples of a span of a track.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct Samples {
    of: sw_project_reader::Samples,
    /// The array of the first `raw`, which every later one gives.
    raw: PyOnceLock<Py<PyAny>>,
}

/// The name of the numpy dtype of `scalar`.
pub(crate) fn dtype_of(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::I8 => "int8",
        Scalar::I16 => "int16",
        Scalar::I32 => "int32",
        Scalar::I64 => "int64",
        Scalar::U8 => "uint8",
        Scalar::U16 => "uint16",
        Scalar::U32 => "uint32",
        Scalar::U64 => "uint64",
        Scalar::F32 => "float32",
        Scalar::F64 => "float64",
        Scalar::Bool => "bool",
    }
}

/// A numpy array of `rows` rows of `len` numbers, or of one row alone, that `fill` fills with the interpreter released.
///
/// # Errors
///
/// `MemoryError` when there is no room for it, the exception of the error of `fill`.
pub(crate) fn filled<'py, T: Element + Send>(
    py: Python<'py>,
    (rows, len, dtype): (Option<usize>, usize, &str),
    fill: impl FnOnce(&mut [&mut [T]]) -> Result<(), ProjectError> + Send,
) -> PyResult<Bound<'py, PyAny>> {
    let numpy = py.import("numpy")?;
    let array = match rows {
        Some(rows) => numpy.call_method1("zeros", ((rows, len), dtype))?,
        None => numpy.call_method1("zeros", (len, dtype))?,
    };
    if len == 0 {
        return Ok(array);
    }
    let array = array.cast_into::<PyArrayDyn<T>>()?;
    {
        let mut own = array.try_readwrite()?;
        let numbers = own.as_slice_mut()?;
        py.detach(|| {
            let mut rows: Vec<&mut [T]> = numbers.chunks_exact_mut(len).collect();
            fill(&mut rows)
        })
        .map_err(|error| to_py(py, &error))?;
    }
    Ok(array.into_any())
}

impl Samples {
    pub(crate) fn new(of: sw_project_reader::Samples) -> Self {
        Self { of, raw: PyOnceLock::new() }
    }

    /// The shape of its arrays: a row for each channel, none for a single one.
    fn rows(&self) -> Option<usize> {
        Some(self.of.lanes().len()).filter(|rows| *rows != 1)
    }

    fn read<'py, T: Element + Number>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let shape = (self.rows(), self.of.len(), dtype_of(self.of.scalar()));
        filled::<T>(py, shape, |rows| self.of.read_into(rows))
    }

    fn read_raw<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        match self.of.scalar() {
            Scalar::I8 => self.read::<i8>(py),
            Scalar::I16 => self.read::<i16>(py),
            Scalar::I32 => self.read::<i32>(py),
            Scalar::I64 => self.read::<i64>(py),
            Scalar::U8 => self.read::<u8>(py),
            Scalar::U16 => self.read::<u16>(py),
            Scalar::U32 => self.read::<u32>(py),
            Scalar::U64 => self.read::<u64>(py),
            Scalar::F32 => self.read::<f32>(py),
            Scalar::F64 => self.read::<f64>(py),
            Scalar::Bool => self.read::<bool>(py),
        }
    }
}

#[pymethods]
impl Samples {
    #[getter]
    fn raw(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        if let Some(raw) = self.raw.get(py) {
            return Ok(raw.clone_ref(py));
        }
        // decoded outside the lock, so a second thread that asks meanwhile never waits for the interpreter
        let read = self.read_raw(py)?.unbind();
        Ok(self.raw.get_or_init(py, || read).clone_ref(py))
    }

    fn scaled<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        filled::<f32>(py, (self.rows(), self.of.len(), "float32"), |rows| self.of.scaled_into(rows))
    }

    fn times<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        filled::<f64>(py, (None, self.of.len(), "float64"), |rows| match rows {
            [row] => self.of.times_into(row),
            _ => Ok(()),
        })
    }

    #[getter]
    fn rate<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let rate = self.of.rate().map_err(|error| to_py(py, &error))?;
        py.import("fractions")?.getattr("Fraction")?.call1(rate)
    }

    #[getter]
    fn unit(&self) -> &str {
        self.of.unit()
    }

    #[getter]
    fn start_ns(&self) -> Option<i64> {
        self.of.start().map(|start| start.get())
    }

    #[getter]
    fn channels(&self) -> Vec<String> {
        self.of.lanes().to_vec()
    }

    #[getter]
    fn gaps(&self) -> Vec<Gap> {
        told::gaps(self.of.gaps())
    }

    #[getter]
    fn notes(&self) -> Vec<Note> {
        told::notes(self.of.notes())
    }

    fn __len__(&self) -> usize {
        self.of.len()
    }

    fn __repr__(&self) -> String {
        let (len, channels, gaps) = (self.of.len(), self.of.lanes().len(), self.of.gaps().len());
        format!("Samples({len}, channels={channels}, dtype={}, gaps={gaps})", dtype_of(self.of.scalar()))
    }
}
