//! The commands of an input (REC-16, REC-17, REC-19), each through the gate.

use crate::Bench;
use crate::hub::{key, role};
use crate::marks::logged;
use crate::record::{of_pw0, record, sources};
use eventfull_audio_in::{FakeEndpoint, FakeInput, FakePace, UMC202HD_ID};
use futures_lite::StreamExt as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, ActorMatch, Decision, DeviceMatchOwned, Effects, LookupError, PolicyOwned, RuleOwned, SourceRefOwned};
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_devices::{Follower, HubPort, Listing, PortError, Route, SOUND_KEY_PREFIX, SoundInput, SoundPort};
use sw_devices_api::Hub as _;
use sw_fake_device::{FakeMeter, FakePortwright};
use sw_mock_portwright::MockPortwright;
use sw_session_api::{
    ChannelReadingOwned, InputBlock, InputFormat, InputInfoOwned, InputRate, InputRecording, InputScaleOwned, InputState, Inputs as _,
    READING_MAX, Session as _, SessionError, SourceKind, SourceReadingOwned, WhenBack,
};
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError, ErrorKind, ItemStream};
use wire_weaver::slot::MountBackend;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Fixed, Millis};

/// The time between two readings, and the time of one.
const EVERY: Millis<u32> = Millis::new(100);
/// The role of the sound card.
const CARD: &str = "mic0";
/// The most readings a test waits for the one it wants: past the second in which a device is looked for again.
const READINGS_MAX: usize = 100;

/// The source of `role` at `path`.
fn source(role: &str, path: &str) -> SourceRefOwned {
    sources(role, &[path]).into_inner().remove(0)
}

/// A stream of values of the fake Portwright under pw0.
fn current() -> SourceRefOwned {
    source("pw0", "plug.current")
}

/// The samples of the sound card.
fn card() -> SourceRefOwned {
    source(CARD, "samples")
}

/// A format of `hertz` at `bits`.
fn format(hertz: u64, bits: u8) -> InputFormat {
    InputFormat {
        rate: InputRate::new(hertz * 1_000),
        bits: Some(Count::new(bits)),
        block: InputBlock::Default,
    }
}

/// A sound card bound to [CARD] and found, not open.
async fn closed_card(bench: &Bench) {
    closed_card_of(bench, Arc::new(FakeInput::new(FakeEndpoint::umc202hd()))).await;
}

/// The card of `input` bound to [CARD] and found, not open.
async fn closed_card_of(bench: &Bench, input: Arc<FakeInput>) {
    bind_card(bench, Arc::new(SoundPort::new(bench.hub.clone(), input))).await;
}

/// The card that `port` finds bound to [CARD].
async fn bind_card(bench: &Bench, port: Arc<dyn HubPort>) {
    bench.commands.use_hub(port);
    let card = key(&format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}"));
    bench.served.hub().bind(&Bench::person(), role(CARD), card).await.expect("the card is found");
}

/// What `session.inputs.list` tells of `source`.
async fn listed(bench: &Bench, source: &SourceRefOwned) -> Option<InputInfoOwned> {
    let inputs = bench.served.session().inputs().list(&Bench::person()).await.expect("listed");
    inputs.into_inner().into_iter().find(|input| input.source == *source)
}

/// The readings of `asked` for `cx`.
pub(crate) async fn follow(
    bench: &Bench,
    cx: &CallContext,
    asked: Vec<SourceRefOwned>,
) -> Result<ItemStream<SourceReadingOwned>, CallError<SessionError>> {
    let asked = MaxLen::new(asked).expect("few sources");
    match bench.served.session().inputs().readings(cx, asked, EVERY, false).await {
        Ok(Ok(((), readings))) => Ok(readings),
        Ok(Err(refused)) => Err(CallError::Api(refused)),
        Err(error) => Err(error.into()),
    }
}

/// The first of `readings` that is as `wanted`.
pub(crate) async fn until(
    readings: &mut ItemStream<SourceReadingOwned>,
    wanted: impl Fn(&SourceReadingOwned) -> bool,
) -> SourceReadingOwned {
    for _ in 0..READINGS_MAX {
        let reading = readings.next().await.expect("the readings go on").expect("no error");
        if wanted(&reading) {
            return reading;
        }
    }
    panic!("no such reading in {READINGS_MAX}");
}

