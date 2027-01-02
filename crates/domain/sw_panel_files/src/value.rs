//! The value of a device that a panel names: that of an item, or a field in it, as `meter.reading.current`.

use crate::fit::item;
use crate::number::Measure;
use sw_tree::Path;
use ww_self::generics::substitute;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, FieldOwned, FieldsOwned, FieldsValueOwned, Length, TypeOwned, ValueOwned};

/// A value of a device by where it is: an item has it, as a whole or as a field of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// The path of the item: `meter.reading`.
    pub item: String,
    /// The path of the field in the value of the item: `current`, `limits.0`. `None` for the whole value.
    pub field: Option<String>,
    /// The type of the value, or of the field.
    pub ty: TypeOwned,
    /// The type of all that the item sends.
    whole: TypeOwned,
}

/// A place with the item it is in, and what the API says of a field.
pub(crate) type Found<'m> = (&'m ApiItemOwned, Option<Place>, Option<String>);

impl Place {
    /// The value at `path` of the API `model`; `None` for an item without one, such as a method.
    ///
    /// # Errors
    ///
    /// That the device has nothing of this path, as a sentence.
    pub fn find(path: &str, model: &ApiBundleOwned) -> Result<Option<Self>, String> {
        found(path, model).map(|(_, place, _)| place)
    }

    /// The value here in the `bytes` that the item sent. A field of a part that is absent is absent too.
    ///
    /// # Errors
    ///
    /// That the bytes are no value of the item, in words.
    pub fn read(&self, bytes: &[u8], model: &ApiBundleOwned) -> Result<ValueOwned, String> {
        let whole = ValueOwned::des_shrink_wrap_dyn(bytes, &self.whole, model);
        let whole = whole.map_err(|error| format!("The device sent no value of its type: {error}"))?;
        let Some(field) = &self.field else {
            return Ok(whole);
        };
        let inner = field.split('.').try_fold(whole, inside);
        Ok(inner.unwrap_or(ValueOwned::Option(None)))
    }
}

/// What `path` names in the API `model`: its item, its value, and what the API says of a field.
pub(crate) fn found<'m>(path: &str, model: &'m ApiBundleOwned) -> Result<Found<'m>, String> {
    let (at, field) = Path::split_value(path, model);
    let item = item(at, model)?;
    let (ApiItemKindOwned::Property { ty, .. } | ApiItemKindOwned::Stream { ty, .. }) = &item.kind else {
        return Ok((item, None, None));
    };
    let place = |field: Option<&str>, inner: TypeOwned| Place {
        item: at.to_owned(),
        field: field.map(str::to_owned),
        ty: inner,
        whole: ty.clone(),
    };
    let Some(field) = field else {
        return Ok((item, Some(place(None, ty.clone())), None));
    };
    let (mut inner, mut docs) = (ty.clone(), String::new());
    for name in field.split('.') {
        (inner, docs) = typed(&inner, name, model).ok_or_else(|| format!("{at} has no field {field}"))?;
    }
    Ok((item, Some(place(Some(field), inner)), Some(docs)))
}

/// The type of the part `name` of a value of type `ty`, and what the API says of it. An element of a tuple, or of an array of a
/// fixed length, has its number as its name.
fn typed(ty: &TypeOwned, name: &str, model: &ApiBundleOwned) -> Option<(TypeOwned, String)> {
    match ty {
        TypeOwned::Option { some_ty: inner } | TypeOwned::Box(inner) => return typed(inner, name, model),
        TypeOwned::Instance { type_idx, args } => return field_of(&substitute(model, type_idx.0, args).ok()?, name),
        _ => {}
    }
    // a number with its unit is one value, whatever it is made of
    if Measure::of(ty, model).is_some() {
        return None;
    }
    field_of(ty.get_in_line(model).ok()?, name)
}

/// As [typed], for the definition of a type.
fn field_of(ty: &TypeOwned, name: &str) -> Option<(TypeOwned, String)> {
    let told = |field: &FieldOwned| {
        let lines: Vec<_> = field.docs.iter().map(|line| line.trim()).collect();
        (field.ty.clone(), lines.join(" ").trim().to_owned())
    };
    let plain = |ty: &TypeOwned| (ty.clone(), String::new());
    match ty {
        TypeOwned::Struct(of) => match &of.fields {
            FieldsOwned::Named(fields) => fields.iter().find(|field| !field.is_flag() && field.ident.as_deref() == Some(name)).map(told),
            FieldsOwned::Unnamed(fields) => fields.iter().filter(|field| !field.is_flag()).nth(name.parse().ok()?).map(told),
            FieldsOwned::Unit => None,
        },
        TypeOwned::Tuple(types) => types.get(name.parse::<usize>().ok()?).map(plain),
        TypeOwned::Array { len: Length::Fixed(len), ty } => (name.parse::<u32>().ok()? < len.0).then(|| plain(ty)),
        _ => None,
    }
}

/// The part `name` of `value`; `None` where it is absent.
fn inside(value: ValueOwned, name: &str) -> Option<ValueOwned> {
    match value {
        ValueOwned::Option(inner) => inside(*inner?, name),
        ValueOwned::Struct { fields: FieldsValueOwned::Named(fields) } => {
            fields.into_iter().find(|(field, _)| field == name).map(|(_, value)| value)
        }
        ValueOwned::Struct { fields: FieldsValueOwned::Unnamed(values) } | ValueOwned::Tuple(values) | ValueOwned::Array(values) => {
            values.into_iter().nth(name.parse().ok()?)
        }
        _ => None,
    }
}
