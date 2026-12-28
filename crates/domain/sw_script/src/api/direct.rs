//! The bytes of a call with a long list in its arguments, written straight from the script's values (SCR-13).
//!
//! The codec reads JSON, and a block of samples as JSON is an object for each number. What is written here has the same
//! bytes. Whatever is not surely right is left to the codec, which then also says what is wrong with it.

use super::convert::{Place, bare, is_time};
use super::units::sent;
use crate::host::Args;
use crate::value::{DEPTH_MAX, Value};
use shrink_wrap::BufWriterOwned;
use shrink_wrap::buf_writer_owned::UnsizedBuilderOwned;
use ww_json::Codec;
use ww_self::{ApiBundleOwned, FieldOwned, FieldsOwned, ItemStructOwned, TypeOwned};
use ww_si::ww_numeric::{NumericAnyTypeOwned, NumericBaseType};

/// Fewest parts of a list that is worth it: below, the codec is as fast as anyone notices.
const LONG: usize = 64;
/// The largest whole number up to which a float holds each.
const EXACT_MAX: u64 = 1 << 53;

/// The bytes of `given` for `fields`; `None` when there is no long list among them, or for the codec to look at.
pub(super) fn encoded(model: &ApiBundleOwned, fields: &[FieldOwned], given: &Args) -> Option<Vec<u8>> {
    let values: Vec<&Value> = match given {
        Args::None => return None,
        Args::Positional(values) => values.iter().collect(),
        Args::Named(values) => named(fields, values)?,
    };
    if values.len() != fields.len() || !values.iter().any(|value| is_long(value)) {
        return None;
    }
    let mut writer = Writer { model, to: BufWriterOwned::new() };
    fields.iter().zip(values).try_for_each(|(field, value)| writer.field(&field.ty, value, DEPTH_MAX))?;
    writer.to.finish_and_take().ok()
}

fn is_long(value: &Value) -> bool {
    length(value).is_some_and(|length| length >= LONG)
}

/// How many values `value` holds when it is bytes or a list.
fn length(value: &Value) -> Option<usize> {
    match value {
        Value::Bytes(bytes) => Some(bytes.len()),
        Value::List(values) => Some(values.len()),
        _ => None,
    }
}

/// The value of each of `fields` in `values`, in the order of the fields; `None` when the names are not exactly theirs.
fn named<'v>(fields: &[FieldOwned], values: &'v [(String, Value)]) -> Option<Vec<&'v Value>> {
    if fields.len() != values.len() || fields.iter().any(FieldOwned::is_flag) {
        return None;
    }
    let value = |field: &FieldOwned| values.iter().find(|(name, _)| field.ident.as_ref() == Some(name)).map(|(_, value)| value);
    fields.iter().map(value).collect()
}

struct Writer<'m> {
    model: &'m ApiBundleOwned,
    to: BufWriterOwned,
}

