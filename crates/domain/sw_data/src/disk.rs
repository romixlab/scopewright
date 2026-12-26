//! Files between a folder of this PC and a project, in parts, and the room that stays free (DATA-2).

use sw_data_api::{DataError, DiskError};
use ww_si::Bytes;

/// Refuses `adds` bytes that would leave less than `keep` of the `free` ones on the drive. `free` is `None` where the system
/// does not tell; that refuses nothing.
///
/// # Errors
///
/// [DiskError::NoRoom].
pub fn room(free: Option<Bytes<u64>>, keep: Bytes<u64>, adds: Bytes<u64>) -> Result<(), DataError> {
    let is_kept = free.is_none_or(|free| free.get() >= keep.get().saturating_add(adds.get()));
    if is_kept {
        Ok(())
    } else {
        Err(DataError::Disk { why: DiskError::NoRoom { keep } })
    }
}