/// The command's own error `answer` gives.
fn refused<T>(answer: Result<T, CallError<SessionError>>) -> SessionError {
    match answer {
        Err(CallError::Api(error)) => error,
        Err(error) => panic!("refused otherwise: {error}"),
        Ok(_) => panic!("not refused"),
    }
}

#[tokio::test(start_paused = true)]
async fn an_input_is_listed_with_its_recording() {
    let bench = Bench::new();
    let before = listed(&bench, &current()).await.expect("a stream of values is an input");
    assert_eq!((before.state, before.when_back, before.recording), (InputState::Closed, WhenBack::Resume, None));
    assert_eq!(before.scale, InputScaleOwned::Open);

    record(&bench, of_pw0(&["plug.current"])).await.expect("records");
    tokio::time::sleep(Duration::from_secs(1)).await;
    let runs = listed(&bench, &current()).await.expect("still listed");
    assert_eq!(runs.state, InputState::Recording);
    let recording = runs.recording.expect("it runs");
    assert_eq!((recording.number, recording.gaps, recording.last_gap), (Count::new(1), Count::new(0), None));
    assert!(recording.length.get() >= 1_000_000_000, "{recording:?}");

    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");
    let after = listed(&bench, &current()).await.expect("still listed");
    assert_eq!(after.state, InputState::Closed);
    assert_eq!(after.recording.expect("the last one").number, Count::new(1));
}

/// A property that is no number has no level to read.
#[tokio::test(start_paused = true)]
async fn a_property_that_is_no_number_is_no_input() {
    let bench = Bench::new();
    bench.commands.mount("m0", Arc::new(FakeMeter::new())).expect("m0 is a role");
    let supply = source("m0", "supply");
    assert_eq!(listed(&bench, &supply).await, None);
    let read = bench.served.session().inputs().reading(&Bench::person(), supply, EVERY).await;
    assert_eq!(refused(read), SessionError::NoReading);
}

/// The power meter of the Portwright gives its voltage and its current in one value: an input of two channels.
#[tokio::test]
async fn the_power_of_a_portwright_is_an_input_with_two_levels() {
    let (bench, mock) = (Bench::new(), MockPortwright::start());
    bench.commands.mount("m0", mock.api()).expect("m0 is a role");
    let power = source("m0", "meter.reading");
    let told = listed(&bench, &power).await.expect("the meter is an input");
    assert_eq!(told.scale, InputScaleOwned::Open);
    let sources = crate::sources::sources(&bench).await;
    let kind = sources.iter().find(|listed| listed.source == power).map(|listed| listed.kind);
    assert_eq!(kind, Some(SourceKind::Meter));
    let totals = source("m0", "meter.totals");
    assert_eq!(listed(&bench, &totals).await, None, "what it keeps is no measurement");

    let mut readings = follow(&bench, &Bench::person(), vec![power]).await.expect("followed");
    mock.advance(Millis::new(100));
    let reading = until(&mut readings, |reading| !reading.channels.is_empty()).await;
    assert_eq!(reading.channels.len(), 2, "{reading:?}");
}

#[tokio::test(start_paused = true)]
async fn a_level_is_followed_without_a_recording() {
    let bench = Bench::new();
    let mut readings = follow(&bench, &Bench::person(), vec![current(), current()]).await.expect("followed");
    bench.device.plug().measure(Fixed::new(120));
    let reading = until(&mut readings, |reading| !reading.channels.is_empty()).await;
    assert_eq!((reading.source, reading.state, reading.recording), (current(), InputState::Listening, None));
    assert!(
        matches!(reading.channels.first(), Some(ChannelReadingOwned::Value { .. })),
        "{:?}",
        reading.channels
    );
    assert_eq!(listed(&bench, &current()).await.expect("listed").state, InputState::Listening);
    let tapes = bench.commands.captures().store().snapshot().expect("a snapshot").runs.len();
    assert_eq!(tapes, 0, "nothing is recorded");

    drop(readings);
    assert_eq!(listed(&bench, &current()).await.expect("listed").state, InputState::Closed, "its last reader left");
}

