//! The numbers a DBC file gives its messages.

use crate::problem::Fault;
use ww_can_bus::CanId;

/// The bit of a file's identifier that says it has 29 bits.
const EXTENDED: u32 = 1 << 31;
/// The identifier of the message that holds the signals of no message, `VECTOR__INDEPENDENT_SIG_MSG`.
pub(crate) const NO_MESSAGE: u32 = 0xC000_0000;

/// The frames of the identifier `id` of a file.
pub(crate) fn id_of(id: u32) -> Result<CanId, Fault> {
    let found = if id & EXTENDED == 0 {
        u16::try_from(id).ok().and_then(CanId::standard)
    } else {
        CanId::extended(id & !EXTENDED)
    };
    found.ok_or(Fault::Identifier(id))
}
