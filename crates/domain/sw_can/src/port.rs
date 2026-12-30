//! A bus as the items of `ww_can_bus::Can` a host uses: their paths in a device's API, and the bytes sent to them.

use core::fmt;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{FrameKind, FrameOwned, TxFrameOwned};
use ww_self::{ApiBundleOwned, ApiLevelOwned};
use ww_si::Bytes;

/// The crate of the trait a bus serves.
pub const CAN_CRATE: &str = "ww_can_bus";
/// The trait a bus serves.
pub const CAN_TRAIT: &str = "Can";

/// Most bytes of a frame that is no CAN FD frame.
pub const CLASSIC_DATA_MAX: Bytes<u8> = Bytes::new(8);
/// The lengths a CAN FD frame has past 8 bytes.
const FD_LENGTHS: [usize; 7] = [12, 16, 20, 24, 32, 48, 64];

/// An item of `ww_can_bus::Can` the app uses. None of them changes how the bus runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BusItem {
    /// `capabilities`: what the bus can do.
    Capabilities,
    /// `config`: its bit rates and mode, as they are.
    Config,
    /// `status`: its error state and counters.
    Status,
    /// `rx`: the counted stream of the received frames.
    Rx,
    /// `tx`: the sink of the frames to send.
    Tx,
    /// `bus_errors`: the counted stream of the errors seen on the bus; not every device has it.
    BusErrors,
}

impl BusItem {
    /// Its name in the trait.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Capabilities => "capabilities",
            Self::Config => "config",
            Self::Status => "status",
            Self::Rx => "rx",
            Self::Tx => "tx",
            Self::BusErrors => "bus_errors",
        }
    }
}

/// Whether `level` is `ww_can_bus::Can`.
fn is_can(level: &ApiLevelOwned, model: &ApiBundleOwned) -> bool {
    level.trait_name == CAN_TRAIT && model.crate_name(level.crate_idx.0).is_ok_and(|krate| krate == CAN_CRATE)
}

/// The path of `item` of the bus at the item path `bus` of a device with the API `model`; `None` when there is no CAN bus
/// or the device leaves the item out.
#[must_use]
pub fn item_path(model: &ApiBundleOwned, bus: &[u32], item: BusItem) -> Option<Vec<u32>> {
    let chain = model.item_chain(bus)?;
    let (trait_item, _) = chain.last()?;
    let level = trait_item.get_as_level(model).ok()?;
    if !is_can(level, model) {
        return None;
    }
    let found = level.items.iter().find(|found| found.ident == item.name())?;
    if let ww_self::ApiItemKindOwned::Trait { omitted: Some(omitted), .. } = &trait_item.kind
        && omitted.contains(&found.id)
    {
        return None;
    }
    Some(bus.iter().copied().chain([found.id.0]).collect())
}

/// Why a frame cannot go on a bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameFault {
    /// More than [CLASSIC_DATA_MAX] bytes in a frame that is no CAN FD frame.
    TooLong,
    /// A remote frame asks for data and has none.
    RemoteWithData,
    /// A remote frame asks for at most [CLASSIC_DATA_MAX] bytes.
    RemoteLength,
    /// CAN FD has no frame of this length: 0 to 8, 12, 16, 20, 24, 32, 48 or 64 bytes.
    FdLength,
    /// A frame with a data length code of 9 to 15 has 8 bytes.
    LongDlc,
}

impl fmt::Display for FrameFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLong => "a frame that is no CAN FD frame has at most 8 bytes",
            Self::RemoteWithData => "a remote frame has no data",
            Self::RemoteLength => "a remote frame asks for at most 8 bytes",
            Self::FdLength => "a CAN FD frame has 0 to 8, 12, 16, 20, 24, 32, 48 or 64 bytes",
            Self::LongDlc => "a frame with a length code of 9 to 15 has 8 bytes",
        })
    }
}

impl core::error::Error for FrameFault {}

