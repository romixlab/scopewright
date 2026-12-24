//! The parts of a type of an API as columns (FILE-17): the struct fields, the variants of an enum and what each holds,
//! down to numbers, texts and bytes. A list, and what has no simpler form, is one text of JSON.

use crate::columns::{ColumnKind, FieldCell, FieldColumn};
use crate::value::{ItemField, json, text_of, valued};
use ww_quantity::{DynCount, DynQuantity, coded_of, count_of, fixed_of, is_any_quantity, point_of, unit_of};
use ww_self::units::storage_of;
use ww_self::{ApiBundleOwned, FieldOwned, FieldsOwned, FieldsValueOwned, ItemEnumOwned, NumericBaseType, TypeOwned, ValueOwned};

/// Most columns of one type; one of more parts is one text.
const COLUMNS_MAX: usize = 512;
/// Deepest nesting taken apart; what lies deeper is one text.
const DEPTH_MAX: usize = 16;
/// Begins the unit of a number whose scale has no symbol: `·33/40960 V`.
const BARE_SCALE: char = '·';

/// How a column's cell is found in a value.
#[derive(Clone, Debug)]
pub(crate) struct Typed {
    /// The way to the part, from the value of an item.
    steps: Vec<Step>,
    form: Form,
    /// The type of the part.
    ty: TypeOwned,
}

/// A step into a value.
#[derive(Clone, Debug)]
enum Step {
    /// Into the field of this name.
    Named(String),
    /// Into the part at this place.
    At(usize),
    /// Stays in an enum that is of this variant.
    Variant(String),
    /// Into a result that is good.
    Ok,
    /// Into a result that is an error.
    Err,
}

/// How a part becomes a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// The value as it is.
    Plain,
    /// The stored number of a quantity, whole in the unit with its prefix.
    Stored,
    /// The number of a quantity, in the unit without a prefix.
    Measured,
    /// The number of a count.
    Counted,
    /// The name of an enum's variant.
    Variant,
    /// Whether it is there: a part without a value.
    Present,
    /// The value as JSON.
    Json,
}

/// What a column holds: its kind, its unit and how it is read.
type Held = (ColumnKind, String, Form);

/// The columns of the items of type `ty` of `api`, each with how it is read.
pub(crate) fn columns(api: &ApiBundleOwned, ty: &TypeOwned) -> Vec<(FieldColumn, Typed)> {
    let ty = valued(api, ty);
    let mut walk = Walk { api, found: Vec::new() };
    walk.visit(Place::default(), ty, 0);
    if walk.found.len() > COLUMNS_MAX {
        walk.found.clear();
        walk.add(Place::default(), ty, text());
    }
    walk.found
}

/// Where a walk of a type is.
#[derive(Clone, Default)]
struct Place {
    name: String,
    about: String,
    steps: Vec<Step>,
}

impl Place {
    /// One step further, under the same name.
    fn within(&self, step: Step) -> Self {
        let mut place = self.clone();
        place.steps.push(step);
        place
    }

    /// One step further, to the part `name` that `docs` tell of.
    fn part(&self, name: &str, docs: &[String], step: Step) -> Self {
        let mut place = self.within(step);
        if !place.name.is_empty() {
            place.name.push('.');
        }
        place.name.push_str(name);
        docs.join(" ").trim().clone_into(&mut place.about);
        place
    }
}

/// A walk of a type.
struct Walk<'a> {
    api: &'a ApiBundleOwned,
    found: Vec<(FieldColumn, Typed)>,
}

