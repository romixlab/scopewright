//! The session and capture areas through the gate: the one session, its tapes, and a recording with no source.

use crate::Bench;
use core::time::Duration;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, SessionId, TapeRun};
use sw_capture_api::{Capture as _, CaptureError, CaptureState, RecordOntoOwned, RecordSpecOwned};
use sw_commands::{SESSION, UNTITLED};
use sw_fake_device::{vbus_cycle_args, vbus_cycle_path};
use sw_session_api::{JobId, Jobs as _, Session as _, SessionError, Tapes as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// The area's own error a call answered with.
pub(crate) fn refused<T, E>(reply: Result<T, CallError<E>>) -> Option<E> {
    match reply {
        Err(CallError::Api(error)) => Some(error),
        _ => None,
    }
}

pub(crate) fn name(text: &str) -> MaxLen<String, 64> {
    MaxLen::new(text.to_owned()).expect("short")
}

/// The person cycles VBUS: an act, which opens a bench tape. Its id.
pub(crate) async fn cycle(bench: &Bench) -> TapeRun {
    let cx = Bench::person();
    let slot = bench.served.devices(&cx, bench.index).await.expect("pw0 is there");
    let args = vbus_cycle_args(Millis::new(200)).expect("the arguments serialize");
    slot.call(&cx, &vbus_cycle_path(), args).await.expect("the cycle runs");
    let tapes = bench.served.session().tapes().list(&cx).await.expect("readable");
    let tape = tapes.last().expect("the act opened a tape");
    let run = tape.runs.last().expect("the act opened a run");
    TapeRun { tape: tape.tape, run: run.run }
}

#[tokio::test(start_paused = true)]
async fn the_process_holds_one_session_without_jobs() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::agent();
    let current = session.current(&cx).await.expect("the one session");
    assert_eq!((current.id, current.name.as_str(), current.unsaved), (SESSION, UNTITLED, false));
    assert_eq!(session.list(&cx).await.expect("readable").into_inner(), [current]);
    session.attach(&cx, SESSION).await.expect("the session there is");
    assert!(matches!(session.attach(&cx, SessionId(9)).await, Err(CallError::Common(_))), "no such session");
    assert!(session.jobs().list(&cx).await.expect("readable").is_empty());
    assert_eq!(refused(session.jobs().one(&cx, JobId(1)).await), Some(SessionError::UnknownJob));
    assert_eq!(refused(session.jobs().cancel(&cx, JobId(1)).await), Some(SessionError::UnknownJob));
}

/// SCR-3: a program matches its own clock with it.
#[tokio::test(start_paused = true)]
async fn the_session_tells_its_time() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::agent();
    let first = session.now(&cx).await.expect("told");
    assert_eq!(first, bench.commands.now(), "the clock its tracks lie on");
    tokio::time::advance(Duration::from_millis(1_500)).await;
    let later = session.now(&cx).await.expect("told");
    assert_eq!(later.raw() - first.raw(), 1_500_000_000);
}

#[tokio::test(start_paused = true)]
async fn an_act_opens_a_tape_the_person_renames() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let tape = cycle(&bench).await;
    let tapes = session.tapes().list(&cx).await.expect("readable");
    let [info] = tapes.as_slice() else { panic!("one tape: {tapes:?}") };
    assert_eq!((info.name.as_str(), info.end), ("tape-1", None), "a bench tape is written on");
    assert!(session.current(&cx).await.expect("the one session").unsaved, "nothing saves the tape");

    session.tapes().rename(&cx, tape.tape, name("plug test")).await.expect("a tape of the session");
    assert_eq!(session.tapes().list(&cx).await.expect("readable")[0].name.as_str(), "plug test");
    assert!(
        matches!(session.tapes().rename(&cx, tape.tape, name(" ")).await, Err(CallError::Common(_))),
        "a blank name"
    );
    session.tapes().remove(&cx, tape.tape).await.expect("removed");
    let unknown = Some(SessionError::Lookup { lookup: LookupError::UnknownTape });
    assert_eq!(refused(session.tapes().rename(&cx, tape.tape, name("gone")).await), unknown);
}

#[tokio::test(start_paused = true)]
async fn an_agents_remove_tape_asks_the_person_first() {
    let bench = Bench::new();
    let tape = cycle(&bench).await;
    let served = Arc::clone(&bench.served);
    let call = tokio::spawn(async move { served.session().tapes().remove(&Bench::agent(), tape.tape).await });
    let pending = bench.pending().await;
    assert_eq!(pending[0].path.as_str(), "session.tapes.remove");
    assert_eq!(
        bench.served.session().tapes().list(&Bench::person()).await.expect("readable").len(),
        1,
        "kept until the answer"
    );
    bench.approve_next().await;
    call.await.expect("the task ends").expect("approved");
    assert!(bench.served.session().tapes().list(&Bench::person()).await.expect("readable").is_empty());
    assert!(bench.acts().await.is_empty(), "the tape's acts went with it");
}

#[tokio::test(start_paused = true)]
async fn nothing_records_without_a_live_source() {
    let bench = Bench::new();
    bench.commands.unmount("pw0");
    let capture = bench.served.capture();
    let cx = Bench::person();
    let all = RecordSpecOwned { sources: None, onto: RecordOntoOwned::Gathering };
    assert_eq!(refused(capture.record(&cx, all).await), Some(CaptureError::NoSources.into()));
    assert_eq!(capture.state(&cx).await.expect("readable"), CaptureState::Idle);
    assert_eq!(refused(capture.stop(&cx, None).await), Some(CaptureError::NotRecording));
}
