//! The entries of a timed batched stream as a request by path gives them, one by one: each the bytes of a
//! `ww_si::Timed<T, u64>`, the time a full count of the steps of the stream's time type, then the value.
//!
//! A track keeps the value alone, the stream's item type `T` as the device's API states it; the time places the item.
//! The client counts that time on across wraps from the first entry it sees, not from the device's boot, as it does a
//! head time, so the same [HeadClock](crate::head::HeadClock) places both.

use std::sync::Arc;
use sw_clock::Stamp;
use wire_weaver::by_path::item_at;
use ww_self::units::{Wrapper, scale_of, wrapper_of};
use ww_self::{ApiBundleOwned, Batching, FieldsOwned, FieldsValueOwned, StreamFnRef, TypeOwned, ValueOwned};
use ww_si::units::Byte;
use ww_si::{Count, Prefix, Second};

/// The field of a `Timed` that holds its time.
const TIME: &str = "t";
/// The field of a `Timed` that holds its value.
const VALUE: &str = "value";
/// Bytes of an entry's time: a full count is a `u64`.
const FULL: Count<Byte, u8> = Count::new(8);

/// How the entries of one timed batched stream split into their time and value.
#[derive(Clone, Debug)]
pub struct TimedEntries {
    api: Arc<ApiBundleOwned>,
    /// `Timed<T, u64>`: what an entry's bytes are.
    entry: TypeOwned,
    /// `T`: what the track keeps of an entry.
    value: TypeOwned,
    /// A step of the time's count, read from the start of an entry.
    stamp: Stamp,
}

/// One entry: when the device took it, counted from the client's zero, and the value's bytes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub(crate) t: Second,
    pub(crate) value: Vec<u8>,
}

impl TimedEntries {
    /// The entries of the stream at `path`; `None` for a stream that is not batched with a time, or whose time has no
    /// fixed step.
    pub fn of(api: &Arc<ApiBundleOwned>, path: &[u32]) -> Option<Self> {
        let stream = item_at(api, path)?.kind.as_stream_fn()?;
        if stream.batched != Some(Batching::Timed) {
            return None;
        }
        let stamp = Stamp::new(FULL, step_of(api, time_ty(api, &stream)?)?)?;
        Some(Self {
            api: api.clone(),
            entry: stream.path_item_ty(api).ok()?,
            value: stream.ty.clone(),
            stamp,
        })
    }

    /// The time and value of `entry`; `None` for bytes that are no entry of the stream.
    pub(crate) fn split(&self, entry: &[u8]) -> Option<Entry> {
        let since = self.stamp.count_of(entry)?;
        let ValueOwned::Struct { fields: FieldsValueOwned::Named(fields) } =
            ValueOwned::des_shrink_wrap_dyn(entry, &self.entry, &self.api).ok()?
        else {
            return None;
        };
        let (_, value) = fields.into_iter().find(|(name, _)| name == VALUE)?;
        let value = value.ser_shrink_wrap_dyn(&self.value, &self.api).ok()?;
        Some(Entry { t: Second::new(Prefix::Nano, since.get()), value })
    }
}

/// The type of an entry's time, the `Tm` of its `Timed<T, Tm>`: an argument of the instance, or once the bundle's
/// generics are instantiated (as a device's are), the type of the instance's field.
fn time_ty<'a>(api: &'a ApiBundleOwned, stream: &StreamFnRef<'a>) -> Option<&'a TypeOwned> {
    if let Some(ty) = stream.batch_time_ty() {
        return Some(ty);
    }
    let TypeOwned::Struct(timed) = stream.batch_item_ty?.get_in_line(api).ok()? else {
        return None;
    };
    let FieldsOwned::Named(fields) = &timed.fields else {
        return None;
    };
    fields.iter().find(|field| field.ident.as_deref() == Some(TIME)).map(|field| &field.ty)
}

/// The length of a step of the point in time `ty`: its coordinate's scale.
fn step_of(api: &ApiBundleOwned, ty: &TypeOwned) -> Option<ww_si::Magnitude> {
    let Wrapper::Point { coord, .. } = wrapper_of(ty, api)? else {
        return None;
    };
    let Wrapper::Fixed { scale, .. } = wrapper_of(coord, api)? else {
        return None;
    };
    scale_of(scale, api).ok()
}
