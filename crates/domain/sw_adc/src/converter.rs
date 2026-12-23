//! The channels of a device's converter as properties a host observes (ADC-1): the converter answers one reading per
//! call, so [Converter] calls it as often as the observer asks and gives each reading as a value.

use crate::polling::{PERIOD, Polling, Reading, Timer, period};
use crate::tracks::{self, CHANNEL, Measured};
use std::sync::Arc;
use sw_devices::{DeviceStream, Feed, PATH_MAX};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, decode, encode, no_item};
use wire_weaver::call::{BoxFuture, Error, ErrorKind};
use wire_weaver::observe::{Observation, ObserveProperty, ObserveRefusal, ObserveRefused};
use ww_adc::{AdcCapabilitiesOwned, Channel, Index, Prefix};
use ww_self::{ApiBundleOwned, ApiItemKindOwned};
use ww_si::units::Item;
use ww_si::{Count, Micros};

/// The converter's trait and the crate that declares it.
const ADC: (&str, &str) = ("ww_adc", "Adc");

/// The converter of a device, its channels served by the paths of [tracks::api].
///
/// Every request but an observation goes to the device as it is, at the paths of the device's own API, so its clock
/// is read through the same value.
pub struct Converter {
    device: Arc<dyn ByPath>,
    timer: Arc<dyn Timer>,
    /// How often a channel is read for an observer that names no rate.
    usual: Micros<u32>,
    /// The path of the converter's `read`.
    read: Vec<u32>,
    channels: Vec<ChannelTrack>,
    left_out: Count<Item, u64>,
}

/// A channel that can be recorded.
#[derive(Debug, Clone)]
struct ChannelTrack {
    index: Index<Channel, u8>,
    name: String,
    measured: Measured,
    prefix: Prefix,
}

/// Where a device's API has its converter.
struct Found {
    name: String,
    read: Vec<u32>,
    capabilities: Vec<u32>,
}

impl core::fmt::Debug for Converter {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Converter")
            .field("read", &self.read)
            .field("channels", &self.channels)
            .field("left_out", &self.left_out)
            .finish_non_exhaustive()
    }
}

impl Converter {
    /// The converter at the root of `api`, the API of `device`, with the channels it lists; `timer` paces its readings.
    /// `None` for a device without one.
    ///
    /// # Errors
    ///
    /// When the device does not answer with its channels.
    pub async fn of(device: Arc<dyn ByPath>, api: &ApiBundleOwned, cx: &CallContext, timer: Arc<dyn Timer>) -> Result<Option<Self>, Error> {
        let Some(found) = find(api) else { return Ok(None) };
        let answer = match device.request(cx, &found.capabilities, PathOp::Call(Vec::new())).await {
            Ok(answer) => answer.into_bytes()?,
            // a device may leave its converter out
            Err(error) if error.kind() == ErrorKind::Unimplemented => return Ok(None),
            Err(error) => return Err(error),
        };
        let (channels, left_out) = recordable(&found.name, &decode(&answer)?);
        Ok(Some(Self {
            device,
            timer,
            usual: PERIOD,
            read: found.read,
            channels,
            left_out,
        }))
    }

    /// The converter whose channels are read every `usual` for an observer that names no rate, in place of [PERIOD].
    #[must_use]
    pub fn read_every(self, usual: Micros<u32>) -> Self {
        Self { usual, ..self }
    }

    /// The channels as sources of a recording: each a property that is a number.
    pub fn streams(&self) -> Vec<DeviceStream> {
        let stream = |channel: &ChannelTrack| DeviceStream {
            name: channel.name.clone(),
            path: vec![CHANNEL, u32::from(channel.index.get()), channel.measured.property()],
            keys: Vec::new(),
            feed: Feed::Property { batched: false },
            series: true,
            blocked: None,
            arguments: Vec::new(),
        };
        self.channels.iter().map(stream).collect()
    }

    /// How many channels are not among [Self::streams]: their unit has no property, or their name is too long.
    pub fn left_out(&self) -> Count<Item, u64> {
        self.left_out
    }

    /// Observes `asked` of the channel at `level`.
    fn observe(&self, cx: &CallContext, level: &[u32], asked: &[ObserveProperty]) -> Result<PathAnswer, Error> {
        let channel = match level {
            [CHANNEL, index] => self.channels.iter().find(|channel| u32::from(channel.index.get()) == *index),
            _ => None,
        };
        let channel = channel.ok_or_else(|| no_item(level))?;
        let mut granted = Vec::new();
        let mut refused = Vec::new();
        let mut polled = None;
        for property in asked {
            let refusal = if property.index != channel.measured.property() {
                ObserveRefusal::NoSuchIndex
            } else if polled.is_some() {
                ObserveRefusal::Duplicate
            } else if let Some((mode, period)) = period(property.mode, self.usual) {
                granted.push(ObserveProperty { index: property.index, mode });
                polled = Some(period);
                continue;
            } else {
                ObserveRefusal::ModeNotSupported
            };
            refused.push(ObserveRefused { index: property.index, reason: refusal });
        }
        let updates = match polled {
            Some(period) => Polling::new(self.reading(cx, channel)?, self.timer.clone(), period).updates(),
            None => Box::pin(futures_lite::stream::empty()),
        };
        Ok(PathAnswer::Observed(Observation { granted, refused, updates }))
    }

