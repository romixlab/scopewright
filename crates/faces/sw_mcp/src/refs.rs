//! A track's reference given whole where a command takes its bare id (AI-40): an agent gives back the `track` it has
//! from `capture.tracks`, `{"run": .., "track": ..}`, and need not know which command takes which.

use serde_json::Value;
use std::borrow::Cow;
use ww_self::{ApiBundleOwned, ArgumentOwned, FieldsOwned, TypeOwned, VariantOwned};

/// The crate of the ids, and each id with the field of a whole reference that holds it.
const CRATE: &str = "eventfull_core";
const IDS: [(&str, &str); 2] = [("TrackId", "track"), ("RunId", "run")];
/// The fields of a whole reference, `TrackRef`.
const WHOLE: [&str; 2] = ["run", "track"];

/// `args` as the codec takes them: each whole reference where only an id of it is taken, as that id.
pub(crate) fn bared<'a>(model: &ApiBundleOwned, params: &[ArgumentOwned], mut args: Cow<'a, Value>) -> Cow<'a, Value> {
    for param in params {
        if let Some(bare) = args.get(&param.ident).and_then(|given| bare(model, &param.ty, given)) {
            args.to_mut()[&param.ident] = bare;
        }
    }
    args
}

/// `given` for a value of type `ty` with each whole reference in it bared; `None` when there is none.
fn bare(model: &ApiBundleOwned, ty: &TypeOwned, given: &Value) -> Option<Value> {
    // a value of no parts holds no reference: a recursive type ends here too
    if !(given.is_object() || given.is_array()) {
        return None;
    }
    match ty {
        TypeOwned::OutOfLine { type_idx } => of_named(model, model.get_ty(type_idx.0).ok()?, given),
        TypeOwned::Struct(held) => of_fields(model, &held.fields, given),
        TypeOwned::Enum(held) => of_variant(model, &held.variants, given),
        TypeOwned::Option { some_ty } => bare(model, some_ty, given),
        TypeOwned::MaxLen { ty, .. } => bare(model, ty, given),
        TypeOwned::Vec(ty) => of_items(model, ty, given),
        _ => None,
    }
}

/// [bare] of the type `held` of the crate `from` of `model`: the id itself where it is one of [IDS].
fn of_named(model: &ApiBundleOwned, (held, from): (&TypeOwned, u32), given: &Value) -> Option<Value> {
    match id_field(held).filter(|_| model.crate_version(from).is_ok_and(|from| from.crate_id == CRATE)) {
        Some(field) => is_whole(given).then(|| given[field].clone()),
        None => bare(model, held, given),
    }
}

/// The field of a whole reference that holds an id of type `ty`; `None` for a type not named in [IDS].
fn id_field(ty: &TypeOwned) -> Option<&'static str> {
    let TypeOwned::Struct(held) = ty else { return None };
    IDS.iter().find(|(id, _)| *id == held.ident).map(|(_, field)| *field)
}

/// [bare] of the one of `variants` that `given` names.
fn of_variant(model: &ApiBundleOwned, variants: &[VariantOwned], given: &Value) -> Option<Value> {
    let (name, value) = given.as_object().filter(|variants| variants.len() == 1)?.iter().next()?;
    let variant = variants.iter().find(|variant| variant.ident == *name)?;
    let bared = match &variant.fields {
        // one unnamed field stands for the variant's value itself
        FieldsOwned::Unnamed(fields) if fields.len() == 1 => bare(model, &fields.first()?.ty, value)?,
        fields => of_fields(model, fields, value)?,
    };
    Some(Value::Object([(name.clone(), bared)].into_iter().collect()))
}

/// [bare] of each item of the list `given`, of type `ty`.
fn of_items(model: &ApiBundleOwned, ty: &TypeOwned, given: &Value) -> Option<Value> {
    let items = given.as_array()?;
    let bared: Vec<_> = items.iter().map(|item| bare(model, ty, item)).collect();
    let is_changed = bared.iter().any(Option::is_some);
    is_changed.then(|| bared.into_iter().zip(items).map(|(bared, item)| bared.unwrap_or_else(|| item.clone())).collect())
}

/// [bare] of each of `fields` that `given` holds, by name or by position.
fn of_fields(model: &ApiBundleOwned, fields: &FieldsOwned, given: &Value) -> Option<Value> {
    let (FieldsOwned::Named(fields) | FieldsOwned::Unnamed(fields)) = fields else {
        return None;
    };
    let mut changed: Option<Value> = None;
    for (at, field) in fields.iter().enumerate() {
        let held = match &field.ident {
            Some(name) => given.get(name),
            None => given.get(at),
        };
        let Some(bared) = held.and_then(|held| bare(model, &field.ty, held)) else {
            continue;
        };
        let whole = changed.get_or_insert_with(|| given.clone());
        match &field.ident {
            Some(name) => whole[name] = bared,
            None => whole[at] = bared,
        }
    }
    changed
}

/// Whether `given` is a reference to a track as `capture.tracks` tells it, and nothing else.
fn is_whole(given: &Value) -> bool {
    given
        .as_object()
        .is_some_and(|fields| fields.len() == WHOLE.len() && WHOLE.iter().all(|field| fields.contains_key(*field)))
}
