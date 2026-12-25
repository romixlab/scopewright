//! What a script's process may send the app: any bytes at all.

use sw_link::script::{FromScriptOwned, ToScriptOwned};
use ww_api::prelude::*;

/// Reads `bytes` as a message each way. One that reads must be written and read again as the same bytes: else the app
/// would see another message than the process sent.
pub fn read(bytes: &[u8]) {
    if let Ok(said) = FromScriptOwned::from_ww_bytes_owned(bytes)
        && let Ok(again) = said.to_ww_bytes_owned()
    {
        let read = FromScriptOwned::from_ww_bytes_owned(&again).expect("what was written reads");
        assert_eq!(read.to_ww_bytes_owned().expect("it was written before"), again);
    }
    drop(ToScriptOwned::from_ww_bytes_owned(bytes));
}
