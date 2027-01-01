//! A script that makes sampled tracks and puts views and analyses over them, as an agent does: all of it is still there
//! once the script ended and its run with it (SCR-1).

use crate::gate::{Bench, person};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{Analyses as _, AnalysisInfoOwned};
use sw_api::sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_session_api::{JobStateOwned, Jobs as _, Session as _};
use sw_script_api::ScriptRunStateOwned;

/// Two tones on one run, half a second at 8 kHz, with an XY view, a spectrum and a spectrogram over them.
const TONES: &str = r#"
let pace = #{ start: now(), period: q("8 kHz"), channels: 1 };
let made = capture.create_tracks(#{ tracks: [
    #{ name: "x", kind: "Series", unit: "V", sampled: pace },
    #{ name: "y", kind: "Series", unit: "V", sampled: pace },
] });
for block in 0..4 {
    let x = []; let y = [];
    for n in 0..1000 {
        let turn = 0.05 * (block * 1000 + n);
        x.push(sin(turn)); y.push(cos(turn));
    }
    capture.append_samples(made[0], x, ());
    capture.append_samples(made[1], y, ());
}
let side = |track| #{ run: track.run, track: track.track, channel: 0 };
layouts.open_widget("xy-view", #{ Pair: #{ x: side.call(made[0]), y: side.call(made[1]) } }, (), (), ());
layouts.open_widget("spectrum-view", #{ Track: made[0] }, (), (), ());
let settings = #{ fft: 256, window: "Hann", overlap: 128, engine: "RustFft", channel: 0 };
session.analyses.start(made[0], (), #{ Spectrogram: settings });
"#;

#[test]
fn views_and_a_spectrogram_over_a_scripts_samples_outlive_its_run() {
    let bench = Bench::new();
    bench.commands.set_widget_kinds(["xy-view", "spectrum-view"].map(str::to_owned));
    let run = bench.start(&person(), TONES, true).expect("it starts");
    let ended = bench.ended(run);
    assert_eq!(ended.state, ScriptRunStateOwned::Done, "{:?}", bench.lines(run));
    let session = bench.served.session();
    let jobs = bench.until(|| {
        let jobs = block_on(session.jobs().list(&person())).expect("the jobs");
        let done = jobs.iter().all(|job| job.state != JobStateOwned::Running);
        (done && !jobs.is_empty()).then_some(jobs)
    });
    assert!(jobs.iter().all(|job| job.state == JobStateOwned::Done), "{jobs:?}");
    let listed = block_on(session.analyses().list(&person())).expect("the analyses");
    assert!(matches!(listed.as_slice(), [AnalysisInfoOwned::Spectrogram(_)]), "{listed:?}");
    let views = block_on(bench.served.layouts().widgets(&person())).expect("the views");
    assert_eq!(views.len(), 2, "{views:?}");
    let all = TrackFilterOwned { tape: None, source: None, name: None };
    let tracks = block_on(bench.served.capture().tracks(&person(), all, None, 50)).expect("the tracks").tracks;
    let made: Vec<_> = tracks.iter().filter(|track| ["x", "y"].contains(&track.name.as_str())).collect();
    assert_eq!(made.len(), 2, "{tracks:?}");
    assert!(made.iter().all(|track| track.on_timeline), "lanes: {made:?}");
}
