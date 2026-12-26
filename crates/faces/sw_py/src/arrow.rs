//! Columns through Arrow's C interface: capsules that Polars, pyarrow and pandas take, none of which the package needs.

use arrow_array::ffi_stream::FFI_ArrowArrayStream;
use arrow_array::types::{DurationNanosecondType, Float32Type, Float64Type, Int64Type, TimestampNanosecondType, UInt64Type};
use arrow_array::{ArrayRef, BinaryArray, BooleanArray, PrimitiveArray, RecordBatch, RecordBatchIterator, RecordBatchOptions, StringArray};
use arrow_schema::ffi::FFI_ArrowSchema;
use arrow_schema::{ArrowError, DataType, Field, Schema, TimeUnit};
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::types::PyCapsule;
use std::collections::HashMap;
use std::sync::Arc;
use sw_project_reader::{Column, Columns, Values};

/// The time zone of moments.
const UTC: &str = "UTC";

/// `columns` as a capsule named `arrow_array_stream`, in one batch.
///
/// # Errors
///
/// `RuntimeError` when Arrow refuses a column.
pub(crate) fn stream<'py>(py: Python<'py>, columns: &Columns) -> PyResult<Bound<'py, PyCapsule>> {
    let batch = py.detach(|| batch(columns)).map_err(refused)?;
    let schema = batch.schema();
    let batches = RecordBatchIterator::new([Ok(batch)], schema);
    PyCapsule::new_with_value(py, FFI_ArrowArrayStream::new(Box::new(batches)), c"arrow_array_stream")
}

/// The types of `columns` as a capsule named `arrow_schema`.
///
/// # Errors
///
/// As [stream].
pub(crate) fn schema<'py>(py: Python<'py>, columns: &Columns) -> PyResult<Bound<'py, PyCapsule>> {
    let schema = FFI_ArrowSchema::try_from(&schema_of(columns)).map_err(refused)?;
    PyCapsule::new_with_value(py, schema, c"arrow_schema")
}

fn refused(error: ArrowError) -> PyErr {
    PyRuntimeError::new_err(format!("Arrow refused the columns: {error}"))
}

fn batch(columns: &Columns) -> Result<RecordBatch, ArrowError> {
    let arrays = columns.all().iter().map(|column| array(&column.values)).collect();
    let options = RecordBatchOptions::new().with_row_count(Some(columns.rows()));
    RecordBatch::try_new_with_options(Arc::new(schema_of(columns)), arrays, &options)
}

fn schema_of(columns: &Columns) -> Schema {
    Schema::new(columns.all().iter().map(field).collect::<Vec<_>>())
}

/// The field of `column`, its unit and what it is told in its metadata.
fn field(column: &Column) -> Field {
    let told = [("unit", &column.unit), ("about", &column.about)];
    let told: HashMap<String, String> = told
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(name, text)| (name.to_owned(), text.clone()))
        .collect();
    Field::new(&column.name, type_of(&column.values), true).with_metadata(told)
}

fn type_of(values: &Values) -> DataType {
    match values {
        Values::Bool(_) => DataType::Boolean,
        Values::I64(_) => DataType::Int64,
        Values::U64(_) => DataType::UInt64,
        Values::F32(_) => DataType::Float32,
        Values::F64(_) => DataType::Float64,
        Values::Text(_) => DataType::Utf8,
        Values::Bytes(_) => DataType::Binary,
        Values::Duration(_) => DataType::Duration(TimeUnit::Nanosecond),
        Values::Moment(_) => DataType::Timestamp(TimeUnit::Nanosecond, Some(UTC.into())),
    }
}

fn array(values: &Values) -> ArrayRef {
    match values {
        Values::Bool(cells) => Arc::new(cells.iter().copied().collect::<BooleanArray>()),
        Values::I64(cells) => Arc::new(cells.iter().copied().collect::<PrimitiveArray<Int64Type>>()),
        Values::U64(cells) => Arc::new(cells.iter().copied().collect::<PrimitiveArray<UInt64Type>>()),
        Values::F32(cells) => Arc::new(cells.iter().copied().collect::<PrimitiveArray<Float32Type>>()),
        Values::F64(cells) => Arc::new(cells.iter().copied().collect::<PrimitiveArray<Float64Type>>()),
        // their bytes are fewer than an array of them counts: `CELL_BYTES_MAX`
        Values::Text(cells) => Arc::new(cells.iter().map(Option::as_deref).collect::<StringArray>()),
        Values::Bytes(cells) => Arc::new(cells.iter().map(Option::as_deref).collect::<BinaryArray>()),
        Values::Duration(cells) => Arc::new(cells.iter().copied().collect::<PrimitiveArray<DurationNanosecondType>>()),
        Values::Moment(cells) => {
            let moments: PrimitiveArray<TimestampNanosecondType> = cells.iter().copied().collect();
            Arc::new(moments.with_timezone(UTC))
        }
    }
}