#[tokio::test(start_paused = true)]
async fn a_reader_sees_the_recording_of_its_input() {
    let bench = Bench::new();
    let mut readings = follow(&bench, &Bench::person(), vec![current()]).await.expect("followed");
    record(&bench, of_pw0(&["plug.current"])).await.expect("records");
    let first = until(&mut readings, |reading| reading.recording.is_some()).await;
    assert_eq!(first.state, InputState::Recording);
    let (first, next) = (first.recording, until(&mut readings, |_| true).await.recording);
    let (first, next) = (first.expect("it runs"), next.expect("it still runs"));
    assert_eq!((next.number, next.since), (first.number, first.since));
    assert!(next.length.get() > first.length.get(), "{first:?} then {next:?}");

    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");
    let after = until(&mut readings, |reading| reading.state == InputState::Listening).await;
    assert_eq!(after.recording, None);
}

/// A reader keeps its place while the device is unplugged, and its other sources go on.
#[tokio::test(start_paused = true)]
async fn a_reader_goes_on_when_the_device_is_back() {
    let bench = Bench::new();
    bench.commands.mount("pw1", Arc::new(FakePortwright::new())).expect("pw1 is a role");
    let other = source("pw1", "plug.current");
    let mut readings = follow(&bench, &Bench::person(), vec![current(), other.clone()]).await.expect("followed");

    bench.commands.unmount("pw0");
    let gone = until(&mut readings, |reading| reading.source == current() && reading.state == InputState::Absent).await;
    assert!(gone.channels.is_empty(), "{:?}", gone.channels);
    until(&mut readings, |reading| reading.source == other && reading.state == InputState::Listening).await;

    bench.commands.mount("pw0", bench.device.clone()).expect("pw0 is a role");
    until(&mut readings, |reading| reading.source == current() && reading.state == InputState::Listening).await;
}

/// The stream of the fake Portwright under pw0 that ends after a few items.
fn ticks() -> SourceRefOwned {
    source("pw0", "ticks")
}

/// What `readings` tell until pw0's `ticks` were opened `opens` times more.
async fn told_over(bench: &Bench, readings: &mut ItemStream<SourceReadingOwned>, opens: u64) -> Vec<SourceReadingOwned> {
    let until = bench.device.ticks().opens().get() + opens;
    let mut told = Vec::new();
    while bench.device.ticks().opens().get() < until {
        assert!(told.len() < READINGS_MAX, "the stream is opened again: {told:?}");
        told.push(readings.next().await.expect("the readings go on").expect("no error"));
    }
    told
}

/// A stream that ends while its device is there is opened again, and its input stands as it did meanwhile.
#[tokio::test(start_paused = true)]
async fn an_input_whose_stream_ends_and_opens_again_keeps_its_state() {
    let bench = Bench::new();
    let mut readings = follow(&bench, &Bench::person(), vec![ticks()]).await.expect("followed");
    let told = told_over(&bench, &mut readings, 4).await;
    assert!(told.len() >= 3, "each time it gives what came: {told:?}");
    assert!(told.iter().all(|reading| reading.state == InputState::Listening), "{told:?}");
    // its items a second count the time it was not open
    assert!(told.iter().skip(1).all(|reading| reading.over.get() >= 900_000_000), "{told:?}");
}

/// The second in which a stream is opened again hides neither that its device left nor that it does not open.
#[tokio::test(start_paused = true)]
async fn an_input_whose_stream_ended_says_soon_that_it_is_gone_or_fails() {
    for (leaves, expected) in [(true, InputState::Absent), (false, InputState::Closed)] {
        let bench = Bench::new();
        let mut readings = follow(&bench, &Bench::person(), vec![ticks()]).await.expect("followed");
        told_over(&bench, &mut readings, 1).await;
        if leaves {
            bench.commands.unmount("pw0");
        } else {
            bench.device.ticks().refuse();
        }
        let since = tokio::time::Instant::now();
        until(&mut readings, |reading| reading.state == expected).await;
        assert!(since.elapsed() <= Duration::from_secs(2), "{expected:?} after {:?}", since.elapsed());
        for _ in 0..20 {
            let state = until(&mut readings, |_| true).await.state;
            assert_eq!(state, expected, "it goes on saying so");
        }
    }
}

