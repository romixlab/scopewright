//! The numbers a DBC file gives its messages.

use crate::problem::Fault;
use ww_can_bus::CanId;

/// The bit of a file's identifier that says it has 29 bits.
const EXTENDED: u32 = 1 << 31;

/// Whether `id` is that of the message that holds the signals of no message, `VECTOR__INDEPENDENT_SIG_MSG`: programs write
/// it with the mark of 29 bits or without.
pub(crate) const fn is_no_message(id: u32) -> bool {
    matches!(id, 0xC000_0000 | 0x4000_0000)
}

/// The frames of the identifier `id` of a file. One that 11 bits do not hold has 29, also where the file does not mark it so,
/// as [is_unmarked] tells: many files are written so.
pub(crate) fn id_of(id: u32) -> Result<CanId, Fault> {
    let found = if id & EXTENDED == 0 {
        standard(id).or_else(|| CanId::extended(id))
    } else {
        CanId::extended(id & !EXTENDED)
    };
    found.ok_or(Fault::Identifier(id))
}

/// Whether `id` needs 29 bits and lacks the mark that says so.
pub(crate) fn is_unmarked(id: u32) -> bool {
    id & EXTENDED == 0 && standard(id).is_none()
}

fn standard(id: u32) -> Option<CanId> {
    u16::try_from(id).ok().and_then(CanId::standard)
}
