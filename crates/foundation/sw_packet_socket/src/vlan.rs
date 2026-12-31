//! The VLAN tag of a packet, as the kernel tells it beside the packet.

/// The tag a card took off a packet: the four bytes that stood behind the two addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VlanTag(pub [u8; 4]);

/// Marks of what the kernel tells (`TP_STATUS_VLAN_VALID` and `TP_STATUS_VLAN_TPID_VALID`).
const HAS_TAG: u32 = 1 << 4;
const HAS_KIND: u32 = 1 << 6;
/// The kind of a tag of which the kernel tells none: 802.1Q.
const USUAL_KIND: u16 = 0x8100;

impl VlanTag {
    /// The tag in what the kernel `told` of a packet (`struct tpacket_auxdata`); `None` where the packet had none, or this is
    /// too short to say.
    pub fn read(told: &[u8]) -> Option<Self> {
        let number = |at: usize| told.get(at..)?.first_chunk().copied().map(u16::from_ne_bytes);
        let marks = u32::from_ne_bytes(*told.first_chunk()?);
        // behind the marks, two lengths and two offsets: the tag's number, then its kind
        Self::of(marks, number(16)?, number(18)?)
    }

    /// The tag with this number and `kind`, where the `marks` of the packet say that it had one.
    pub(crate) fn of(marks: u32, tag: u16, kind: u16) -> Option<Self> {
        if marks & HAS_TAG == 0 {
            return None;
        }
        let kind = if marks & HAS_KIND == 0 { USUAL_KIND } else { kind };
        let ([a, b], [c, d]) = (kind.to_be_bytes(), tag.to_be_bytes());
        Some(Self([a, b, c, d]))
    }
}