    /// The call that reads `channel`. It has no deadline: the caller's was for the start of the observation.
    fn reading(&self, cx: &CallContext, channel: &ChannelTrack) -> Result<Reading, Error> {
        let mut cx = *cx;
        cx.deadline = None;
        Ok(Reading {
            device: self.device.clone(),
            cx,
            path: self.read.clone(),
            arguments: encode(&channel.index)?,
            measured: channel.measured,
            prefix: channel.prefix,
        })
    }
}

impl ByPath for Converter {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        Some(tracks::api())
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        match op {
            PathOp::Observe(asked) => Box::pin(core::future::ready(self.observe(cx, path, &asked))),
            op => self.device.request(cx, path, op),
        }
    }
}

/// The converter at the root of `api`; `None` without one.
fn find(api: &ApiBundleOwned) -> Option<Found> {
    let omitted = api.root_omitted.as_deref().unwrap_or_default();
    let mut present = api.root.items.iter().filter(|item| !item.is_array() && !omitted.contains(&item.id));
    present.find_map(|item| {
        let ApiItemKindOwned::Trait { trait_idx, .. } = &item.kind else {
            return None;
        };
        let level = api.get_trait(trait_idx.0).ok()?;
        if (api.crate_name(level.crate_idx.0).ok()?, level.trait_name.as_str()) != ADC {
            return None;
        }
        let method = |name: &str| {
            let method = level.items.iter().find(|method| method.ident == name)?;
            Some(vec![item.id.0, method.id.0])
        };
        Some(Found {
            name: item.ident.clone(),
            read: method("read")?,
            capabilities: method("capabilities")?,
        })
    })
}

/// The channels of the converter `converter` that can be recorded, and how many cannot. One whose name is empty or
/// another's too is named by its number.
fn recordable(converter: &str, capabilities: &AdcCapabilitiesOwned) -> (Vec<ChannelTrack>, Count<Item, u64>) {
    let listed = &capabilities.channels;
    let mut channels = Vec::with_capacity(listed.len());
    let mut left_out = 0_u64;
    for (index, info) in (0_u8..).zip(listed.iter()) {
        let own = info.name.as_str();
        let alike = listed.iter().filter(|other| other.name.as_str() == own).count();
        let name = if own.is_empty() || alike > 1 {
            format!("{converter}.channel[{index}]")
        } else {
            format!("{converter}.{own}")
        };
        match Measured::of(&info.unit) {
            Some(measured) if name.len() <= PATH_MAX => {
                channels.push(ChannelTrack { index: Index::new(index), name, measured, prefix: info.prefix })
            }
            _ => left_out += 1,
        }
    }
    (channels, Count::new(left_out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_adc::{ChannelInfoOwned, Fixed, NumericValue};
    use ww_api::prelude::MaxLen;
    use ww_si::units::{Volt, Watt};
    use ww_si::{SIExprOwned, Unit as _, UnitExpr};

    fn info(name: &str, unit: &'static UnitExpr) -> ChannelInfoOwned {
        ChannelInfoOwned {
            name: MaxLen::new(name.to_owned()).expect("a short name"),
            unit: SIExprOwned::from(unit),
            prefix: Prefix::Milli,
            min: NumericValue::I32(0),
            max: NumericValue::I32(3_600),
            bits: Fixed::new(12),
            calibrated: false,
            raw_to_value: None,
        }
    }

    #[test]
    fn a_channel_is_named_by_its_number_where_its_name_does_not_tell_it() {
        let listed = vec![
            info("in", Volt::EXPR),
            info("power", Watt::EXPR),
            info("in", Volt::EXPR),
            info("", Volt::EXPR),
            info("vdda", Volt::EXPR),
        ];
        let capabilities = AdcCapabilitiesOwned {
            channels: MaxLen::new(listed).expect("fewer channels than a converter may have"),
        };
        let (channels, left_out) = recordable("adc", &capabilities);
        let named: Vec<_> = channels.iter().map(|channel| (channel.index.get(), channel.name.as_str())).collect();
        assert_eq!(named, [(0, "adc.channel[0]"), (2, "adc.channel[2]"), (3, "adc.channel[3]"), (4, "adc.vdda")]);
        assert_eq!(left_out, Count::new(1), "no property is a power");
    }
}
