//! Tables made from a span of a recorded track by `data.derive` (DATA-7).

use crate::Bench;
use core::num::{NonZeroU16, NonZeroU32};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, LimitError, LookupError, SessionTime, TimeRange, TrackRef};
use sw_api::sw_data_api::{
    ConditionSaysOwned, Data as _, DataCellOwned, DataError, DeriveWhatOwned, EntryDetailOwned, NewDerivedOwned, OriginOwned, PathError,
    RowPageOwned, RowPick, RowQueryOwned, TableError,
};
use sw_capture::{EventsTrack, SeriesTrack, Tick, TrackHints};
use sw_items::i2c::{I2C_CALL_PATH, I2C_LABEL, I2cCallOwned, I2cOutcomeOwned};
use sw_items::{ITEMS_VERSION, WIRE};
use sw_session_api::{JobId, JobStateOwned, Project as _, Session as _, SpectrumWindow};
use sw_view_api::View as _;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, ErrorKind};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_i2c::I2cAddress;
use ww_si::{Count, Index, Magnitude, Nanos};
use ww_tape::Element;

/// Nanoseconds from a sample to the next.
const PERIOD: i64 = 1_000_000;

fn bench() -> Bench {
    let bench = Bench::on_files();
    bench.commands.answer_disk_left(Count::new(u64::MAX));
    bench
}

fn at(name: &str) -> DataPathOwned {
    DataPathOwned(MaxLen::new(format!("data/{name}")).expect("a short path"))
}

fn there(name: &str) -> DataRefOwned {
    DataRefOwned { place: DataPlaceOwned::Project, path: at(name) }
}

fn time(ns: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ns))
}

fn range(from: i64, to: i64) -> TimeRange {
    TimeRange { start: time(from), end: time(to) }
}

/// Records `values` from tick `first` on as a run of the one series track of these tests, and shows it.
fn series(bench: &Bench, first: i64, values: &[i16]) -> TrackRef {
    let captures = bench.commands.captures();
    let shape = SeriesTrack {
        label: "ADC",
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element: Element::I16,
        rate: NonZeroU32::new(1_000).expect("a rate"),
        scale: Magnitude::ONE,
    };
    let nonce = u64::try_from(first).expect("a time from 0 on") + 1;
    let mut capture = captures.begin(nonce).expect("a run");
    let run = capture.id();
    let (track, mut writer) = capture.add_series(&shape, Tick(first), TrackHints::default()).expect("a track");
    writer.push_samples(values).expect("written");
    drop(writer);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    TrackRef { run, track }
}

/// Records transactions of a bus, a microsecond each, at `starts`.
fn calls(bench: &Bench, starts: &[i64]) -> TrackRef {
    let captures = bench.commands.captures();
    let shape = EventsTrack {
        label: I2C_LABEL,
        dimensions: &[],
        item_crate: ITEMS_VERSION,
        item_path: I2C_CALL_PATH,
        item_wire: WIRE,
        spans: true,
    };
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    for start in starts {
        let call = I2cCallOwned {
            start: Nanos::new(*start),
            end: Nanos::new(start + 1_000),
            addr: I2cAddress::seven(0x68).expect("7 bits"),
            parts: MaxLen::default(),
            outcome: I2cOutcomeOwned::Done,
        };
        let payload = call.to_ww_bytes_owned().expect("a call encodes");
        writer.push(Tick(*start), Tick(start + 1_000), 0, &payload).expect("written");
    }
    drop(writer);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    TrackRef { run, track }
}

fn new(track: TrackRef, what: DeriveWhatOwned) -> NewDerivedOwned {
    NewDerivedOwned {
        path: at("made"),
        track,
        range: None,
        what,
        note: MaxLen::default(),
        replace: false,
    }
}

async fn derive(bench: &Bench, cx: &CallContext, new: NewDerivedOwned) -> Result<JobId, CallError<DataError>> {
    bench.served.data().derive(cx, new).await
}

/// Makes `new` for the person, to its end.
async fn made(bench: &Bench, new: NewDerivedOwned) {
    let job = derive(bench, &Bench::person(), new).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
}

async fn rows(bench: &Bench) -> RowPageOwned {
    let query = RowQueryOwned {
        at: there("made"),
        columns: MaxLen::default(),
        from: Index::new(0),
        to: None,
        pick: RowPick::Every,
    };
    bench.served.data().rows(&Bench::person(), query).await.expect("a table")
}