/// A device that refuses one of the inputs asked for keeps no level of the others away, and is asked again.
#[tokio::test(start_paused = true)]
async fn an_input_that_refuses_hides_no_other() {
    let bench = Bench::new();
    bench.device.uarts()[0].refuse_rx_once();
    let refuses = source("pw0", "uart[0].rx");
    let mut readings = follow(&bench, &Bench::person(), vec![refuses.clone(), current()]).await.expect("followed");
    let first = until(&mut readings, |reading| reading.source == refuses).await;
    assert_eq!(first.state, InputState::Closed, "it is there and not read");
    until(&mut readings, |reading| reading.source == current() && reading.state == InputState::Listening).await;
    until(&mut readings, |reading| reading.source == refuses && reading.state == InputState::Listening).await;
}

/// A device back without the input is asked again and again, and the log says why once.
#[tokio::test(start_paused = true)]
async fn why_an_input_is_not_read_is_logged_once() {
    let bench = Bench::new();
    let mut readings = follow(&bench, &Bench::person(), vec![current()]).await.expect("followed");
    bench.commands.unmount("pw0");
    until(&mut readings, |reading| reading.state == InputState::Absent).await;

    let told = logged("input.not_told", async {
        bench.commands.mount("pw0", Arc::new(FakeMeter::new())).expect("pw0 is a role");
        // three seconds and more of readings
        for _ in 0..35 {
            let reading = until(&mut readings, |_| true).await;
            assert_ne!(reading.state, InputState::Listening, "the meter has no such input");
        }
    });
    assert_eq!(told.await, 1);
}

/// A device is looked for about once a second, however seldom its readings come.
#[tokio::test(start_paused = true)]
async fn a_slow_reader_sees_at_once_that_its_device_is_back() {
    let bench = Bench::new();
    let (session, cx) = (bench.served.session(), Bench::person());
    let asked = MaxLen::new(vec![current()]).expect("one source");
    let followed = session.inputs().readings(&cx, asked, READING_MAX, false).await.expect("answers");
    let ((), mut readings) = followed.expect("followed");
    bench.commands.unmount("pw0");
    until(&mut readings, |reading| reading.state == InputState::Absent).await;

    bench.commands.mount("pw0", bench.device.clone()).expect("pw0 is a role");
    let back = tokio::time::Instant::now();
    until(&mut readings, |reading| reading.state != InputState::Absent).await;
    assert!(back.elapsed() < Duration::from_secs(5), "{:?}", back.elapsed());
}

/// The recording of an input ends at its own stop, not with the inputs that go on.
#[tokio::test(start_paused = true)]
async fn an_input_stopped_alone_keeps_its_length() {
    let bench = Bench::new();
    record(&bench, of_pw0(&["plug.current", "uart[0].rx"])).await.expect("records");
    tokio::time::sleep(Duration::from_secs(1)).await;
    let alone = Some(sources("pw0", &["plug.current"]));
    let stopped = bench.served.capture().stop(&Bench::person(), alone).await.expect("stops");
    assert!(!stopped.ended, "the other goes on");

    tokio::time::sleep(Duration::from_secs(10)).await;
    let length = listed(&bench, &current()).await.expect("listed").recording.expect("the last one").length;
    assert!((1_000_000_000..2_000_000_000).contains(&length.get()), "{length:?}");
    let other = listed(&bench, &source("pw0", "uart[0].rx")).await.expect("listed").recording.expect("it runs");
    assert!(other.length.get() >= 11_000_000_000, "{other:?}");
}

/// What a reader knows of one recording is not told of the next, however soon that starts.
#[tokio::test(start_paused = true)]
async fn a_reader_sees_that_another_recording_runs() {
    let bench = Bench::new();
    let mut readings = follow(&bench, &Bench::person(), vec![current()]).await.expect("followed");
    record(&bench, of_pw0(&["plug.current"])).await.expect("records");
    let first = until(&mut readings, |reading| reading.recording.is_some()).await.recording.expect("it runs");
    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");
    record(&bench, of_pw0(&["plug.current"])).await.expect("records again");
    let second = until(&mut readings, |_| true).await.recording.expect("the next one runs");
    assert_eq!((first.number, second.number), (Count::new(1), Count::new(2)));
}

