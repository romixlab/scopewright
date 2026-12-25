//! A value a script's process may send the app: any bytes at all.

use sw_link::script::FlatOwned;
use sw_script_process::convert::{flat, value};
use ww_api::prelude::*;

/// Reads `bytes` as a value. One the app takes must go back and be the same there, and be shown.
pub fn read(bytes: &[u8]) {
    let Ok(sent) = FlatOwned::from_ww_bytes_owned(bytes) else { return };
    let Ok(read) = value(sent) else { return };
    drop(format!("{read:?}"));
    // a value at the deepest level the app takes is cut on its way back
    if let Ok(back) = flat(&read)
        && let Ok(again) = value(back.clone())
    {
        // as bytes: a number that is none equals no other
        let bytes = |flat: FlatOwned| flat.to_ww_bytes_owned().expect("it serializes");
        assert_eq!(flat(&again).map(bytes), Ok(bytes(back)), "it settles");
    }
}