async fn detail(bench: &Bench) -> EntryDetailOwned {
    bench.served.data().describe(&Bench::person(), there("made"), None).await.expect("described")
}

/// The numbers of column `at` of `page`.
fn numbers(page: &RowPageOwned, at: usize) -> Vec<f64> {
    let number = |cell: &DataCellOwned| match cell {
        DataCellOwned::Number(value) => *value,
        other => panic!("a number: {other:?}"),
    };
    page.rows.iter().map(|row| number(row.cells.get(at).expect("a cell"))).collect()
}

/// The times of the first column of `page`.
fn times(page: &RowPageOwned) -> Vec<SessionTime> {
    let time = |cell: &DataCellOwned| match cell {
        DataCellOwned::Time(at) => *at,
        other => panic!("a time of the session: {other:?}"),
    };
    page.rows.iter().map(|row| time(row.cells.first().expect("a cell"))).collect()
}

fn refusal(answer: Result<JobId, CallError<DataError>>) -> DataError {
    match answer {
        Err(CallError::Api(error)) => error,
        other => panic!("refused: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn the_samples_of_a_span_become_rows_with_their_times() {
    let bench = bench();
    let track = series(&bench, 0, &[5, 6, 7, 8, 9]);
    let span = range(PERIOD, 4 * PERIOD);
    made(&bench, NewDerivedOwned { range: Some(span), ..new(track, DeriveWhatOwned::Samples) }).await;
    let page = rows(&bench).await;
    assert_eq!(times(&page), [time(PERIOD), time(2 * PERIOD), time(3 * PERIOD)]);
    assert_eq!(numbers(&page, 1), [6.0, 7.0, 8.0]);
    let detail = detail(&bench).await;
    assert_eq!(detail.origin, OriginOwned::Derived { range: span });
    assert_eq!(detail.sources.iter().copied().collect::<Vec<_>>(), [track.run]);
    assert_eq!((detail.stale, detail.info.is_stale), (None, false));
    let says = &detail.conditions.first().expect("the track").says;
    assert!(matches!(says, ConditionSaysOwned::Text(text) if text.contains("ADC")), "{says:?}");
}

#[tokio::test(start_paused = true)]
async fn the_events_of_a_track_become_rows_with_the_fields_asked_for() {
    let bench = bench();
    let track = calls(&bench, &[10_000, 20_000]);
    made(&bench, new(track, DeriveWhatOwned::Events { fields: MaxLen::default() })).await;
    let all = rows(&bench).await;
    assert_eq!(times(&all), [time(10_000), time(20_000)]);
    let names: Vec<&str> = all.columns.iter().map(|column| column.0.as_str()).collect();
    let field = names.last().expect("a field");
    let fields = MaxLen::new(vec![MaxLen::new((*field).to_owned()).expect("short")]).expect("one");
    let one = NewDerivedOwned { replace: true, ..new(track, DeriveWhatOwned::Events { fields }) };
    made(&bench, one).await;
    let page = rows(&bench).await;
    assert!(page.columns.len() < all.columns.len(), "{names:?}");
    assert_eq!(page.columns.last().map(|column| column.0.as_str()), Some(*field));
}

#[tokio::test(start_paused = true)]
async fn a_histogram_counts_every_sample_once() {
    let bench = bench();
    let track = series(&bench, 0, &[0, 1, 1, 2, 4]);
    let what = DeriveWhatOwned::Histogram { field: None, bins: Count::new(4) };
    made(&bench, new(track, what)).await;
    let page = rows(&bench).await;
    assert_eq!(numbers(&page, 0), [0.0, 1.0, 2.0, 3.0]);
    assert_eq!(numbers(&page, 1), [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(numbers(&page, 2), [1.0, 2.0, 1.0, 1.0]);
}

#[tokio::test(start_paused = true)]
async fn a_spectrum_has_a_row_per_frequency_and_says_how_it_was_computed() {
    let bench = bench();
    let values: Vec<i16> = (0..512).map(|at| if at % 2 == 0 { 100 } else { -100 }).collect();
    let track = series(&bench, 0, &values);
    let what = DeriveWhatOwned::Spectrum { size: Count::new(256), window: SpectrumWindow::Hann };
    made(&bench, new(track, what)).await;
    let page = rows(&bench).await;
    let frequencies = numbers(&page, 0);
    assert_eq!((frequencies.len(), frequencies.first(), frequencies.last()), (129, Some(&0.0), Some(&500.0)));
    let detail = detail(&bench).await;
    let names: Vec<&str> = detail.conditions.iter().map(|condition| condition.name.as_str()).collect();
    assert_eq!(names, ["track", "sample rate", "FFT size", "window"]);
}

#[tokio::test(start_paused = true)]
async fn a_track_that_shows_another_recording_makes_its_table_stale_until_it_is_made_again() {
    let bench = bench();
    let track = series(&bench, 0, &[1, 2, 3]);
    made(&bench, new(track, DeriveWhatOwned::Samples)).await;
    assert_eq!(detail(&bench).await.stale, None);
    let later = series(&bench, PERIOD, &[7, 8]);
    assert_eq!(later.track, track.track, "the same lane");
    let stale = detail(&bench).await;
    assert!(stale.info.is_stale);
    assert!(stale.stale.is_some());
    assert_eq!(numbers(&rows(&bench).await, 1), [1.0, 2.0, 3.0], "it is still what it was");

    let again = bench.commands.derived_again(&at("made")).expect("made from a track");
    assert_eq!((again.replace, again.range), (true, None));
    made(&bench, again).await;
    assert_eq!(detail(&bench).await.stale, None);
    assert_eq!(numbers(&rows(&bench).await, 1), [7.0, 8.0], "the later recording shows in place of the earlier");
    let versions = bench.served.data().versions(&Bench::person(), at("made"), None).await.expect("versions");
    assert_eq!(versions.versions.len(), 2, "the old one lies beneath");
}

/// A session counts its time from a zero of its own: the span of a table, its rows' moments and what makes it again follow.
#[tokio::test(start_paused = true)]
async fn a_table_names_the_same_moments_after_its_project_is_opened_on_another_day() {
    const LATER: i64 = 3_600_000_000_000;
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("kept.wwt");
    let first = bench();
    let track = series(&first, 0, &[5, 6, 7, 8]);
    made(
        &first,
        NewDerivedOwned {
            range: Some(range(PERIOD, 3 * PERIOD)),
            ..new(track, DeriveWhatOwned::Samples)
        },
    )
    .await;
    let person = Bench::person();
    first.served.session().project().save_as(&person, crate::project::at(&file)).await.expect("saved");
    let clock = first.commands.captures().session().key();
    drop(first);

    let bench = Bench::on_files_at([8; 16], Tick(crate::WALL_ZERO.0 + LATER));
    bench.served.session().open(&person, crate::project::at(&file)).await.expect("opened");
    // that of the session it opened in
    bench.commands.answer_disk_left(Count::new(u64::MAX));
    let span = range(PERIOD - LATER, 3 * PERIOD - LATER);
    let entry = detail(&bench).await;
    assert_eq!(entry.origin, OriginOwned::Derived { range: span });
    assert_eq!(entry.stale, None, "the same recording shows");
    assert_eq!(bench.commands.derived_again(&at("made")).expect("made from a track").range, Some(span));

    // made again in this session, which has recorded nothing: the times are on the clock of the recording
    let again = bench.commands.derived_again(&at("made")).expect("made from a track");
    made(&bench, again).await;
    let page = rows(&bench).await;
    assert_eq!(times(&page), [time(PERIOD - LATER), time(2 * PERIOD - LATER)]);
    assert_eq!(numbers(&page, 1), [6.0, 7.0]);

    // the times of the rows are on the clock of the session that made them
    bench.commands.show_moments(clock, (Tick(PERIOD), Tick(PERIOD))).expect("placed");
    let view = bench.served.view().get(&person).await.expect("readable");
    assert_eq!(view.cursors.playhead, Some(time(PERIOD - LATER)));
}

#[tokio::test(start_paused = true)]
async fn the_moments_of_rows_wait_for_the_timeline_and_leave_it_where_it_is() {
    let bench = bench();
    let (person, session) = (Bench::person(), bench.commands.focused());
    let clock = bench.commands.captures().session().key();
    let shown = range(0, 10 * PERIOD);
    bench.served.view().show(&person, shown, None).await.expect("shown");
    bench.commands.show_moments(clock, (Tick(PERIOD), Tick(PERIOD))).expect("placed");
    let view = bench.served.view().get(&person).await.expect("readable");
    assert_eq!((view.cursors.playhead, view.visible.range), (Some(time(PERIOD)), shown), "it was in sight");
    assert_eq!(bench.commands.take_timeline_reveals(), [], "the table stays in front");
    tokio::time::advance(core::time::Duration::from_secs(60)).await;
    let followed = bench.commands.take_followed(session, &view).expect("it waits for the timeline");
    assert_eq!(followed.playhead, Some(time(PERIOD)));

    bench.commands.show_moments(clock, (Tick(4 * PERIOD), Tick(2 * PERIOD))).expect("placed");
    let view = bench.served.view().get(&person).await.expect("readable");
    assert_eq!(view.selection.range, Some(range(2 * PERIOD, 4 * PERIOD)), "several rows are a stretch");
    assert_eq!(view.cursors.playhead, Some(time(PERIOD)));
}

#[tokio::test(start_paused = true)]
async fn an_agent_makes_a_table_and_what_cannot_be_made_is_refused_before_a_job() {
    let bench = bench();
    let agent = Bench::agent();
    let track = series(&bench, 0, &[1, 2, 3]);
    let samples = || new(track, DeriveWhatOwned::Samples);
    let job = derive(&bench, &agent, samples()).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let taken = derive(&bench, &agent, samples()).await;
    assert_eq!(refusal(taken), DataError::Path { why: PathError::Taken });

    let free = |what: DeriveWhatOwned| NewDerivedOwned { path: at("other"), ..new(track, what) };
    let events = derive(&bench, &agent, free(DeriveWhatOwned::Events { fields: MaxLen::default() })).await;
    assert_eq!(refusal(events), DataError::WrongTrack);
    let bins = |bins: u32| DeriveWhatOwned::Histogram { field: None, bins: Count::new(bins) };
    let none = derive(&bench, &agent, free(bins(0))).await.expect_err("no bin");
    assert_eq!(none.kind(), Some(ErrorKind::Common));
    let many = refusal(derive(&bench, &agent, free(bins(u32::MAX))).await);
    assert!(matches!(many, DataError::Limit { limit: LimitError::TooMany { .. } }), "{many:?}");
    let nowhere = TrackRef {
        run: sw_api::sw_api_types::RunId { record: [9; 16], nonce: 1 },
        ..track
    };
    let unknown = derive(&bench, &agent, NewDerivedOwned { track: nowhere, ..free(DeriveWhatOwned::Samples) }).await;
    assert_eq!(refusal(unknown), DataError::Lookup { lookup: LookupError::UnknownTrack });
}

#[tokio::test(start_paused = true)]
async fn a_field_no_event_has_is_refused() {
    let bench = bench();
    let track = calls(&bench, &[10_000]);
    let field = MaxLen::new("no such field".to_owned()).expect("short");
    let what = DeriveWhatOwned::Histogram { field: Some(field), bins: Count::new(4) };
    let answer = derive(&bench, &Bench::person(), new(track, what)).await;
    assert_eq!(refusal(answer), DataError::Table { why: TableError::UnknownColumn });
}

#[tokio::test(start_paused = true)]
async fn a_span_where_nothing_was_recorded_leaves_no_table() {
    let bench = bench();
    let track = series(&bench, 0, &[1, 2, 3]);
    let empty = Some(range(50 * PERIOD, 60 * PERIOD));
    let samples = NewDerivedOwned { range: empty, ..new(track, DeriveWhatOwned::Samples) };
    let refused = derive(&bench, &Bench::person(), samples).await.expect_err("nothing is there");
    assert_eq!(refused.kind(), Some(ErrorKind::Common));
    assert!(refused.to_string().contains("no sample over the span"), "{refused}");
    // a bench of its own: the runs of these tests have one number each
    let bench = self::bench();
    let events = NewDerivedOwned {
        range: empty,
        ..new(calls(&bench, &[10_000]), DeriveWhatOwned::Events { fields: MaxLen::default() })
    };
    let ended = bench.ended(derive(&bench, &Bench::person(), events).await.expect("begun")).await;
    assert!(matches!(ended, JobStateOwned::Failed { .. }), "{ended:?}");
    assert!(bench.served.data().describe(&Bench::person(), there("made"), None).await.is_err());
}
