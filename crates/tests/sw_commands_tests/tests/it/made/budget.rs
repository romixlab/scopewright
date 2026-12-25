//! How much scripts and agents add to a session (SCR-1).

use super::{append, item, make, track, tracks, words};
use crate::Bench;
use crate::memory::{MIB, feed, limits, storage, uarts};
use crate::record::{record, recorded};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_capture_api::{Capture as _, CaptureState, TrackKind};
use sw_commands::Limits;
use sw_settings::MemoryFull;
use wire_weaver::call::CallError;
use ww_si::Count;

/// Bytes in the text of each item here.
const TEXT_BYTES: usize = 256;
/// Items in each call here.
const CALL_ITEMS: i64 = 64;
/// Rounds of 1 KiB recorded here: more than the 7/8 of 1 MiB a script may fill, less than what seals a chunk.
const ROUNDS: u32 = 920;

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

#[tokio::test(start_paused = true)]
async fn what_a_recording_has_not_sealed_yet_leaves_a_script_no_room() {
    let bench = Bench::in_memory_within(limits(MIB));
    let log = make(&bench, tracks(None, vec![track("log", TrackKind::Points, "")])).await[0];
    let tape = record(&bench, uarts()).await.expect("a tape");
    append(&bench, log, vec![item(0, words("before"))]).await.expect("the store is empty still");
    for round in 0..ROUNDS {
        feed(&bench, round, Duration::from_millis(1)).await;
    }
    recorded(&bench, tape, 2 * ROUNDS as usize).await;
    let held = storage(&bench).await;
    assert!(
        held.in_memory.get() < MIB / 2,
        "the recording lies in open chunks, not in the store's count: {held:?}"
    );
    let refused = append(&bench, log, vec![item(1, words("after"))]).await;
    assert!(matches!(refused, Err(CallError::Unavailable(_))), "what is open counts: {refused:?}");
    assert!(!storage(&bench).await.full, "the store refused nothing");
    let state = bench.served.capture().state(&Bench::person()).await.expect("readable");
    assert!(
        matches!(state, CaptureState::Recording { at, .. } if at == tape),
        "the recording goes on: {state:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn the_setting_raises_what_agents_and_scripts_add() {
    let small = Limits { added_max: Count::new(8 << 10), ..limits(4 * MIB) };
    let bench = Bench::in_memory_within(small);
    let log = make(&bench, tracks(None, vec![track("log", TrackKind::Points, "")])).await[0];
    let text = "x".repeat(TEXT_BYTES);
    let call = || (0..CALL_ITEMS).map(|nth| item(nth, words(&text))).collect::<Vec<_>>();
    let refused = append(&bench, log, call()).await.expect_err("16 KiB of 8");
    assert!(format!("{refused:?}").contains("session.added_max"), "it names the setting: {refused:?}");
    bench.commands.set_limits(limits(4 * MIB));
    append(&bench, log, call()).await.expect("the raised limit holds at once");
}