#[tokio::test(start_paused = true)]
async fn what_cannot_be_read_is_refused() {
    let bench = Bench::new();
    let cx = Bench::person();
    let unknown = |lookup| SessionError::Lookup { lookup };
    let role = follow(&bench, &cx, vec![source("nobody", "plug.current")]).await;
    assert_eq!(refused(role), unknown(LookupError::UnknownRole));
    let path = follow(&bench, &cx, vec![current(), source("pw0", "plug.nothing")]).await;
    assert_eq!(refused(path), unknown(LookupError::UnknownSource));

    let inputs = bench.served.session();
    for time in [Millis::new(1), Millis::new(READING_MAX.get() + 1)] {
        let error = inputs.inputs().reading(&cx, current(), time).await.expect_err("out of range");
        assert_eq!(error.kind(), Some(ErrorKind::Common), "{error}");
    }
}

/// Listening opens a microphone, so it is an act: a watcher that may only read and edit is refused.
#[tokio::test(start_paused = true)]
async fn a_watcher_without_the_right_is_refused() {
    let bench = Bench::new();
    let mut rules = vec![RuleOwned {
        actor: ActorMatch::Kind(ActorKind::Agent),
        device: DeviceMatchOwned::Any,
        effects: Effects::ACTUATE,
        decision: Decision::Refuse,
    }];
    rules.extend(sw_actors::default_policy().rules.into_inner());
    let policy = PolicyOwned { rules: MaxLen::new(rules).expect("a few rules") };
    bench.served.actors().set_policy(&Bench::person(), policy).await.expect("the person sets it");

    let watcher = Bench::agent();
    let followed = follow(&bench, &watcher, vec![current()]).await.err().expect("refused");
    assert_eq!(followed.kind(), Some(ErrorKind::Denied), "{followed}");
    let session = bench.served.session();
    let read = session.inputs().reading(&watcher, current(), EVERY).await.expect_err("refused");
    assert_eq!(read.kind(), Some(ErrorKind::Denied), "{read}");
    assert!(session.inputs().list(&watcher).await.is_ok(), "it still sees what there is");
    assert_eq!(listed(&bench, &current()).await.expect("listed").state, InputState::Closed, "nothing was opened");
}

#[tokio::test(start_paused = true)]
async fn one_reading_opens_the_input_and_closes_it() {
    let bench = Bench::new();
    let session = bench.served.session();
    let reading = session.inputs().reading(&Bench::person(), current(), EVERY).await.expect("read");
    assert_eq!((reading.source, reading.state), (current(), InputState::Listening));
    assert_eq!(listed(&bench, &current()).await.expect("listed").state, InputState::Closed);

    bench.commands.unmount("pw0");
    let away = session.inputs().reading(&Bench::person(), current(), EVERY).await.expect_err("unplugged");
    assert_eq!(away.kind(), Some(ErrorKind::Unavailable), "{away}");
}

// The fake card has a thread of its own, so its tests run in real time.
#[tokio::test]
async fn a_format_is_set_among_the_choices_of_the_input() {
    let bench = Bench::new();
    closed_card(&bench).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    let inputs = session.inputs();
    inputs.set_format(&cx, card(), format(48_000, 24)).await.expect("one of its choices");
    let set = listed(&bench, &card()).await.expect("listed").format.expect("a card has a rate");
    assert_eq!((set.rate, set.bits), (InputRate::new(48_000_000), Some(Count::new(24))));

    let none = inputs.set_format(&cx, card(), format(12_345, 24)).await;
    assert_eq!(refused(none), SessionError::NoSuchFormat);
    let no_choice = inputs.set_format(&cx, current(), format(48_000, 24)).await;
    assert_eq!(refused(no_choice), SessionError::NoReading);
}

#[tokio::test(start_paused = true)]
async fn no_format_is_set_while_the_input_records() {
    let bench = Bench::new();
    record(&bench, of_pw0(&["plug.current"])).await.expect("records");
    let session = bench.served.session();
    let set = session.inputs().set_format(&Bench::person(), current(), format(48_000, 24)).await;
    assert_eq!(refused(set), SessionError::Records);
}

