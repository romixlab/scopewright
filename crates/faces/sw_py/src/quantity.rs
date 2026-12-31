//! `Quantity`: a number with its unit, which calculates as those of `wire_weaver` do and takes them beside its own.
//!
//! Each extension module has a class of its own, so another one's is read by its number and unit: `__ww_quantity__`.

use pyo3::basic::CompareOp;
use pyo3::exceptions::{PyTypeError, PyZeroDivisionError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyFloat, PyInt};
use std::hash::{DefaultHasher, Hasher as _};
use ww_quantity::{ArithError, DynQuantity, DynUnit, Plain, float_number, parse_quantity, whole_number};
use ww_si::Prefix;
use ww_si::ww_numeric::NumericValue;

use crate::told::refused;

/// The method a quantity of any extension module tells its number and unit with.
const PLAIN: &str = "__ww_quantity__";

/// A number with its unit.
#[pyclass(frozen, module = "scopewright", skip_from_py_object)]
pub(crate) struct Quantity {
    of: DynQuantity,
}

#[pymethods]
impl Quantity {
    // numpy's operators leave a quantity alone in place of making an array of objects of it
    #[classattr]
    #[pyo3(name = "__array_ufunc__")]
    const ARRAY_UFUNC: Option<bool> = None;

    #[new]
    fn new(py: Python<'_>, text: &str) -> PyResult<Self> {
        parse_quantity(text, None).map(|of| Self { of }).map_err(|why| refused(py, &why))
    }

    #[getter]
    fn number(&self) -> f64 {
        self.of.to_f64()
    }

    #[getter]
    fn symbol(&self) -> String {
        self.of.symbol()
    }

    fn to_si(&self, py: Python<'_>) -> PyResult<f64> {
        let si = self.of.to_si_f64();
        si.ok_or_else(|| refused(py, &format!("{} has no scale to SI", self.of)))
    }

    fn __ww_quantity__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let plain = self.of.to_plain().map_err(|why| refused(py, &why))?;
        let whole = if plain.value.is_float() { None } else { plain.value.to_i128() };
        let value = match whole {
            Some(whole) => whole.into_pyobject(py)?.into_any(),
            None => plain.value.to_f64().into_pyobject(py)?.into_any(),
        };
        let (over, under) = plain.scale;
        Ok((value, over, under, plain.unit, plain.origin, plain.si).into_pyobject(py)?.into_any())
    }

    fn __float__(&self) -> PyResult<f64> {
        let wrong = || PyTypeError::new_err(format!("{} has a unit: divide it by a quantity, such as `q / sw.V`", self.of));
        self.of.dimensionless().ok_or_else(wrong)
    }

    fn __add__(&self, py: Python<'_>, other: Other) -> PyResult<Self> {
        made(py, self.of.checked_add(&other.0))
    }

    /// `0 + q` is where `sum()` starts; no other number adds to a quantity.
    fn __radd__(slf: &Bound<'_, Self>, other: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let is_start = other.is_exact_instance_of::<PyInt>() && !other.is_truthy()?;
        Ok(if is_start {
            slf.clone().into_any().unbind()
        } else {
            slf.py().NotImplemented()
        })
    }

    fn __sub__(&self, py: Python<'_>, other: Other) -> PyResult<Self> {
        made(py, self.of.checked_sub(&other.0))
    }

    fn __mul__(&self, py: Python<'_>, other: Factor) -> PyResult<Self> {
        made(
            py,
            match other {
                Factor::Quantity(other) => self.of.checked_mul(&other.0),
                Factor::Number(number) => self.of.checked_scale(&number.0),
            },
        )
    }

    fn __rmul__(&self, py: Python<'_>, number: Number) -> PyResult<Self> {
        made(py, self.of.checked_scale(&number.0))
    }

    fn __truediv__(&self, py: Python<'_>, other: Factor) -> PyResult<Self> {
        made(
            py,
            match other {
                Factor::Quantity(other) => self.of.checked_div(&other.0),
                Factor::Number(number) => self.of.checked_unscale(&number.0),
            },
        )
    }

    fn __rtruediv__(&self, py: Python<'_>, number: Number) -> PyResult<Self> {
        let ratio = DynUnit::from_name("Ratio").map_err(|why| refused(py, &why))?;
        made(py, DynQuantity::new(Prefix::Unit, number.0, ratio).checked_div(&self.of))
    }

    fn __neg__(&self, py: Python<'_>) -> PyResult<Self> {
        made(py, self.of.checked_neg())
    }

    fn __abs__(&self, py: Python<'_>) -> PyResult<Self> {
        made(py, self.of.checked_abs())
    }

    /// Two kinds of quantity are not equal, and have no order.
    fn __richcmp__(&self, py: Python<'_>, other: Other, op: CompareOp) -> PyResult<bool> {
        match op {
            CompareOp::Eq => Ok(self.of.same_value(&other.0)),
            CompareOp::Ne => Ok(!self.of.same_value(&other.0)),
            _ => {
                let order = self.of.checked_cmp(&other.0).map_err(|error| wrong(py, &error))?;
                Ok(order.is_some_and(|order| op.matches(order)))
            }
        }
    }

    fn __hash__(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.of.hash_value(&mut hasher);
        hasher.finish()
    }

    fn __str__(&self) -> String {
        self.of.to_string()
    }

    fn __repr__(&self) -> String {
        format!("Quantity({:?})", self.of.to_string())
    }
}

