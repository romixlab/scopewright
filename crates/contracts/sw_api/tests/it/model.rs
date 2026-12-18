//! The API bundle, loaded once, and the walk over its items.

use std::sync::OnceLock;
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned, TypeLocationOwned, TypeOwned};

/// The bundle of `ScopewrightApi`, with its generics instantiated.
pub fn bundle() -> &'static ApiBundleOwned {
    static BUNDLE: OnceLock<ApiBundleOwned> = OnceLock::new();
    BUNDLE.get_or_init(|| {
        let mut bundle = ApiBundleOwned::from_ww_bytes_owned(&sw_api::SCOPEWRIGHT_API_BUNDLE).expect("the bundle loads");
        ww_self::generics::prepare(&mut bundle).expect("the generics instantiate");
        bundle
    })
}

/// Every item with its dotted path (`session.sources.attach_decoder`), in model order. An area (`ww_impl!`) is walked
/// into and not listed itself.
pub fn items(bundle: &ApiBundleOwned) -> Vec<(String, &ApiItemOwned)> {
    let mut out = Vec::new();
    walk(&bundle.root, "", bundle, &mut out);
    out
}

fn walk<'b>(level: &'b ApiLevelOwned, prefix: &str, bundle: &'b ApiBundleOwned, out: &mut Vec<(String, &'b ApiItemOwned)>) {
    for item in &level.items {
        let path = format!("{prefix}{}", item.ident);
        if matches!(item.kind, ApiItemKindOwned::Trait { .. }) {
            let inner = item.get_as_level(bundle).expect("an area's level is in the bundle");
            walk(inner, &format!("{path}."), bundle, out);
        } else {
            out.push((path, item));
        }
    }
}

/// The named types the Scopewright crates define, with the index the model refers to them by.
pub fn scopewright_types(bundle: &ApiBundleOwned) -> Vec<(u32, String, &TypeOwned)> {
    let mut out = Vec::new();
    for (idx, location) in bundle.types.iter().enumerate() {
        let TypeLocationOwned::InLine { ty, crate_idx } = location else {
            continue;
        };
        let crate_name = bundle.crate_name(crate_idx.0).expect("the type's crate is in the bundle");
        if crate_name.starts_with("sw_") {
            let idx = u32::try_from(idx).expect("fewer than 2^32 types");
            out.push((idx, format!("{crate_name}::{}", type_ident(ty)), ty));
        }
    }
    out
}

/// The name of a struct or enum, `?` for any other type.
pub fn type_ident(ty: &TypeOwned) -> &str {
    match ty {
        TypeOwned::Struct(item) => &item.ident,
        TypeOwned::Enum(item) => &item.ident,
        _ => "?",
    }
}

/// The type the model knows as `crate_name::ident`.
pub fn named(bundle: &ApiBundleOwned, path: &str) -> TypeOwned {
    let (idx, _, _) = scopewright_types(bundle)
        .into_iter()
        .find(|(_, name, _)| name == path)
        .unwrap_or_else(|| panic!("no type {path} in the bundle"));
    TypeOwned::OutOfLine { type_idx: idx.into() }
}
