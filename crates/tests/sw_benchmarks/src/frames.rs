//! A window with the timeline of the demo project: how long until it stands, and what a frame takes while it plays.

use crate::demo::process;
use crate::window::window;
use egui::Key;
use futures_lite::future::block_on;
use std::fmt::Write as _;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use wire_weaver::CallContext;
use ww_si::Count;
use ww_si::units::Frame;

/// How often the project is opened in a window of its own.
const OPENS: usize = 5;
/// Frames before the first that counts: the lanes are read by then.
const SETTLES: Count<Frame, u32> = Count::new(60);
/// Frames that count in each window, at 60 a second of the timeline.
const FRAMES: Count<Frame, u32> = Count::new(300);
/// Frames that are also painted into a picture.
const PAINTED: Count<Frame, u32> = Count::new(60);

/// How long `run` takes.
fn time(run: impl FnOnce()) -> Duration {
    let from = Instant::now();
    run();
    from.elapsed()
}

/// The value `share` percent of `times` are at most.
fn at_most(times: &mut [Duration], share: usize) -> Duration {
    times.sort_unstable();
    times[(times.len() - 1) * share / 100]
}

/// The table: the first frame, a frame of the playing timeline without its picture, and one with it.
pub(crate) fn run() -> String {
    let [mut first, mut plain, mut painted] = [const { Vec::new() }; 3];
    for _ in 0..OPENS {
        let commands = process(None);
        block_on(commands.clone().served().session().demo(&CallContext::local(), None)).expect("the demo opens");
        let from = Instant::now();
        let mut h = window(commands);
        h.render().expect("a picture");
        first.push(from.elapsed());
        h.key_press(Key::Space);
        (0..SETTLES.get()).for_each(|_| h.step());
        plain.extend((0..FRAMES.get()).map(|_| time(|| h.step())));
        painted.extend((0..PAINTED.get()).map(|_| {
            time(|| {
                h.step();
                h.render().expect("a picture");
            })
        }));
    }
    let mut table = "| The demo's timeline | Shortest | Median | 95 % at most |\n|---|---:|---:|---:|\n".to_owned();
    for (what, times) in [
        ("its first frame, painted", &mut first),
        ("a frame while it plays, not painted", &mut plain),
        ("the same, painted", &mut painted),
    ] {
        let [shortest, median, most] = [0, 50, 95].map(|share| at_most(times, share).as_secs_f64() * 1_000.0);
        writeln!(table, "| {what} | {shortest:.2} ms | {median:.2} ms | {most:.2} ms |").expect("a string");
    }
    table
}
