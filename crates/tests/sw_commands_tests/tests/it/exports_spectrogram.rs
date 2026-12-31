//! A spectrogram's lane as a file (FILE-15): offered of that lane alone, read back as the store holds it, and counted
//! before the start, so a workbook can refuse too many rows.

use crate::Bench;
use crate::analyses::analysed;
use crate::sound::path;
use crate::spectrogram::{SMALL, sound};
use sw_analyses_api::{Analyses as _, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::{TrackId, TrackRef};
use sw_exports_api::{EXPORT_FORMAT_ID_MAX, ExportKind, ExportOfferOwned, ExportShown, ExportWhatOwned, Exports as _, SpectrogramExport};
use sw_session_api::{JobStateOwned, Session as _};
use ww_api::prelude::MaxLen;

fn id(format: &str) -> MaxLen<String, EXPORT_FORMAT_ID_MAX> {
    MaxLen::new(format!("tech.vhrd.scopewright/{format}")).expect("a short id")
}

/// The spectrogram of a sound opened into the session of `bench`, computed whole, with the sound's track.
async fn computed(bench: &Bench) -> (TrackRef, TrackRef) {
    let (session, cx) = (bench.served.session(), Bench::person());
    let input = sound(bench).await;
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let output = analysed(&session, &cx).await.spectrograms.first().expect("one spectrogram").output;
    (input, output)
}

/// What the exports of `track` offer of a spectrogram as `format`.
async fn offered(bench: &Bench, track: TrackId, format: &str) -> ExportOfferOwned {
    let offers = bench.served.session().exports().offers(&Bench::person(), track).await.expect("offers");
    let mut found = offers.iter().filter(|offer| offer.kind == ExportKind::Spectrogram && offer.format == id(format));
    found.next().cloned().expect("each kind is listed for each format")
}

/// Writes `what` as `format`; the bytes of the file.
async fn written(bench: &Bench, what: &ExportWhatOwned, format: &str) -> Vec<u8> {
    let to = bench.root.path().join("levels").with_extension(format);
    let session = bench.served.session();
    let to_text = path(to.to_str().expect("text"));
    let none = MaxLen::default();
    let job = session
        .exports()
        .start(&Bench::person(), what.clone(), id(format), MaxLen::default(), to_text, none)
        .await;
    assert_eq!(bench.ended(job.expect("started")).await, JobStateOwned::Done, "{format}");
    std::fs::read(to).expect("the file")
}

#[tokio::test(start_paused = true)]
async fn a_spectrogram_goes_out_step_by_step_as_the_store_holds_it() {
    let bench = Bench::on_files();
    let (input, output) = computed(&bench).await;
    assert_eq!(offered(&bench, output.track, "csv").await.off, None);
    assert!(offered(&bench, input.track, "csv").await.off.is_some(), "a sound itself holds no levels");

    let held = bench.commands.captures().store().read_run(output.run).expect("the result reads");
    let index = held.chain_of(output.track).grid_index(output.track).expect("a grid");
    let steps = index.items().end - index.items().start;
    assert!(steps > 2, "several steps");
    let places = usize::try_from(SMALL.fft.get() / 2 + 1).expect("a few");

    let what = ExportWhatOwned::Spectrogram(SpectrogramExport { track: output, span: None });
    let csv = String::from_utf8(written(&bench, &what, "csv").await).expect("text");
    let rows: Vec<&str> = csv.lines().filter(|line| !line.starts_with('#')).skip(1).collect();
    assert_eq!(rows.len() as u64, steps * places as u64, "a row for each time and frequency");
    assert!(csv.contains("FFT size") && csv.contains("Window") && csv.contains("dBFS"), "{csv:.900}");
    let npz = written(&bench, &what, "npz").await;
    let shape = format!("'shape': ({steps}, {places})");
    assert!(
        npz.windows(shape.len()).any(|bytes| bytes == shape.as_bytes()),
        "an array of time by frequency: {shape}"
    );
    let json = String::from_utf8(written(&bench, &what, "json").await).expect("text");
    assert!(json.trim_start().starts_with('{'), "{json:.200}");
}

#[tokio::test(start_paused = true)]
async fn a_spectrogram_is_shown_before_it_is_written() {
    let bench = Bench::on_files();
    let (_, output) = computed(&bench).await;
    let places = u64::from(SMALL.fft.get() / 2 + 1);
    let what = ExportWhatOwned::Spectrogram(SpectrogramExport { track: output, span: None });
    let session = bench.served.session();
    for (format, shown_as) in [
        ("csv", ExportShown::Table),
        ("json", ExportShown::Text),
        ("npz", ExportShown::Arrays),
    ] {
        let shown = session.exports().preview(&Bench::person(), what.clone(), id(format), MaxLen::default()).await;
        let shown = shown.expect("a preview");
        assert_eq!(shown.shown, shown_as, "{format}");
        assert_eq!(shown.text.is_empty(), shown_as != ExportShown::Text, "{format}");
        assert_eq!(shown.rows.is_empty(), shown_as == ExportShown::Text, "{format}");
        let rows = shown.rows_total.expect("counted before the start").get();
        assert!(rows > places && rows.is_multiple_of(places), "{format}: {rows} rows of {places} frequencies a time");
    }
}
