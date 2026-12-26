//! `Columns`: typed columns as numpy arrays and as an Arrow stream.

use crate::arrow;
use crate::samples::filled;
use numpy::Element;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyCapsule, PyDict, PyList};
use sw_project_reader::{Column, Values};

/// What stands for a missing time in numpy's datetime64 and timedelta64.
const NOT_A_TIME: i64 = i64::MIN;

/// Columns of as many rows each.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct Columns {
    pub(crate) of: sw_project_reader::Columns,
}

/// The columns `of` by name, each as [array] makes it.
pub(crate) fn numpy<'py>(py: Python<'py>, of: &sw_project_reader::Columns) -> PyResult<Bound<'py, PyDict>> {
    let all = PyDict::new(py);
    for column in of.all() {
        all.set_item(&column.name, array(py, column)?)?;
    }
    Ok(all)
}

/// The array of the column `name` of `of`.
///
/// # Errors
///
/// `UnknownNameError` when it has none of the name.
pub(crate) fn named<'py>(py: Python<'py>, of: &sw_project_reader::Columns, name: &str) -> PyResult<Bound<'py, PyAny>> {
    if let Some(column) = of.get(name) {
        return array(py, column);
    }
    let others = of.all().iter().map(|column| format!("{:?}", column.name)).collect();
    let nothing = sw_project_reader::Named {
        what: "column",
        name: name.to_owned(),
        count: 0,
        others,
        lost: sw_project_reader::Lost::default(),
    };
    Err(crate::told::to_py(py, &nothing.into()))
}

/// The units of the columns `of` by name, those without one left out.
pub(crate) fn units<'py>(py: Python<'py>, of: &sw_project_reader::Columns) -> PyResult<Bound<'py, PyDict>> {
    let all = PyDict::new(py);
    for column in of.all().iter().filter(|column| !column.unit.is_empty()) {
        all.set_item(&column.name, &column.unit)?;
    }
    Ok(all)
}

/// `column` as a numpy array. A missing number is NaN, a missing time NaT, a missing text or bytes None; whole numbers and
/// booleans with a missing one come as a masked array.
fn array<'py>(py: Python<'py>, column: &Column) -> PyResult<Bound<'py, PyAny>> {
    match &column.values {
        Values::Bool(cells) => masked(py, cells),
        Values::I64(cells) => masked(py, cells),
        Values::U64(cells) => masked(py, cells),
        Values::F32(cells) => plain(py, cells, f32::NAN),
        Values::F64(cells) => plain(py, cells, f64::NAN),
        Values::Duration(cells) => times(py, cells, "timedelta64[ns]"),
        Values::Moment(cells) => times(py, cells, "datetime64[ns]"),
        Values::Text(cells) => objects(py, cells.iter().map(|cell| cell.as_deref())),
        Values::Bytes(cells) => objects(py, cells.iter().map(|cell| cell.as_deref().map(|bytes| PyBytes::new(py, bytes)))),
    }
}

/// An array of `cells`, `missing` where there is none.
fn plain<'py, T: Element + Copy + Send + Sync>(py: Python<'py>, cells: &[Option<T>], missing: T) -> PyResult<Bound<'py, PyAny>> {
    filled::<T>(py, (None, cells.len()), |rows| {
        let numbers = rows.iter_mut().flat_map(|row| row.iter_mut());
        numbers.zip(cells).for_each(|(number, cell)| *number = cell.unwrap_or(missing));
        Ok(())
    })
}

/// An array of the times `cells`, of numpy's type `dtype`, NaT where one is missing.
fn times<'py>(py: Python<'py>, cells: &[Option<i64>], dtype: &str) -> PyResult<Bound<'py, PyAny>> {
    plain(py, cells, NOT_A_TIME)?.call_method1("view", (dtype,))
}

/// An array of `cells`, masked where one is missing.
fn masked<'py, T: Element + Copy + Default + Send + Sync>(py: Python<'py>, cells: &[Option<T>]) -> PyResult<Bound<'py, PyAny>> {
    let numbers = plain(py, cells, T::default())?;
    if cells.iter().all(Option::is_some) {
        return Ok(numbers);
    }
    let missing: Vec<Option<bool>> = cells.iter().map(|cell| Some(cell.is_none())).collect();
    let mask = plain(py, &missing, true)?;
    py.import("numpy.ma")?.call_method1("masked_array", (numbers, mask))
}

/// An array of the objects `cells`.
fn objects<'py, T: IntoPyObject<'py>>(py: Python<'py>, cells: impl ExactSizeIterator<Item = T>) -> PyResult<Bound<'py, PyAny>> {
    let cells = PyList::new(py, cells)?;
    // filled as a whole: numpy never looks into the objects for a shape
    let array = py.import("numpy")?.call_method1("empty", (cells.len(), "object"))?;
    array.set_item(py.Ellipsis(), cells)?;
    Ok(array)
}

#[pymethods]
impl Columns {
    #[getter]
    fn names(&self) -> Vec<String> {
        self.of.all().iter().map(|column| column.name.clone()).collect()
    }

    #[getter]
    fn units<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        units(py, &self.of)
    }

    fn numpy<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        numpy(py, &self.of)
    }

    fn __getitem__<'py>(&self, py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyAny>> {
        named(py, &self.of, name)
    }

    fn __len__(&self) -> usize {
        self.of.rows()
    }

    #[pyo3(signature = (requested_schema=None))]
    fn __arrow_c_stream__<'py>(&self, py: Python<'py>, requested_schema: Option<Bound<'py, PyAny>>) -> PyResult<Bound<'py, PyCapsule>> {
        // a stream may answer with its own types whatever was asked for
        drop(requested_schema);
        arrow::stream(py, &self.of)
    }

    fn __arrow_c_schema__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyCapsule>> {
        arrow::schema(py, &self.of)
    }

    fn __repr__(&self) -> String {
        format!("Columns({} rows of {})", self.of.rows(), self.names().join(", "))
    }
}
