//! `Data`, the tables, grids, pictures and files a project keeps.

use crate::columns::Columns;
use crate::samples::filled;
use crate::told::{self, Note, released, to_py};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};
use pyo3::{PyClass, PyClassInitializer};
use sw_project_reader::{Condition, ConditionValue, EntryKind, ProjectError, ReadPart};

/// What a project keeps by path.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct Data {
    pub(crate) of: sw_project_reader::Project,
}

/// One thing it keeps.
#[pyclass(frozen, get_all, module = "scopewright")]
pub(crate) struct Entry {
    path: String,
    kind: &'static str,
    problem: Option<String>,
}

/// A table.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct Table {
    of: sw_project_reader::Table,
}

/// A grid.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct Grid {
    of: sw_project_reader::Grid,
}

/// An axis of a grid.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct GridAxis {
    of: sw_project_reader::GridAxis,
}

/// A file.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct File {
    of: sw_project_reader::File,
}

/// The name of `kind`, and why an entry does not read.
fn kind_of(kind: EntryKind) -> (&'static str, Option<String>) {
    match kind {
        EntryKind::Table => ("table", None),
        EntryKind::Grid => ("grid", None),
        EntryKind::Picture => ("picture", None),
        EntryKind::File => ("file", None),
        EntryKind::Unreadable(why) => ("unreadable", Some(why)),
    }
}

/// `conditions` by name: a text, or a number with its unit.
fn conditions<'py>(py: Python<'py>, conditions: Vec<Condition>) -> PyResult<Bound<'py, PyDict>> {
    let all = PyDict::new(py);
    for condition in conditions {
        match condition.value {
            ConditionValue::Text(text) => all.set_item(condition.name, text)?,
            ConditionValue::Number { value, unit } => all.set_item(condition.name, (value, unit.symbol()))?,
        }
    }
    Ok(all)
}

/// The array of one row of `len` numbers that `fill` fills.
fn row<'py>(py: Python<'py>, len: usize, fill: impl FnOnce(&mut [f64]) -> Result<(), ProjectError> + Send) -> PyResult<Bound<'py, PyAny>> {
    filled::<f64>(py, (None, len), |rows| match rows {
        [row] => fill(row),
        _ => Ok(()),
    })
}

/// `value` as an object of any class.
fn object<T: PyClass + Into<PyClassInitializer<T>>>(py: Python<'_>, value: T) -> PyResult<Py<PyAny>> {
    Ok(Py::new(py, value)?.into_any())
}

impl Data {
    /// The table at `path`, a warning for each of its notes.
    fn table(&self, py: Python<'_>, path: &str) -> PyResult<Py<PyAny>> {
        let of = released(py, || self.of.table(path))?;
        told::warn(py, of.notes())?;
        object(py, Table { of })
    }
}

#[pymethods]
impl Data {
    fn list(&self, py: Python<'_>) -> PyResult<Vec<Entry>> {
        let entry = |entry: sw_project_reader::Entry| {
            let (kind, problem) = kind_of(entry.kind);
            Entry { path: entry.path, kind, problem }
        };
        Ok(released(py, || self.of.entries())?.into_iter().map(entry).collect())
    }

    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        Ok(self.list(py)?.into_pyobject(py)?.try_iter()?.into_any().unbind())
    }

    fn __getitem__(&self, py: Python<'_>, path: &str) -> PyResult<Py<PyAny>> {
        match released(py, || self.of.entry(path))?.kind {
            EntryKind::Table => self.table(py, path),
            EntryKind::Grid => object(py, Grid { of: released(py, || self.of.grid(path))? }),
            EntryKind::Picture | EntryKind::File => object(py, File { of: released(py, || self.of.file(path))? }),
            EntryKind::Unreadable(why) => Err(to_py(py, &ProjectError::Damaged(format!("{path:?} does not read: {why}")))),
        }
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!("Data({} entries)", self.list(py)?.len()))
    }
}

#[pymethods]
impl Entry {
    fn __repr__(&self) -> String {
        format!("Entry({:?}, kind={:?})", self.path, self.kind)
    }
}

#[pymethods]
impl Table {
    #[getter]
    fn names(&self) -> Vec<String> {
        self.of.names().into_iter().map(|(name, _)| name).collect()
    }