impl Walk<'_> {
    fn add(&mut self, place: Place, ty: &TypeOwned, (kind, unit, form): Held) {
        let name = if place.name.is_empty() {
            ItemField::WHOLE.to_owned()
        } else {
            place.name
        };
        let column = FieldColumn { name, unit, about: place.about, kind };
        self.found.push((column, Typed { steps: place.steps, form, ty: ty.clone() }));
    }

    /// Adds the columns of the part of type `ty` at `place`.
    fn visit(&mut self, place: Place, ty: &TypeOwned, depth: usize) {
        // enough to know that there are too many
        if self.found.len() > COLUMNS_MAX {
            return;
        }
        let ty = match ty.get_in_line(self.api) {
            Ok(ty) if depth < DEPTH_MAX => ty,
            _ => return self.add(place, ty, text()),
        };
        if let Some(held) = held(self.api, ty) {
            return self.add(place, ty, held);
        }
        let deeper = depth.saturating_add(1);
        match ty {
            TypeOwned::Option { some_ty: inner } | TypeOwned::MaxLen { ty: inner, .. } => self.visit(place, inner, deeper),
            TypeOwned::Struct(item) => self.structure(place, (ty, &item.fields), deeper),
            TypeOwned::Enum(item) => self.variants(&place, (ty, item), deeper),
            TypeOwned::Tuple(items) => {
                for (at, item) in items.iter().enumerate() {
                    self.visit(place.part(&at.to_string(), &[], Step::At(at)), item, deeper);
                }
            }
            TypeOwned::Result { ok_ty, err_ty } => {
                self.visit(place.part("Ok", &[], Step::Ok), ok_ty, deeper);
                self.visit(place.part("Err", &[], Step::Err), err_ty, deeper);
            }
            _ => self.add(place, ty, text()),
        }
    }

    /// Adds the columns of a struct: of its fields, or whether it is there where it has none.
    fn structure(&mut self, place: Place, (ty, fields): (&TypeOwned, &FieldsOwned), depth: usize) {
        if parts(fields).is_empty() {
            self.add(place, ty, (ColumnKind::Bool, String::new(), Form::Present));
        } else {
            self.fields(&place, fields, depth);
        }
    }

    /// Adds the columns of `fields`; a single one without a name is what holds it.
    fn fields(&mut self, place: &Place, fields: &FieldsOwned, depth: usize) {
        let parts = parts(fields);
        let single = parts.len() == 1;
        for (at, field) in parts.into_iter().enumerate() {
            let place = match &field.ident {
                Some(name) if matches!(fields, FieldsOwned::Named(_)) => place.part(name, &field.docs, Step::Named(name.clone())),
                _ if single => place.within(Step::At(at)),
                _ => place.part(&at.to_string(), &field.docs, Step::At(at)),
            };
            self.visit(place, &field.ty, depth);
        }
    }

    /// Adds the column of the variant's name, then those of the fields of each variant.
    fn variants(&mut self, place: &Place, (ty, item): (&TypeOwned, &ItemEnumOwned), depth: usize) {
        self.add(place.clone(), ty, (ColumnKind::Text, String::new(), Form::Variant));
        for variant in &item.variants {
            let place = place.part(&variant.ident, &variant.docs, Step::Variant(variant.ident.clone()));
            self.fields(&place, &variant.fields, depth);
        }
    }
}

/// The fields that are values: a flag that says whether another one is there is none.
fn parts(fields: &FieldsOwned) -> Vec<&FieldOwned> {
    match fields {
        FieldsOwned::Named(fields) | FieldsOwned::Unnamed(fields) => fields.iter().filter(|field| !field.is_flag()).collect(),
        FieldsOwned::Unit => Vec::new(),
    }
}

/// A column of JSON.
fn text() -> Held {
    (ColumnKind::Text, String::new(), Form::Json)
}

/// The one column a part of type `ty` is; `None` for one of several parts, or around another type.
fn held(api: &ApiBundleOwned, ty: &TypeOwned) -> Option<Held> {
    if let Some(held) = measured(api, ty).or_else(|| counted(api, ty)) {
        return Some(held);
    }
    let plain = |kind| Some((kind, String::new(), Form::Plain));
    match ty {
        TypeOwned::Bool => plain(ColumnKind::Bool),
        TypeOwned::String => plain(ColumnKind::Text),
        TypeOwned::RawUnsized => plain(ColumnKind::Bytes),
        TypeOwned::Vec(item) | TypeOwned::Array { ty: item, .. } if is_byte(api, item) => plain(ColumnKind::Bytes),
        TypeOwned::NumericAny(_) => plain(number(api, ty)?),
        _ => None,
    }
}

/// The column of a quantity. One of whole numbers in a unit with a symbol keeps them; any other is a float.
fn measured(api: &ApiBundleOwned, ty: &TypeOwned) -> Option<Held> {
    let float = |unit| Some((ColumnKind::F64, unit, Form::Measured));
    if is_any_quantity(ty, api) {
        return Some(text());
    }
    if let Some((origin, _)) = point_of(ty, api) {
        return float(origin.symbol);
    }
    if let Some(coded) = coded_of(ty, api) {
        return float(coded.linear.unit.symbol());
    }
    if let Some(fixed) = fixed_of(ty, api) {
        let unit = fixed.symbol();
        return match kind_of(&fixed.storage.base) {
            Some(kind @ ColumnKind::Int { .. }) if !unit.starts_with(BARE_SCALE) => Some((kind, unit, Form::Stored)),
            _ => float(fixed.unit.symbol()),
        };
    }
    float(unit_of(ty, api)?.symbol())
}

