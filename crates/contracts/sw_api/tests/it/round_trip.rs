//! Every argument list, result and stream item, and every variant of every Scopewright type, goes to JSON and back
//! to the same bytes.

use crate::model::{bundle, items, scopewright_types};
use ww_json::Codec;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ArgumentOwned, FieldsOwned, FieldsValueOwned, TypeOwned, ValueOwned, units};

/// How deep a sample fills options and lists; deeper, they stay empty.
const SAMPLE_DEPTH_MAX: usize = 6;

/// A value of `ty`. `filled`: every option set, one element in every list and text in every string, so the JSON
/// covers more than the empty value does. An enum takes its first variant, a result its `Ok`; [variants] covers
/// the others.
fn sample(ty: &TypeOwned, bundle: &ApiBundleOwned, depth: usize, filled: bool) -> ValueOwned {
    let filled = filled && depth < SAMPLE_DEPTH_MAX;
    if let Some(least) = least_above_zero(ty, bundle) {
        return least;
    }
    match ty {
        // Its number is kept in the storage a device picks, which JSON does not tell: a sample has the one JSON gives.
        TypeOwned::OutOfLine { .. } if is_quantity(ty, bundle) => {
            let codec = Codec::new(bundle);
            let zero = ValueOwned::default(ty, bundle).expect("a quantity has a default");
            let json = codec.to_json(&zero, ty).expect("a quantity as text");
            codec.from_json(&json, ty).expect("the text of a quantity")
        }
        TypeOwned::OutOfLine { type_idx } => {
            let inner = bundle.get_ty(type_idx.0).expect("the type is in the bundle").0;
            sample(inner, bundle, depth + 1, filled)
        }
        // A quantity's fields hang together (its unit decides its value's form): it takes its default, `0`.
        TypeOwned::Struct(item) if item.ident == "AnyQuantity" => ValueOwned::default(ty, bundle).expect("a quantity has a default"),
        TypeOwned::String if filled => ValueOwned::String("pw0".to_owned()),
        TypeOwned::MaxLen { ty, .. } | TypeOwned::Box(ty) => sample(ty, bundle, depth + 1, filled),
        TypeOwned::Vec(inner) if filled => ValueOwned::Vec(vec![sample(inner, bundle, depth + 1, filled)]),
        TypeOwned::Option { some_ty } if filled => ValueOwned::Option(Some(Box::new(sample(some_ty, bundle, depth + 1, filled)))),
        TypeOwned::Struct(item) => ValueOwned::Struct { fields: sample_fields(&item.fields, bundle, depth, filled) },
        TypeOwned::Enum(item) => {
            let variant = item.variants.first().expect("an enum has a variant");
            ValueOwned::Enum {
                variant: variant.ident.clone(),
                fields: sample_fields(&variant.fields, bundle, depth, filled),
            }
        }
        TypeOwned::Result { ok_ty, .. } => ValueOwned::Result(Ok(Box::new(sample(ok_ty, bundle, depth + 1, filled)))),
        _ => ValueOwned::default(ty, bundle).expect("every type has a default"),
    }
}

/// Whether `ty` is a `ww_si::Quantity` of some unit.
fn is_quantity(ty: &TypeOwned, bundle: &ApiBundleOwned) -> bool {
    matches!(ty.get_in_line(bundle), Ok(TypeOwned::Struct(item)) if item.ident.starts_with("Quantity<"))
}

/// The least value of a quantity that leaves 0 out, by its bounds, such as a width of 1 to 4 bytes, or as it counts from 1,
/// such as the number of a line: its default, 0, is no value of it.
fn least_above_zero(ty: &TypeOwned, bundle: &ApiBundleOwned) -> Option<ValueOwned> {
    let wrapper = units::wrapper_of(ty, bundle)?;
    let least = if matches!(wrapper, units::Wrapper::IndexFrom1 { .. }) {
        1
    } else {
        match units::bounds_of(wrapper.bounds_ty()?, bundle).ok()?.min? {
            units::Bound::Int(least) if least > 0 => least,
            _ => return None,
        }
    };
    let TypeOwned::Struct(item) = ty.get_in_line(bundle).ok()? else {
        return None;
    };
    let mut fields = sample_fields(&item.fields, bundle, 0, false);
    let numbers: Vec<&mut ValueOwned> = match &mut fields {
        FieldsValueOwned::Named(fields) => fields.iter_mut().map(|(_, value)| value).collect(),
        FieldsValueOwned::Unnamed(fields) => fields.iter_mut().collect(),
        FieldsValueOwned::Unit => Vec::new(),
    };
    for number in numbers {
        if let ValueOwned::Numeric(number) = number {
            *number = number.ty().from_i128(least).expect("the bound is a number of the type");
        }
    }
    Some(ValueOwned::Struct { fields })
}

fn sample_fields(fields: &FieldsOwned, bundle: &ApiBundleOwned, depth: usize, filled: bool) -> FieldsValueOwned {
    let one = |ty: &TypeOwned| sample(ty, bundle, depth + 1, filled);
    match fields {
        FieldsOwned::Named(fields) => {
            FieldsValueOwned::Named(fields.iter().map(|f| (f.ident.clone().expect("a named field"), one(&f.ty))).collect())
        }
        FieldsOwned::Unnamed(fields) => FieldsValueOwned::Unnamed(fields.iter().map(|f| one(&f.ty)).collect()),
        FieldsOwned::Unit => FieldsValueOwned::Unit,
    }
}

