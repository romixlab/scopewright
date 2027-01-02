//! The decoder of a track as a store keeps it: the API its items are decoded with comes from the run's own bundles.

use crate::ItemDecoder;
use crate::value::ItemType;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_describe::Describers;
use sw_device_capture::DeviceSource;
use ww_api::shrink_wrap::{self, DeserializeShrinkWrapOwned as _};
use ww_self::inline::{SkippedType, skipped_reached};
use ww_self::{ApiBundleOwned, generics};
use ww_tape::{ItemsOwned, TrackDefOwned};

/// The API a run carries for a track is not usable, so its items read as bytes only.
#[derive(Debug)]
pub enum StoredError {
    /// It does not decode.
    Api(shrink_wrap::Error),
    /// It does not hold together where the track points into it.
    Source(Box<dyn core::error::Error + Send + Sync>),
    /// It names this type without its definition, and the items need it.
    Skipped(Box<SkippedType>),
}

impl core::fmt::Display for StoredError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            // the cause has no text of its own
            StoredError::Api(error) => write!(f, "the API the run carries does not decode: {error:?}"),
            StoredError::Source(_) => f.write_str("the API the run carries does not hold together"),
            StoredError::Skipped(ty) => write!(f, "the API the run carries leaves out the definition of {ty}"),
        }
    }
}

impl core::error::Error for StoredError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            StoredError::Api(_) | StoredError::Skipped(_) => None,
            StoredError::Source(error) => Some(&**error),
        }
    }
}

impl ItemDecoder {
    /// The decoder of the items of the track `def` of a run that carries the APIs `bundles`, by hash: as
    /// [ItemDecoder::of_def], which it finds the API for. Of a type nothing tells, the items are bytes.
    ///
    /// # Errors
    ///
    /// [StoredError] when the items need the API of the run and it is not usable.
    pub fn stored(def: &TrackDefOwned, bundles: &BTreeMap<Vec<u8>, Arc<[u8]>>, describers: &Describers) -> Result<Self, StoredError> {
        let without = Self::of_def(def, None, None, describers);
        let hash = match &def.items {
            ItemsOwned::WireWeaver { bundle, .. } => bundle,
            ItemsOwned::ShrinkWrap(ty) => &ty.bundle,
            _ => return Ok(without),
        };
        // a type a describer tells needs no API
        let (ItemType::Untyped, Some(bytes)) = (&without.of, bundles.get(hash)) else {
            return Ok(without);
        };
        let api = Arc::new(ready(bytes)?);
        let source = DeviceSource::stored(def, Arc::clone(&api)).map_err(|error| StoredError::Source(error.into()))?;
        let decoder = Self::of_def(def, source.as_ref(), Some(&api), describers);
        // no item decodes by a type with a part of unknown size
        if let ItemType::Device { api, ty } = &decoder.of
            && let Some(skipped) = skipped_reached(ty, api)
        {
            return Err(StoredError::Skipped(Box::new(skipped)));
        }
        Ok(decoder)
    }
}

/// The API `bytes` hold, each use of a generic type instantiated: a value of a quantity decodes only then. An API that
/// was kept instantiated, as a device's is, stays as it is.
fn ready(bytes: &[u8]) -> Result<ApiBundleOwned, StoredError> {
    let mut api = ApiBundleOwned::from_ww_bytes_owned(bytes).map_err(StoredError::Api)?;
    let instantiated = generics::validate(&api)
        .and_then(|()| generics::instantiate(&mut api))
        .and_then(|()| generics::validate(&api));
    instantiated.map_err(|error| StoredError::Source(error.into()))?;
    Ok(api)
}