/// A card nobody opened is offered, and its first reader connects it.
#[tokio::test]
async fn a_closed_card_is_connected_by_its_reader() {
    let bench = Bench::new();
    closed_card(&bench).await;
    let closed = listed(&bench, &card()).await.expect("a found card is listed");
    assert_eq!((closed.state, closed.scale), (InputState::Closed, InputScaleOwned::FullScale));
    assert_eq!(closed.format, None, "its rates are told once it is open");

    let mut readings = follow(&bench, &Bench::person(), vec![card()]).await.expect("connected and followed");
    let reading = until(&mut readings, |reading| reading.state == InputState::Listening).await;
    assert_eq!(reading.channels.len(), 2, "a level per channel");
    assert!(listed(&bench, &card()).await.expect("listed").format.is_some());
}

/// A reader connects a card once: after Disconnect it stays closed until somebody asks anew, also for a reader that never
/// got a level of it (REC-13).
#[tokio::test]
async fn a_disconnected_card_is_not_opened_again_by_its_reader() {
    let mut mute = FakeEndpoint::umc202hd().exclusive_only();
    mute.formats = Vec::new();
    for (endpoint, first) in [(FakeEndpoint::umc202hd(), InputState::Listening), (mute, InputState::Closed)] {
        let bench = Bench::new();
        closed_card_of(&bench, Arc::new(FakeInput::new(endpoint))).await;
        let mut readings = follow(&bench, &Bench::person(), vec![card()]).await.expect("followed");
        until(&mut readings, |reading| reading.state == first).await;
        let is_open = async || {
            let devices = bench.served.hub().devices(&Bench::person()).await.expect("listed").into_inner();
            devices.iter().any(|device| device.state == sw_devices_api::DeviceState::Open)
        };
        assert!(is_open().await, "its first reader connects it");

        bench.served.hub().disconnect(&Bench::person(), role(CARD)).await.expect("disconnects");
        // a device is looked for each second
        for _ in 0..30 {
            until(&mut readings, |_| true).await;
        }
        assert!(!is_open().await, "the reader opened it again: {first:?}");
    }
}

/// Longest a test waits for a card: one that is back is tried once a second.
const COMES_WITHIN: Duration = Duration::from_secs(30);