/// Checks that a bus can carry `frame`. A device pads some lengths by itself; a person who sends 9 bytes is told instead,
/// so that what is on the bus is what was asked for.
///
/// # Errors
///
/// What is wrong with it.
pub fn check(frame: &FrameOwned) -> Result<(), FrameFault> {
    let (len, classic) = (frame.data.len(), usize::from(CLASSIC_DATA_MAX.get()));
    match frame.kind {
        FrameKind::Data if len > classic => Err(FrameFault::TooLong),
        FrameKind::Remote { .. } if len > 0 => Err(FrameFault::RemoteWithData),
        FrameKind::Remote { len } if len.value() > CLASSIC_DATA_MAX.get() => Err(FrameFault::RemoteLength),
        FrameKind::Fd { .. } if len > classic && !FD_LENGTHS.contains(&len) => Err(FrameFault::FdLength),
        FrameKind::DataLongDlc { dlc } if len != classic || dlc.value() <= CLASSIC_DATA_MAX.get() => Err(FrameFault::LongDlc),
        _ => Ok(()),
    }
}

/// `frame` as the item of the `tx` sink, without a marker.
///
/// # Errors
///
/// When it does not encode.
pub fn tx_item(frame: FrameOwned) -> Result<Vec<u8>, ww_api::shrink_wrap::Error> {
    TxFrameOwned { frame, marker: None }.to_ww_bytes_owned()
}

/// A data frame with `data`, as [check] takes it: a CAN FD frame past 8 bytes.
///
/// # Errors
///
/// [FrameFault::FdLength] for a length no frame has.
pub fn data_frame(id: ww_can_bus::CanId, data: &[u8]) -> Result<FrameOwned, FrameFault> {
    let is_fd = data.len() > usize::from(CLASSIC_DATA_MAX.get());
    let kind = if is_fd {
        FrameKind::Fd { brs: true, esi: false }
    } else {
        FrameKind::Data
    };
    let Ok(data) = MaxLen::new(data.to_vec()) else {
        return Err(FrameFault::FdLength);
    };
    let frame = FrameOwned { id, kind, data };
    check(&frame).map(|()| frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::U4;
    use ww_can_bus::CanId;

    fn frame(kind: FrameKind, len: usize) -> FrameOwned {
        FrameOwned {
            id: CanId::standard(0x123).expect("11 bits"),
            kind,
            data: MaxLen::new(vec![0; len]).expect("at most 64 bytes"),
        }
    }

    #[test]
    fn only_a_frame_a_bus_can_carry_is_sent() {
        let fd = FrameKind::Fd { brs: false, esi: false };
        let remote = |len| FrameKind::Remote { len: U4::new(len).expect("4 bits") };
        let long = |dlc| FrameKind::DataLongDlc { dlc: U4::new(dlc).expect("4 bits") };
        for (kind, len, wanted) in [
            (FrameKind::Data, 8, Ok(())),
            (FrameKind::Data, 9, Err(FrameFault::TooLong)),
            (fd, 8, Ok(())),
            (fd, 9, Err(FrameFault::FdLength)),
            (fd, 64, Ok(())),
            (remote(8), 0, Ok(())),
            (remote(9), 0, Err(FrameFault::RemoteLength)),
            (remote(2), 2, Err(FrameFault::RemoteWithData)),
            (long(15), 8, Ok(())),
            (long(15), 7, Err(FrameFault::LongDlc)),
            (long(8), 8, Err(FrameFault::LongDlc)),
        ] {
            assert_eq!(check(&frame(kind, len)), wanted, "{kind:?} with {len} bytes");
        }
    }

    #[test]
    fn data_past_eight_bytes_goes_as_can_fd() {
        let id = CanId::standard(1).expect("11 bits");
        let is_fd = |len| data_frame(id, &vec![0; len]).map(|frame| matches!(frame.kind, FrameKind::Fd { .. }));
        assert_eq!((is_fd(8), is_fd(12)), (Ok(false), Ok(true)));
        assert_eq!(data_frame(id, &[0; 13]), Err(FrameFault::FdLength));
        assert_eq!(data_frame(id, &[0; 65]), Err(FrameFault::FdLength));
    }
}