impl Writer<'_> {
    /// Writes `value` as a field of type `ty`, with its size where the type has one.
    fn field(&mut self, ty: &TypeOwned, value: &Value, depth: usize) -> Option<()> {
        let below = depth.checked_sub(1)?;
        let ty = ty.get_in_line(self.model).ok()?;
        match (ty, value) {
            (TypeOwned::MaxLen { .. } | TypeOwned::Vec(_) | TypeOwned::Array { .. }, _) => self.list(ty, value, below),
            (TypeOwned::Option { .. }, Value::Unit) => self.to.write_bool(false).ok(),
            (TypeOwned::Option { some_ty }, _) => {
                self.to.write_bool(true).ok()?;
                self.field(some_ty, value, below)
            }
            (TypeOwned::NumericAny(NumericAnyTypeOwned::Base(base)), Value::Integer(_) | Value::Float(_)) => self.number((ty, base), value),
            (TypeOwned::Struct(_), Value::Time(at)) if is_time(ty, self.model) => self.to.write_i64(at.raw()).ok(),
            (TypeOwned::Struct(item), Value::Map(values)) if is_plain(item) => self.fields(ty, item, values, below),
            _ => self.coded(ty, value),
        }
    }

    /// Writes `value` as the list or the bytes of type `ty`, with their number where the type leaves it open.
    fn list(&mut self, ty: &TypeOwned, value: &Value, depth: usize) -> Option<()> {
        let len = length(value)?;
        match ty {
            TypeOwned::MaxLen { max_len, ty } => {
                let max = usize::try_from(max_len.fixed().ok()?).ok()?;
                (len <= max).then(|| self.field(ty, value, depth)).flatten()
            }
            TypeOwned::Vec(ty) => {
                self.to.write_rev_len(len).ok()?;
                self.values(ty, value, depth)
            }
            TypeOwned::Array { len: fixed, ty } => {
                let is_whole = usize::try_from(fixed.fixed().ok()?) == Ok(len);
                is_whole.then(|| self.values(ty, value, depth)).flatten()
            }
            _ => None,
        }
    }

    /// Writes the values of a list, each of type `ty`, without their number.
    fn values(&mut self, ty: &TypeOwned, value: &Value, depth: usize) -> Option<()> {
        match value {
            Value::Bytes(bytes) if matches!(ty, TypeOwned::NumericAny(NumericAnyTypeOwned::Base(NumericBaseType::U8))) => {
                // no bytes leave the place in the byte as it is
                (bytes.is_empty() || self.to.write_raw_slice(bytes).is_ok()).then_some(())
            }
            Value::List(values) => values.iter().try_for_each(|value| self.field(ty, value, depth)),
            _ => None,
        }
    }

    /// Writes `values` as the fields of `item`, the type `ty`.
    fn fields(&mut self, ty: &TypeOwned, item: &ItemStructOwned, values: &[(String, Value)], depth: usize) -> Option<()> {
        let FieldsOwned::Named(fields) = &item.fields else { return None };
        let values = named(fields, values)?;
        let each = |writer: &mut Self| {
            let mut pairs = fields.iter().zip(&values);
            pairs.try_for_each(|(field, value)| writer.field(&field.ty, value, depth))
        };
        if !ty.is_unsized(self.model).ok()? {
            return each(self);
        }
        let size = UnsizedBuilderOwned::new(&mut self.to).ok()?;
        each(self)?;
        size.finish(&mut self.to).ok()
    }

    /// Writes the number `value` as one of `base`, the type `ty`.
    fn number(&mut self, (ty, base): (&TypeOwned, &NumericBaseType), value: &Value) -> Option<()> {
        match (base, value) {
            (NumericBaseType::F64, Value::Float(number)) => self.float(*number),
            #[expect(clippy::cast_precision_loss, reason = "a float holds each whole number up to there")]
            (NumericBaseType::F64, Value::Integer(number)) if number.unsigned_abs() <= EXACT_MAX => self.float(*number as f64),
            (_, Value::Integer(number)) => self.whole(base, *number),
            _ => self.coded(ty, value),
        }
    }

    /// Writes `number`, when it is one: the codec says what is wrong with any other.
    fn float(&mut self, number: f64) -> Option<()> {
        number.is_finite().then(|| self.to.write_f64(number).ok()).flatten()
    }

    /// Writes the whole `number` as one of type `base`.
    fn whole(&mut self, base: &NumericBaseType, number: i64) -> Option<()> {
        let to = &mut self.to;
        match base {
            NumericBaseType::U8 => to.write_u8(number.try_into().ok()?),
            NumericBaseType::U16 => to.write_u16(number.try_into().ok()?),
            NumericBaseType::U32 => to.write_u32(number.try_into().ok()?),
            NumericBaseType::U64 => to.write_u64(number.try_into().ok()?),
            NumericBaseType::I64 => to.write_i64(number),
            _ => return None,
        }
        .ok()
    }

    /// Writes `value` with the codec: one whose size is told, or a number of whole bytes. Any other type may share a byte
    /// with what stands beside it.
    fn coded(&mut self, ty: &TypeOwned, value: &Value) -> Option<()> {
        let is_unsized = ty.is_unsized(self.model).ok()?;
        if !is_unsized && !is_whole_bytes(ty, self.model) {
            return None;
        }
        let json = sent(self.model, value, Some(Place::Type(ty)), DEPTH_MAX);
        let value = Codec::new(self.model).strict_units().from_json(&json, ty).ok()?;
        let bytes = value.ser_shrink_wrap_dyn(ty, self.model).ok()?;
        if !is_unsized {
            return self.to.write_raw_slice(&bytes).ok();
        }
        let size = UnsizedBuilderOwned::new(&mut self.to).ok()?;
        self.to.write_raw_slice(&bytes).ok()?;
        size.finish(&mut self.to).ok()
    }
}

/// Whether the fields of `item` stand one after the other, and it is no quantity, count or index.
fn is_plain(item: &ItemStructOwned) -> bool {
    !item.sparse && !item.is_transparent() && item.instance_of.is_none()
}

/// Whether a value of type `ty` is one number of whole bytes.
fn is_whole_bytes(ty: &TypeOwned, model: &ApiBundleOwned) -> bool {
    use NumericBaseType::{F32, F64, I8, I16, I32, I64, U8, U16, U32, U64};
    let mut ty = bare(ty, model);
    for _ in 0..DEPTH_MAX {
        match ty {
            Some(TypeOwned::Struct(item)) if item.is_transparent() => {
                ty = item.transparent_field().ok().and_then(|field| field.ty.get_in_line(model).ok());
            }
            Some(TypeOwned::NumericAny(NumericAnyTypeOwned::Base(base))) => {
                return matches!(base, U8 | U16 | U32 | U64 | I8 | I16 | I32 | I64 | F32 | F64);
            }
            _ => return false,
        }
    }
    false
}