/// The empty and the filled sample of `ty`, and for an enum a filled sample of every variant. A result gets these
/// of its `Ok` and of its `Err` type.
fn variants(ty: &TypeOwned, bundle: &ApiBundleOwned) -> Vec<ValueOwned> {
    let resolved = match ty {
        TypeOwned::OutOfLine { type_idx } => bundle.get_ty(type_idx.0).expect("the type is in the bundle").0,
        other => other,
    };
    match resolved {
        TypeOwned::Result { ok_ty, err_ty } => {
            let oks = variants(ok_ty, bundle).into_iter().map(|v| ValueOwned::Result(Ok(Box::new(v))));
            let errs = variants(err_ty, bundle).into_iter().map(|v| ValueOwned::Result(Err(Box::new(v))));
            oks.chain(errs).collect()
        }
        TypeOwned::Enum(item) => item
            .variants
            .iter()
            .flat_map(|variant| {
                [false, true].map(|filled| ValueOwned::Enum {
                    variant: variant.ident.clone(),
                    fields: sample_fields(&variant.fields, bundle, 0, filled),
                })
            })
            .collect(),
        _ => vec![sample(ty, bundle, 0, false), sample(ty, bundle, 0, true)],
    }
}

fn value_round_trip(codec: &Codec<'_>, value: &ValueOwned, ty: &TypeOwned, what: &str) {
    let bundle = bundle();
    let bytes = value.ser_shrink_wrap_dyn(ty, bundle).unwrap_or_else(|e| panic!("{what}: {e:#}"));
    let json = codec.to_json(value, ty).unwrap_or_else(|e| panic!("{what}: {e}"));
    let back = codec.from_json(&json, ty).unwrap_or_else(|e| panic!("{what}: {e} in {json}"));
    let again = back.ser_shrink_wrap_dyn(ty, bundle).unwrap_or_else(|e| panic!("{what}: {e:#}"));
    assert_eq!(bytes, again, "{what}: {json}");
}

fn args_round_trip(codec: &Codec<'_>, args: &[ArgumentOwned], what: &str) {
    let bundle = bundle();
    let fields = ArgumentOwned::as_fields(args, bundle).expect("the arguments are fields");
    let lists = [
        fields.iter().map(|f| sample(&f.ty, bundle, 0, false)).collect::<Vec<_>>(),
        fields.iter().map(|f| sample(&f.ty, bundle, 0, true)).collect(),
    ];
    for values in lists {
        let bytes = ValueOwned::ser_args_dyn(&values, args, bundle).unwrap_or_else(|e| panic!("{what}: {e:#}"));
        let json = codec.args_to_json(&values, args).unwrap_or_else(|e| panic!("{what}: {e}"));
        let back = codec.args_from_json(&json, args).unwrap_or_else(|e| panic!("{what}: {e} in {json}"));
        let again = ValueOwned::ser_args_dyn(&back, args, bundle).unwrap_or_else(|e| panic!("{what}: {e:#}"));
        assert_eq!(bytes, again, "{what}: {json}");
    }
}

#[test]
fn every_command_round_trips() {
    let bundle = bundle();
    let codec = Codec::new(bundle);
    let mut commands = 0_usize;
    for (path, item) in items(bundle) {
        match &item.kind {
            ApiItemKindOwned::Method { args, return_ty, .. } => {
                commands += 1;
                args_round_trip(&codec, args, &format!("{path} arguments"));
                for value in return_ty.iter().flat_map(|ty| variants(ty, bundle)) {
                    value_round_trip(&codec, &value, return_ty.as_ref().expect("a result"), &format!("{path} result"));
                }
            }
            ApiItemKindOwned::StreamFn { ty, args, return_ty, .. } => {
                commands += 1;
                args_round_trip(&codec, args, &format!("{path} arguments"));
                for value in return_ty.iter().flat_map(|ty| variants(ty, bundle)) {
                    value_round_trip(&codec, &value, return_ty.as_ref().expect("a result"), &format!("{path} result"));
                }
                for value in variants(ty, bundle) {
                    value_round_trip(&codec, &value, ty, &format!("{path} item"));
                }
            }
            ApiItemKindOwned::Keys { key, .. } => {
                for value in variants(key, bundle) {
                    value_round_trip(&codec, &value, key, &format!("{path} key"));
                }
            }
            _ => {}
        }
    }
    assert!(commands >= 70, "only {commands} commands: an area is missing");
}

#[test]
fn every_variant_of_every_type_round_trips() {
    let bundle = bundle();
    let codec = Codec::new(bundle);
    let types = scopewright_types(bundle);
    assert!(types.len() >= 90, "only {} Scopewright types in the bundle", types.len());
    for (idx, name, _) in types {
        let ty = TypeOwned::OutOfLine { type_idx: idx.into() };
        for value in variants(&ty, bundle) {
            value_round_trip(&codec, &value, &ty, &name);
        }
    }
}

#[test]
fn the_root_has_the_nine_areas_and_the_devices_mount() {
    let names: Vec<&str> = bundle().root.items.iter().map(|i| i.ident.as_str()).collect();
    assert_eq!(
        names,
        [
            "session",
            "capture",
            "hub",
            "view",
            "layouts",
            "library",
            "actors",
            "updates",
            "scripts",
            "picture",
            "areas",
            "reports",
            "data",
            "charts",
            "net",
            "firmware",
            "camera",
            "poses",
            "traffic",
            "share",
            "panels",
            "devices",
            "devices_keys"
        ]
    );
}