fn made(py: Python<'_>, of: Result<DynQuantity, ArithError>) -> PyResult<Quantity> {
    of.map(|of| Quantity { of }).map_err(|error| wrong(py, &error))
}

fn wrong(py: Python<'_>, error: &ArithError) -> PyErr {
    match error {
        ArithError::Units(why) => refused(py, why),
        ArithError::DivisionByZero => PyZeroDivisionError::new_err(error.to_string()),
    }
}

/// `value` where it is a quantity of any extension module; `None` for anything else.
///
/// # Errors
///
/// `RefusedError` for one in a unit that is not known here.
pub(crate) fn quantity_of(value: &Bound<'_, PyAny>) -> PyResult<Option<DynQuantity>> {
    if let Ok(own) = value.cast::<Quantity>() {
        return Ok(Some(own.get().of.clone()));
    }
    if !value.get_type().hasattr(PLAIN)? {
        return Ok(None);
    }
    let (number, over, under, unit, origin, si): (Number, u128, u128, String, Option<String>, Option<(f64, f64)>) =
        value.call_method0(PLAIN)?.extract()?;
    let plain = Plain { value: number.0, scale: (over, under), unit, origin, si };
    let of = DynQuantity::from_plain(&plain, None, None).map_err(|why| refused(value.py(), &why))?;
    Ok(Some(of))
}

/// The other side of an operator: a quantity of any extension module.
struct Other(DynQuantity);

impl<'py> FromPyObject<'_, 'py> for Other {
    type Error = PyErr;

    /// An error makes the operator `NotImplemented`.
    fn extract(value: Borrowed<'_, 'py, PyAny>) -> PyResult<Self> {
        quantity_of(&value)?.map(Self).ok_or_else(|| PyTypeError::new_err("not a quantity"))
    }
}

/// What a quantity multiplies with and divides by.
#[derive(FromPyObject)]
enum Factor {
    Quantity(Other),
    Number(Number),
}

/// A plain number: an int, a float or another `numbers.Real`, as numpy's are; no bool and no array.
struct Number(NumericValue);

impl<'py> FromPyObject<'_, 'py> for Number {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, 'py, PyAny>) -> PyResult<Self> {
        let is_number = value.is_instance_of::<PyInt>()
            || value.is_instance_of::<PyFloat>()
            || value.is_instance(&value.py().import("numbers")?.getattr("Real")?)?;
        if !is_number || value.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err("not a number"));
        }
        if let Ok(whole) = value.extract::<i128>() {
            return Ok(Self(whole_number(whole)));
        }
        Ok(Self(float_number(value.extract::<f64>()?)))
    }
}