/// The column of a count: the number of a sample, a channel, a frame.
fn counted(api: &ApiBundleOwned, ty: &TypeOwned) -> Option<Held> {
    let of = count_of(ty, api)?;
    let stored = match ty {
        TypeOwned::Struct(item) => parts(&item.fields).first().and_then(|field| number(api, &field.ty)),
        _ => None,
    };
    let whole = stored.filter(|kind| matches!(kind, ColumnKind::Int { .. }));
    let kind = whole.unwrap_or(ColumnKind::Int { min: i128::MIN, max: i128::MAX });
    Some((kind, of.named_symbol().unwrap_or_default(), Form::Counted))
}

/// The kind of the numbers of type `ty`; `None` for a type of no numbers, or of ones no column holds.
fn number(api: &ApiBundleOwned, ty: &TypeOwned) -> Option<ColumnKind> {
    kind_of(&storage_of(ty, api).ok()?)
}

/// The kind of the numbers stored as `base`; `None` for ones no column holds: of 128 bits without a sign, for one.
// spirit-level: allow(function-complexity) one kind per type of number, a split would scatter them
fn kind_of(base: &NumericBaseType) -> Option<ColumnKind> {
    use NumericBaseType as Base;
    let int = |min: i128, max: i128| Some(ColumnKind::Int { min, max });
    match base {
        Base::F32 => Some(ColumnKind::F32),
        Base::F64 => Some(ColumnKind::F64),
        Base::Nibble => int(0, 15),
        Base::U8 => int(0, u8::MAX.into()),
        Base::U16 => int(0, u16::MAX.into()),
        Base::U32 | Base::UNib32 | Base::UVlq32 | Base::ULeb32 => int(0, u32::MAX.into()),
        Base::U64 | Base::UVlq64 | Base::ULeb64 => int(0, u64::MAX.into()),
        Base::UB(bits) => int(0, power_of_two(bits.0)?.checked_sub(1)?),
        _ => signed(base),
    }
}

/// [kind_of] numbers with a sign.
// spirit-level: allow(function-complexity) one kind per type of number, a split would scatter them
fn signed(base: &NumericBaseType) -> Option<ColumnKind> {
    use NumericBaseType as Base;
    let int = |min: i128, max: i128| Some(ColumnKind::Int { min, max });
    match base {
        Base::I8 => int(i8::MIN.into(), i8::MAX.into()),
        Base::I16 => int(i16::MIN.into(), i16::MAX.into()),
        Base::I32 | Base::INib32 | Base::ILeb32 => int(i32::MIN.into(), i32::MAX.into()),
        Base::I64 | Base::ILeb64 => int(i64::MIN.into(), i64::MAX.into()),
        Base::I128 | Base::ILeb128 => int(i128::MIN, i128::MAX),
        Base::IB(bits) => {
            let half = power_of_two(bits.0.checked_sub(1)?)?;
            int(half.checked_neg()?, half.checked_sub(1)?)
        }
        _ => None,
    }
}

/// Two to the power of `bits`, where an `i128` holds it.
fn power_of_two(bits: u8) -> Option<i128> {
    2_i128.checked_pow(bits.into())
}

/// Whether a list of `ty` is bytes.
fn is_byte(api: &ApiBundleOwned, ty: &TypeOwned) -> bool {
    matches!(storage_of(ty, api), Ok(NumericBaseType::U8))
}

impl Typed {
    /// The cell of `item`, a value of the type the columns are of, in a column of `kind`; empty where the item does not
    /// have the part.
    pub(crate) fn cell(&self, api: &ApiBundleOwned, kind: ColumnKind, item: &ValueOwned) -> FieldCell {
        let Some(part) = self.part(item) else { return FieldCell::Empty };
        let cell = match self.form {
            Form::Plain => plain(kind, part),
            Form::Present => Some(FieldCell::Bool(true)),
            Form::Variant => match part {
                ValueOwned::Enum { variant, .. } => Some(FieldCell::Text(variant.clone())),
                _ => None,
            },
            Form::Stored => DynQuantity::from_value(part, &self.ty, api).and_then(|own| own.value.to_i128()).map(FieldCell::Int),
            Form::Measured => DynQuantity::from_value(part, &self.ty, api).map(|own| FieldCell::F64(own.to_f64())),
            Form::Counted => DynCount::from_value(part, &self.ty, api).and_then(|own| own.value.to_i128()).map(FieldCell::Int),
            Form::Json => {
                let text = json(api, &self.ty, part).map_or_else(|| format!("{part:?}"), |json| text_of(&json));
                Some(FieldCell::Text(text))
            }
        };
        cell.unwrap_or(FieldCell::Empty)
    }

    /// The part of `item`; `None` for an item without it.
    fn part<'v>(&self, item: &'v ValueOwned) -> Option<&'v ValueOwned> {
        self.steps.iter().try_fold(present(item)?, |value, step| present(step.down(value)?))
    }
}

