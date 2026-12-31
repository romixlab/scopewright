//! CAN frames, as the export of Scopewright and ROS 2's `can_msgs/msg/Frame` have them.

use super::items::{Lane, count};
use super::topic::Counts;
use crate::decode::{Decoder, Fault, Leaf, Sink};
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _, U4};
use ww_can_bus::{CanId, FrameKind, FrameOwned, RxFrameOwned};
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// The most data bytes of a frame that is not CAN FD.
const CLASSIC_BYTES_MAX: usize = 8;

/// Whether the messages of the type `schema` are CAN frames.
pub(super) fn is_frame(schema: &str) -> bool {
    matches!(schema, "scopewright.CanFrame" | "can_msgs/msg/Frame")
}

/// A topic of CAN frames.
#[derive(Debug)]
pub(super) struct Frames {
    pub(super) lane: Lane,
    /// Messages that tell of an error on the bus instead of a frame.
    pub(super) errors: Count<Item, u64>,
    /// Frames that the recording device sent.
    pub(super) sent: Count<Item, u64>,
}

/// The parts of a frame.
#[derive(Debug, Default)]
struct Parts {
    id: u32,
    /// The names of the flags that are set.
    flags: Vec<String>,
    length: Option<u8>,
    data: Vec<u8>,
}

impl Sink for Parts {
    fn leaf(&mut self, path: &str, leaf: Leaf<'_>) {
        match (path, leaf) {
            // one that does not fit is no identifier either
            ("id", Leaf::Whole(id)) => self.id = u32::try_from(id).unwrap_or(u32::MAX),
            ("length" | "dlc", Leaf::Whole(length)) => self.length = u8::try_from(length).ok(),
            ("data", Leaf::Bytes(data)) => data.clone_into(&mut self.data),
            (path, Leaf::Flag(true)) => self.flags.push(path.to_owned()),
            _ => {}
        }
    }

    fn long(&mut self, _path: &str, _length: Count<Item, u64>) {}
}

impl Parts {
    /// Whether the flag `name` is set.
    fn is(&self, name: &str) -> bool {
        self.flags.iter().any(|flag| flag == name)
    }

    /// Its identifier, if a frame can have it.
    fn identifier(&self) -> Option<CanId> {
        if self.is("is_extended") {
            CanId::extended(self.id)
        } else {
            CanId::standard(u16::try_from(self.id).ok()?)
        }
    }

    /// The frame, if a bus can have it.
    fn frame(mut self) -> Option<FrameOwned> {
        let id = self.identifier()?;
        let length = self.length.map_or(self.data.len(), usize::from);
        let kind = if self.is("is_remote") || self.is("is_rtr") {
            self.data.clear();
            FrameKind::Remote { len: U4::new(u8::try_from(length.min(CLASSIC_BYTES_MAX)).ok()?)? }
        } else if self.is("is_fd") {
            FrameKind::Fd { brs: self.is("bit_rate_switch"), esi: self.is("error_state") }
        } else {
            // ROS gives eight bytes of which the length says how many count
            self.data.truncate(length);
            classic(length, &self.data)?
        };
        Some(FrameOwned { id, kind, data: MaxLen::new(self.data).ok()? })
    }
}

/// The kind of a data frame of classic CAN with the length code `length` and `data`; none for more data than it has.
fn classic(length: usize, data: &[u8]) -> Option<FrameKind> {
    if data.len() > CLASSIC_BYTES_MAX {
        return None;
    }
    let is_long = length > CLASSIC_BYTES_MAX && data.len() == CLASSIC_BYTES_MAX;
    let code = u8::try_from(length).ok().and_then(U4::new).filter(|_| is_long);
    Some(code.map_or(FrameKind::Data, |dlc| FrameKind::DataLongDlc { dlc }))
}

impl Frames {
    pub(super) fn new(lane: Lane) -> Self {
        let none = Count::new(0);
        Self { lane, errors: none, sent: none }
    }

    /// Writes the frame `data` at `at`.
    pub(super) fn put(&mut self, decoder: &Decoder, (at, data): (Nanos<i64>, &[u8]), counts: &mut Counts) -> Result<(), Fault> {
        let mut parts = Parts::default();
        decoder.decode(data, &mut parts)?;
        if parts.is("is_error") {
            count(&mut self.errors);
            return Ok(());
        }
        if parts.is("is_sent") {
            count(&mut self.sent);
        }
        let frame = parts.frame().ok_or("it is no frame a CAN bus can have")?;
        let item = RxFrameOwned { frame, filter: None }
            .to_ww_bytes_owned()
            .expect("a frame encodes into a growing buffer");
        self.lane.instant(at, &item, &mut counts.late);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Parts;
    use ww_api::prelude::U4;
    use ww_can_bus::{CanId, FrameKind};

    fn parts(id: u32, length: u8) -> Parts {
        Parts { id, length: Some(length), data: vec![7; 8], ..Parts::default() }
    }

    #[test]
    fn the_length_says_how_many_bytes_count() {
        let frame = parts(0x123, 2).frame().expect("a frame");
        assert_eq!((frame.id, frame.kind), (CanId::standard(0x123).expect("11 bits"), FrameKind::Data));
        assert_eq!(frame.data.into_inner(), [7, 7]);
        let long = parts(1, 12).frame().expect("a frame of a longer length code");
        assert_eq!(
            (long.kind, long.data.into_inner().len()),
            (FrameKind::DataLongDlc { dlc: U4::new(12).expect("4 bits") }, 8)
        );
    }

    #[test]
    fn a_remote_frame_has_no_data_and_a_wrong_identifier_no_frame() {
        let remote = Parts { flags: vec!["is_rtr".to_owned()], ..parts(1, 4) }.frame().expect("a frame");
        assert_eq!(
            (remote.kind, remote.data.into_inner().len()),
            (FrameKind::Remote { len: U4::new(4).expect("4 bits") }, 0)
        );
        assert!(parts(0x800, 1).frame().is_none(), "11 bits do not hold it");
        assert!(Parts { flags: vec!["is_extended".to_owned()], ..parts(0x800, 1) }.frame().is_some());
    }
}
