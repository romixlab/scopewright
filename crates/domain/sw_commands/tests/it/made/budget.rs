//! How much scripts and agents add to a session (SCR-1).

use super::{append, item, make, track, tracks, words};
use crate::Bench;
use crate::memory::{MIB, limits, storage};
use sw_api::Scopewright as _;
use sw_capture_api::{Capture as _, TrackKind};
use sw_commands::Limits;
use sw_settings::MemoryFull;
use wire_weaver::call::CallError;

/// Bytes in the text of each item here.
const TEXT_BYTES: usize = 256;
/// Items in each call here.
const CALL_ITEMS: i64 = 64;

#[tokio::test(start_paused = true)]
async fn scripts_fill_a_quarter_of_a_store_that_drops_its_oldest_data() {
    let bench = Bench::in_memory_within(Limits { memory_full: MemoryFull::DropOldest, ..limits(4 * MIB) });
    let asked = tracks(None, vec![track("log", TrackKind::Points, ""), track("more", TrackKind::Points, "")]);
    let made = make(&bench, asked).await;
    let text = "x".repeat(TEXT_BYTES);
    let call = |at: i64| (0..CALL_ITEMS).map(|nth| item(at + nth, words(&text))).collect::<Vec<_>>();
    let mut kept = 0_u64;
    let why = loop {
        match append(&bench, made[0], call(i64::try_from(kept).expect("few"))).await {
            Ok(appended) => kept = appended.items.get(),
            Err(error) => break error,
        }
        assert!(kept * TEXT_BYTES as u64 <= MIB, "{kept} items went past a quarter of the limit");
    };
    assert!(matches!(why, CallError::Unavailable(_)), "it says why: {why:?}");
    assert!(kept > 0, "it took what fits");
    let other = append(&bench, made[1], call(0)).await;
    assert!(matches!(other, Err(CallError::Unavailable(_))), "one budget for every track: {other:?}");
    let held = bench.served.capture().summary(&Bench::agent(), made[0], None).await.expect("a summary");
    assert_eq!(held.items.get(), kept, "the refused call wrote none of its items");
    assert_eq!(storage(&bench).await.dropped.get(), 0, "nothing was pushed out");
}