impl Step {
    /// What `value` holds one step further; `None` for one that does not hold it.
    fn down<'v>(&self, value: &'v ValueOwned) -> Option<&'v ValueOwned> {
        match (self, value) {
            (Self::Named(name), ValueOwned::Struct { fields } | ValueOwned::Enum { fields, .. }) => match fields {
                FieldsValueOwned::Named(fields) => fields.iter().find(|(own, _)| own == name).map(|(_, value)| value),
                _ => None,
            },
            (Self::At(at), ValueOwned::Struct { fields } | ValueOwned::Enum { fields, .. }) => match fields {
                FieldsValueOwned::Unnamed(fields) => fields.get(*at),
                _ => None,
            },
            (Self::At(at), ValueOwned::Tuple(items)) => items.get(*at),
            (Self::Variant(name), ValueOwned::Enum { variant, .. }) => (variant == name).then_some(value),
            (Self::Ok, ValueOwned::Result(Ok(value))) | (Self::Err, ValueOwned::Result(Err(value))) => Some(&**value),
            _ => None,
        }
    }
}

/// `value`, or what an optional one holds.
fn present(mut value: &ValueOwned) -> Option<&ValueOwned> {
    while let ValueOwned::Option(held) = value {
        value = held.as_deref()?;
    }
    Some(value)
}

/// `value` as a cell of a column of `kind`; `None` for a value of another kind.
fn plain(kind: ColumnKind, value: &ValueOwned) -> Option<FieldCell> {
    match (kind, value) {
        (ColumnKind::Bool, ValueOwned::Bool(flag)) => Some(FieldCell::Bool(*flag)),
        (ColumnKind::Int { .. }, ValueOwned::Numeric(number)) => number.to_i128().map(FieldCell::Int),
        (ColumnKind::F32, ValueOwned::Numeric(number)) => Some(FieldCell::F32(number.as_f32())),
        (ColumnKind::F64, ValueOwned::Numeric(number)) => Some(FieldCell::F64(number.to_f64())),
        (ColumnKind::Text, ValueOwned::String(text)) => Some(FieldCell::Text(text.clone())),
        (ColumnKind::Bytes, ValueOwned::Raw(bytes)) => Some(FieldCell::Bytes(bytes.clone())),
        (ColumnKind::Bytes, ValueOwned::Vec(items) | ValueOwned::Array(items)) => {
            items.iter().map(byte).collect::<Option<Vec<u8>>>().map(FieldCell::Bytes)
        }
        _ => None,
    }
}

/// The byte `value` is.
fn byte(value: &ValueOwned) -> Option<u8> {
    match value {
        ValueOwned::Numeric(number) => u8::try_from(number.to_i128()?).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_has_the_bounds_of_its_type() {
        assert_eq!(kind_of(&NumericBaseType::U16), Some(ColumnKind::Int { min: 0, max: 65_535 }));
        assert_eq!(kind_of(&NumericBaseType::I64), Some(ColumnKind::Int { min: i64::MIN.into(), max: i64::MAX.into() }));
        assert_eq!(kind_of(&NumericBaseType::F32), Some(ColumnKind::F32));
        assert_eq!(kind_of(&NumericBaseType::U128), None, "one past an i128 is told as text");
        assert_eq!((power_of_two(4), power_of_two(200)), (Some(16), None));
    }

    #[test]
    fn a_step_goes_into_its_own_variant_only() {
        let fields = FieldsValueOwned::Named(vec![("rate".to_owned(), ValueOwned::Bool(true))]);
        let fast = ValueOwned::Enum { variant: "Fast".to_owned(), fields };
        let part = |variant: &str| {
            let steps = vec![Step::Variant(variant.to_owned()), Step::Named("rate".to_owned())];
            Typed { steps, form: Form::Plain, ty: TypeOwned::Bool }
        };
        assert_eq!(part("Fast").part(&fast), Some(&ValueOwned::Bool(true)));
        assert_eq!(part("Slow").part(&fast), None);
    }

    #[test]
    fn an_optional_part_that_is_not_there_is_none() {
        let some = ValueOwned::Option(Some(Box::new(ValueOwned::Bool(false))));
        assert_eq!(present(&some), Some(&ValueOwned::Bool(false)));
        assert_eq!(present(&ValueOwned::Option(None)), None);
    }

    #[test]
    fn bytes_are_bytes_and_a_text_is_not() {
        let list = ValueOwned::Array(vec![]);
        assert_eq!(plain(ColumnKind::Bytes, &list), Some(FieldCell::Bytes(vec![])));
        assert_eq!(plain(ColumnKind::Bytes, &ValueOwned::String("01".to_owned())), None);
    }
}