    #[getter]
    fn units<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let all = PyDict::new(py);
        for (name, unit) in self.of.names().into_iter().filter(|(_, unit)| !unit.is_empty()) {
            all.set_item(name, unit)?;
        }
        Ok(all)
    }

    #[getter]
    fn conditions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        conditions(py, self.of.conditions())
    }

    #[getter]
    fn notes(&self) -> Vec<Note> {
        told::notes(self.of.notes())
    }

    #[pyo3(signature = (columns=None))]
    fn read(&self, py: Python<'_>, columns: Option<Vec<String>>) -> PyResult<Columns> {
        let of = released(py, || self.of.read(columns.as_deref()))?;
        Ok(Columns { of })
    }

    fn __len__(&self) -> usize {
        usize::try_from(self.of.rows()).unwrap_or(usize::MAX)
    }

    fn __repr__(&self) -> String {
        format!("Table({} rows of {})", self.of.rows(), self.names().join(", "))
    }
}

impl Grid {
    /// The number of the quantity named `name`, the first without a name.
    fn quantity(&self, name: Option<&str>) -> Result<usize, ProjectError> {
        let Some(name) = name else { return Ok(0) };
        let all = self.of.quantities();
        let at = all.iter().position(|quantity| quantity.name == name);
        let nothing = || sw_project_reader::Named {
            what: "quantity",
            name: name.to_owned(),
            count: 0,
            others: all.iter().map(|quantity| format!("{:?}", quantity.name)).collect(),
            lost: sw_project_reader::Lost::default(),
        };
        Ok(at.ok_or_else(nothing)?)
    }
}

#[pymethods]
impl Grid {
    #[getter]
    fn axes(&self) -> Vec<GridAxis> {
        self.of.axes().into_iter().map(|of| GridAxis { of }).collect()
    }

    #[getter]
    fn quantities<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let all = PyDict::new(py);
        for quantity in self.of.quantities() {
            all.set_item(quantity.name, quantity.unit)?;
        }
        Ok(all)
    }

    #[getter]
    fn conditions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        conditions(py, self.of.conditions())
    }

    #[pyo3(signature = (quantity=None))]
    fn read<'py>(&self, py: Python<'py>, quantity: Option<&str>) -> PyResult<Bound<'py, PyAny>> {
        let at = self.quantity(quantity).map_err(|error| to_py(py, &error))?;
        let shape: Vec<usize> = self.of.axes().iter().map(|axis| axis.places.len()).collect();
        let part = |part| row(py, self.of.cells(), |cells| self.of.read_into(at, part, cells));
        let mut cells = part(ReadPart::First)?;
        if self.of.quantities().get(at).is_some_and(|quantity| quantity.is_complex) {
            let imaginary = part(ReadPart::Imaginary)?;
            let whole = py.import("numpy")?.call_method1("empty", (self.of.cells(), "complex128"))?;
            whole.setattr("real", cells)?;
            whole.setattr("imag", imaginary)?;
            cells = whole;
        }
        cells.call_method1("reshape", (shape,))
    }

    fn __repr__(&self) -> String {
        let axes: Vec<String> = self.of.axes().iter().map(|axis| format!("{} {}", axis.places.len(), axis.name)).collect();
        format!("Grid({})", axes.join(" × "))
    }
}

#[pymethods]
impl GridAxis {
    #[getter]
    fn name(&self) -> &str {
        &self.of.name
    }

    #[getter]
    fn unit(&self) -> &str {
        &self.of.unit
    }

    #[getter]
    fn places<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        row(py, self.of.places.len(), |row| {
            row.copy_from_slice(&self.of.places);
            Ok(())
        })
    }

    fn __len__(&self) -> usize {
        self.of.places.len()
    }

    fn __repr__(&self) -> String {
        format!("GridAxis({:?}, {} places in {:?})", self.of.name, self.of.places.len(), self.of.unit)
    }
}

#[pymethods]
impl File {
    #[getter]
    fn media_type(&self) -> Option<&str> {
        self.of.media_type()
    }

    fn read<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let room = self.of.room().map_err(|error| to_py(py, &error))?;
        PyBytes::new_with(py, room, |bytes| released(py, || self.of.read_into(bytes)))
    }

    fn __len__(&self) -> usize {
        usize::try_from(self.of.size().get()).unwrap_or(usize::MAX)
    }

    fn __repr__(&self) -> String {
        format!("File({} bytes, {:?})", self.of.size().get(), self.of.media_type().unwrap_or("unknown"))
    }
}
