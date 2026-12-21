//! A sound card's input under a role recorded with the session's streams (DEV-19): its format set through the gate,
//! its samples onto a run of their own that joins the recording's tape, what it told served with its notices.

use crate::Bench;
use crate::hub::{key, role};
use crate::record::{record, sources};
use eventfull_audio_in::{
    Container, FakeEndpoint, FakeInput, FakeStep, Format, MissingOwned, NOTICES_MAX, NoBackend, NoticeOwned, RefusalOwned, SourceOwned,
    TakeOwned, UMC202HD_ID,
};
use eventfull_audio_record::Recording;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_devices::{SOUND_KEY_PREFIX, SoundPort};
use sw_devices_api::{Hub as _, SoundCardsOwned};
use sw_session_api::{RunKind, Session as _, Tapes as _};
use wire_weaver::ww_api::mount::MountNameOwned;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen, SerializeShrinkWrapOwned as _};

/// Item ids of `AudioInputApi`.
const NOTICES: u32 = 3;
const FORMAT: u32 = 4;
const TAKE: u32 = 15;

/// The role the card is bound to.
const ROLE: &str = "mic0";

/// What the UMC202HD delivers at 192 kHz.
const AT_192K: Format = Format::int(192_000, 2, Container::bounded(32), 24).with_mask(0x3);

/// How long the card records: blocks of the fake come every 10 ms.
const RECORDS_FOR: Duration = Duration::from_millis(200);

