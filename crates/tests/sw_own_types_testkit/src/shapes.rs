//! Definitions of made types, as a program that sends them describes them.

use shrink_wrap::{ElementSize, UNib32};
use ww_numeric::{NumericAnyTypeOwned, NumericBaseType};
use ww_self::{
    ApiBundleOwned, ApiLevelOwned, FieldOwned, FieldsOwned, ItemEnumOwned, ItemStructOwned, Length, Repr, TypeLocationOwned, TypeOwned,
    VariantOwned,
};
use ww_version::{FullVersionOwned, VersionOwned};

pub(crate) fn num(base: NumericBaseType) -> TypeOwned {
    TypeOwned::NumericAny(NumericAnyTypeOwned::Base(base))
}

/// The definition at `index` of the bundle.
pub(crate) fn def(index: u32) -> TypeOwned {
    TypeOwned::OutOfLine { type_idx: UNib32(index) }
}

pub(crate) fn array(places: u32, ty: TypeOwned) -> TypeOwned {
    TypeOwned::Array { len: Length::Fixed(UNib32(places)), ty: Box::new(ty) }
}

pub(crate) fn field(name: &str, ty: TypeOwned) -> FieldOwned {
    FieldOwned {
        ident: Some(name.to_owned()),
        default: None,
        since: None,
        ty,
        docs: vec![format!("The {name}")],
        slot: None,
        series_opaque: false,
    }
}

pub(crate) fn named(fields: Vec<FieldOwned>) -> FieldsOwned {
    FieldsOwned::Named(fields)
}

pub(crate) fn unnamed(ty: TypeOwned) -> FieldsOwned {
    FieldsOwned::Unnamed(vec![FieldOwned { ident: None, docs: vec![], ..field("", ty) }])
}

pub(crate) fn variant(name: &str, discriminant: u32, fields: FieldsOwned) -> VariantOwned {
    VariantOwned {
        docs: vec![],
        ident: name.to_owned(),
        fields,
        discriminant: UNib32(discriminant),
        since: None,
    }
}

pub(crate) fn structure(name: &str, fields: Vec<FieldOwned>) -> TypeOwned {
    TypeOwned::Struct(ItemStructOwned {
        instance_of: None,
        size: ElementSize::Unsized,
        crate_idx: UNib32(0),
        docs: vec![],
        ident: name.to_owned(),
        path: None,
        generics: vec![],
        fields: named(fields),
        sparse: false,
        extra: None,
    })
}

pub(crate) fn choice(name: &str, variants: Vec<VariantOwned>) -> TypeOwned {
    TypeOwned::Enum(ItemEnumOwned {
        instance_of: None,
        future_version: None,
        size: ElementSize::Unsized,
        repr: Repr::UNib32,
        crate_idx: UNib32(0),
        docs: vec![],
        ident: name.to_owned(),
        path: None,
        generics: vec![],
        variants,
    })
}

/// A bundle of `types`, all of the crate `krate`.
pub(crate) fn bundle(krate: &str, types: Vec<TypeOwned>) -> ApiBundleOwned {
    ApiBundleOwned {
        magic: ww_self::MAGIC,
        ww_self_version: ww_self::VERSION,
        root: ApiLevelOwned {
            docs: vec![],
            crate_idx: UNib32(0),
            trait_name: "OwnTypes".to_owned(),
            compact_id: None,
            meta: None,
            items: vec![],
        },
        types: types.into_iter().map(|ty| TypeLocationOwned::InLine { ty, crate_idx: UNib32(0) }).collect(),
        traits: vec![],
        ext_crates: vec![FullVersionOwned::new(krate.to_owned(), VersionOwned::new(1, 0, 0))],
        root_omitted: None,
        wire: None,
        ext_wire: None,
        settings: None,
        moved_types: None,
        detail: None,
        short_name: None,
        bus: None,
    }
}