/// Waits until the sound card is listed as `wanted`, which `what` names.
async fn card_is(bench: &Bench, what: &str, wanted: impl Fn(&InputInfoOwned) -> bool) {
    let looks = async {
        while !listed(bench, &card()).await.is_some_and(|input| wanted(&input)) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    if tokio::time::timeout(COMES_WITHIN, looks).await.is_err() {
        panic!("{what}: the card is {:?}", listed(bench, &card()).await);
    }
}

/// The blocks a test lets out at once: a card tells the length of its take each half second of them.
const BLOCKS: u64 = 60;

/// Lets blocks out of `input` and waits until take `number` of the card has a frame.
async fn plays(bench: &Bench, input: &FakeInput, number: u32) {
    input.release(UMC202HD_ID, BLOCKS);
    let has_frame = |told: InputRecording| told.number.get() == number && told.length.get() > 0;
    card_is(bench, "a frame of the take", |input| input.recording.is_some_and(has_frame)).await;
}

/// Records the sound card on the tape that gathers.
async fn record_card(bench: &Bench) {
    let spec = RecordSpecOwned {
        sources: Some(sources(CARD, &["samples"])),
        onto: RecordOntoOwned::Gathering,
    };
    record(bench, spec).await.expect("records");
}

/// A card unplugged while it records goes on in another take (REC-19): to the person that is one recording with a gap.
#[tokio::test]
async fn the_time_a_card_was_away_is_a_gap_of_its_recording() {
    let bench = Bench::new();
    let (cx, capture) = (Bench::person(), bench.served.capture());
    let input = Arc::new(FakeInput::new(FakeEndpoint::umc202hd().paced(FakePace::Stepped)));
    closed_card_of(&bench, Arc::clone(&input)).await;
    record_card(&bench).await;
    plays(&bench, &input, 1).await;
    input.unplug(UMC202HD_ID).expect("the card is there");
    card_is(&bench, "it waits", |input| input.state == InputState::Waiting).await;
    input.plug(UMC202HD_ID).expect("the card is there");
    card_is(&bench, "it records again", |input| input.state == InputState::Recording).await;
    plays(&bench, &input, 2).await;

    let runs = listed(&bench, &card()).await.and_then(|input| input.recording).expect("it runs");
    assert_eq!(runs.gaps, Count::new(1), "told while it runs: {runs:?}");
    capture.stop(&cx, None).await.expect("stops");
    let ended = listed(&bench, &card()).await.and_then(|input| input.recording).expect("the last one");
    assert_eq!((ended.number, ended.gaps), (Count::new(2), Count::new(1)), "{ended:?}");
    assert!(ended.lost.get() > 0 && ended.length.get() > ended.lost.get(), "{ended:?}");
    assert!(ended.last_gap.is_some_and(|at| at.raw() > ended.since.raw()), "after the first take: {ended:?}");

    record_card(&bench).await;
    plays(&bench, &input, 3).await;
    capture.stop(&cx, None).await.expect("stops");
    let next = listed(&bench, &card()).await.and_then(|input| input.recording).expect("the last one");
    assert_eq!((next.number, next.gaps), (Count::new(3), Count::new(0)), "a recording of its own: {next:?}");
}

/// A port that takes a moment to open a device, and counts how often it is asked to.
struct SlowPort {
    port: SoundPort<FakeInput>,
    opens: AtomicUsize,
}

impl HubPort for SlowPort {
    fn devices(&self) -> BoxFuture<'_, Result<Listing, PortError>> {
        self.port.devices()
    }

    fn follow(&self, follower: Follower) {
        self.port.follow(follower);
    }

    fn open<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        Box::pin(async move {
            self.opens.fetch_add(1, Ordering::Relaxed);
            // the other callers run meanwhile
            tokio::time::sleep(Duration::from_millis(20)).await;
            self.port.open(key).await
        })
    }

    fn close<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        self.port.close(key)
    }

    fn identify<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        self.port.identify(key)
    }

    fn move_to<'a>(&'a self, key: &'a str, to: Route) -> BoxFuture<'a, Result<(), PortError>> {
        self.port.move_to(key, to)
    }

    fn discover(&self) -> BoxFuture<'_, Result<(), PortError>> {
        self.port.discover()
    }

    fn sound(&self, key: &str) -> Option<Arc<dyn SoundInput>> {
        self.port.sound(key)
    }
}

/// A second open would take the card from the reader that opened it first.
#[tokio::test]
async fn two_readers_at_once_open_a_closed_card_once() {
    let bench = Bench::new();
    let input = Arc::new(FakeInput::new(FakeEndpoint::umc202hd()));
    let port = Arc::new(SlowPort {
        port: SoundPort::new(bench.hub.clone(), input),
        opens: AtomicUsize::new(0),
    });
    bind_card(&bench, port.clone()).await;

    let cx = Bench::person();
    let (first, second) = tokio::join!(follow(&bench, &cx, vec![card()]), follow(&bench, &cx, vec![card()]));

    assert_eq!(port.opens.load(Ordering::Relaxed), 1);
    for readings in [first, second] {
        let mut readings = readings.expect("connected and followed");
        until(&mut readings, |reading| reading.state == InputState::Listening).await;
    }
}

#[tokio::test(start_paused = true)]
async fn what_happens_when_a_device_comes_back_is_set() {
    let bench = Bench::new();
    let (session, cx) = (bench.served.session(), Bench::person());
    let inputs = session.inputs();
    for then in [WhenBack::Wait, WhenBack::Resume] {
        inputs.when_back(&cx, current(), then).await.expect("set");
        assert_eq!(listed(&bench, &current()).await.expect("listed").when_back, then);
    }
    let unknown = inputs.when_back(&cx, source("nobody", "samples"), WhenBack::Wait).await;
    assert_eq!(refused(unknown), SessionError::Lookup { lookup: LookupError::UnknownRole });
}