/// `endpoint` as a sound card of the bench's hub, bound to [ROLE] and mounted; the index of its slot.
async fn card(bench: &Bench, endpoint: FakeEndpoint) -> u32 {
    let port = Arc::new(SoundPort::new(bench.hub.clone(), Arc::new(FakeInput::new(endpoint))));
    bench.commands.use_hub(port);
    let (hub, cx) = (bench.served.hub(), Bench::person());
    hub.bind(&cx, role(ROLE), key(&format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")))
        .await
        .expect("the card is found");
    hub.connect(&cx, role(ROLE)).await.expect("bound");
    let name = MountNameOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
    bench.served.devices_index_of(&cx, name).await.expect("readable").expect("mounted")
}

/// Sets the format a recording of the card in slot `index` takes, as a client does.
async fn set_format(bench: &Bench, index: u32, format: Option<Format>) {
    let bytes = format.to_ww_bytes_owned().expect("encodes");
    let slot = bench.served.devices(&Bench::person(), index).await.expect("mounted");
    slot.write(&Bench::person(), &[FORMAT], bytes).await.expect("written through the gate");
}

/// The notices the card in slot `index` serves.
async fn notices(bench: &Bench, index: u32) -> Vec<NoticeOwned> {
    let slot = bench.served.devices(&Bench::person(), index).await.expect("mounted");
    let bytes = slot.call(&Bench::person(), &[NOTICES], Vec::new()).await.expect("answers");
    let answer = Result::<MaxLen<Vec<NoticeOwned>, NOTICES_MAX>, RefusalOwned>::from_ww_bytes_owned(&bytes);
    answer.expect("decodes").expect("the card answers").into_inner()
}

/// The take the card in slot `index` serves: the one that runs or the last one.
async fn take(bench: &Bench, index: u32) -> Option<TakeOwned> {
    let slot = bench.served.devices(&Bench::person(), index).await.expect("mounted");
    let bytes = slot.call(&Bench::person(), &[TAKE], Vec::new()).await.expect("answers");
    let answer = Result::<Option<TakeOwned>, RefusalOwned>::from_ww_bytes_owned(&bytes);
    answer.expect("decodes").expect("the card answers")
}

/// A recording of the card's samples onto a tape of its own.
fn of_card() -> RecordSpecOwned {
    RecordSpecOwned {
        sources: Some(sources(ROLE, &["samples"])),
        onto: RecordOntoOwned::Own { name: None },
    }
}

#[tokio::test]
async fn a_cards_take_joins_the_recordings_tape_as_delivered() {
    let bench = Bench::new();
    let index = card(&bench, FakeEndpoint::umc202hd().with_step(5, FakeStep::Skip(3))).await;
    set_format(&bench, index, Some(AT_192K)).await;

    let tape = record(&bench, of_card()).await.expect("records");
    tokio::time::sleep(RECORDS_FOR).await;
    let told = notices(&bench, index).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");

    assert!(
        told.iter().any(|notice| matches!(notice, NoticeOwned::Stream { .. })),
        "the skipped blocks told while it ran: {told:?}"
    );
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    let listed = tapes.iter().find(|listed| listed.tape == tape.tape).expect("the recording's tape");
    let take = listed.runs.iter().find(|run| run.kind == RunKind::File).expect("the take joined the tape");
    let captures = bench.commands.captures();
    let recording = Recording::open(captures.store(), take.run).expect("the take's run");
    let source: &SourceOwned = recording.source();
    assert_eq!(source.stream.format, AT_192K, "24 valid bits in 32, as delivered");
    assert_eq!(recording.segments().len(), 2, "the skip a gap between two segments, never filled");
}

#[tokio::test]
async fn a_roles_takes_are_numbered_and_the_card_serves_the_last() {
    let bench = Bench::new();
    let index = card(&bench, FakeEndpoint::umc202hd().with_step(5, FakeStep::Skip(3))).await;
    set_format(&bench, index, Some(AT_192K)).await;
    assert_eq!(take(&bench, index).await, None, "nothing recorded yet");

    for number in 1..=2 {
        record(&bench, of_card()).await.expect("records");
        while take(&bench, index).await.is_none_or(|take| take.number.get() != number || take.length.get() == 0) {
            tokio::task::yield_now().await;
        }
        bench.served.capture().stop(&Bench::person(), None).await.expect("stops");
        let take = take(&bench, index).await.expect("kept after the stop");
        assert_eq!(take.number.get(), number, "counted from 1 over the project's takes of the role");
        assert!(take.stored.get() > 0, "its size in the project: {take:?}");
    }
}

#[tokio::test]
async fn a_card_without_a_format_is_not_recorded_and_says_why() {
    let bench = Bench::new();
    card(&bench, FakeEndpoint::umc202hd()).await;

    let refused = record(&bench, of_card()).await;

    let error = refused.expect_err("no format, no recording").to_string();
    assert!(error.contains("no format is set"), "{error}");
    let state = bench.served.capture().state(&Bench::person()).await.expect("readable");
    assert_eq!(state, sw_capture_api::CaptureState::Idle, "nothing recording");
}

#[tokio::test]
async fn the_sources_say_why_no_sound_card_is_listed_where_no_backend_serves_them() {
    let bench = Bench::new();
    let why = MissingOwned::NotBuilt {
        system: "Linux".to_owned(),
        through: "ALSA or PipeWire".to_owned(),
    };
    bench
        .commands
        .use_hub(Arc::new(SoundPort::new(bench.hub.clone(), Arc::new(NoBackend::new(why.clone())))));

    let sources = bench.served.hub().sources(&Bench::person()).await.expect("the sources");

    let SoundCardsOwned::Off { why: said } = sources.sound else {
        panic!("the sound cards are off: {sources:?}");
    };
    assert_eq!(said.as_str(), why.to_string());
}

#[tokio::test]
async fn the_sources_name_the_backend_that_lists_the_sound_cards() {
    let bench = Bench::new();
    card(&bench, FakeEndpoint::umc202hd()).await;

    let sources = bench.served.hub().sources(&Bench::person()).await.expect("the sources");

    assert!(
        matches!(&sources.sound, SoundCardsOwned::Listed { backend, remote: false } if backend.as_str() == "fake"),
        "{sources:?}"
    );
}

/// A card that goes before its first block leaves no run on the tape, and its clock no place on the session's
/// (TL-279).
#[tokio::test]
async fn a_take_without_a_frame_leaves_nothing_on_the_session() {
    let bench = Bench::new();
    let index = card(&bench, FakeEndpoint::umc202hd().with_step(0, FakeStep::Gone)).await;
    set_format(&bench, index, Some(AT_192K)).await;
    let captures = bench.commands.captures();
    let placed = || captures.store().clock_graph().expect("readable").maps().filter(|map| map.manual).count();
    let before = placed();

    record(&bench, of_card()).await.expect("records");
    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");

    assert_eq!(placed(), before, "the card's clock has no place left");
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    let takes = tapes.iter().flat_map(|tape| tape.runs.iter()).filter(|run| run.kind == RunKind::File);
    assert_eq!(takes.count(), 0, "no take on a tape");
}
