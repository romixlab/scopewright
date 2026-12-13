//! The time stamp a device puts at the start of each item of a stream, as its API tells it.

use sw_clock::Stamp;
use wire_weaver::by_path::item_at;
use ww_self::units::{Wrapper, origin_of, scale_of, storage_of, wrapper_of};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, FieldsOwned, ItemStructOwned, NumericBaseType, TypeOwned};
use ww_si::Count;
use ww_si::exact_units::{MarkerId, Origin as _};
use ww_si::origins::DeviceBoot;
use ww_si::units::Byte;

/// The stamp of the items of the stream at `path`: that of a `ww_si::Timed` counted from the device's boot. `None` for
/// items without one, or stamped on another time scale.
pub(crate) fn stamp_of(api: &ApiBundleOwned, path: &[u32]) -> Option<Stamp> {
    let Wrapper::Fixed { scale, storage, .. } = wrapper_of(since_boot(api, time_of(api, path)?)?, api)? else {
        return None;
    };
    Stamp::new(size_of(storage_of(storage, api).ok()?)?, scale_of(scale, api).ok()?)
}

/// The type of the time in the items of the stream at `path`, the first field of a `ww_si::Timed`.
fn time_of<'a>(api: &'a ApiBundleOwned, path: &[u32]) -> Option<&'a TypeOwned> {
    let (ApiItemKindOwned::Stream { ty, .. } | ApiItemKindOwned::StreamFn { ty, .. }) = &item_at(api, path)?.kind else {
        return None;
    };
    match ty.get_in_line(api).ok()? {
        TypeOwned::Struct(item) if is_timed(api, item) => match &item.fields {
            FieldsOwned::Named(fields) => Some(&fields.first()?.ty),
            _ => None,
        },
        _ => None,
    }
}

/// What the point in time `ty` is counted in, when it counts from the device's boot.
fn since_boot<'a>(api: &'a ApiBundleOwned, ty: &'a TypeOwned) -> Option<&'a TypeOwned> {
    let Wrapper::Point { origin, coord } = wrapper_of(ty, api)? else {
        return None;
    };
    let origin = origin_of(origin, api).ok()?.id;
    let MarkerId { crate_name, name } = DeviceBoot::ID;
    ((origin.crate_name.as_str(), origin.name.as_str()) == (crate_name, name)).then_some(coord)
}

/// The size of an unsigned integer.
fn size_of(number: NumericBaseType) -> Option<Count<Byte, u8>> {
    let size = match number {
        NumericBaseType::U8 => 1,
        NumericBaseType::U16 => 2,
        NumericBaseType::U32 => 4,
        NumericBaseType::U64 => 8,
        _ => return None,
    };
    Some(Count::new(size))
}

/// Whether `item` is a `ww_si::Timed` of something.
pub(crate) fn is_timed(api: &ApiBundleOwned, item: &ItemStructOwned) -> bool {
    let Some(instance) = &item.instance_of else { return false };
    let Ok((TypeOwned::Struct(generic), krate)) = api.get_ty(instance.type_idx.0) else {
        return false;
    };
    generic.ident == "Timed" && api.crate_name(krate).is_ok_and(|name| name == "ww_si")
}
