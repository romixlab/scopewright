//! A round of the shipped start page (SCR-13): the loop written in Rust against the script `start page`, each at once and not at the
//! speed it plays at.
//!
//! Both move on by the same frames and write the same data into a store. The script calls the app's commands for it, but those that
//! move the view and open tiles, which a window would draw, are answered at once.

use crate::demo::{OPENS, millis, process};
use futures_lite::future::block_on;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api_types::SessionSpan;
use sw_demo::Director;
use sw_script::shipped::START_PAGE;
use sw_script::{AtLast, Language, Pacing, Stepped, Value};
use sw_script_api::{NewScriptOwned, ScriptRunOn, ScriptRunSpec, ScriptRunStateOwned, ScriptUse, Scripts as _};
use sw_script_rhai::Rhai;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::units::Frame;
use ww_si::{Count, Micros};
use ww_snapshots::Resolver;

/// The API snapshots of this workspace, which a CAN frame's fields are read with.
static SNAPSHOTS: LazyLock<Resolver> = LazyLock::new(|| Resolver::offline(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")));
/// A frame of a window that draws 60 a second.
const FRAME: Micros<u32> = Micros::new(16_667);
/// The frames of a round.
const FRAMES: Count<Frame, u32> = Count::new(sw_demo::LOOP.get() / FRAME.get());
/// How often the script's run is looked at.
const LOOK: Duration = Duration::from_millis(1);

/// What a round of the loop took.
fn by_rust() -> Duration {
    let from = Instant::now();
    let mut director = Director::new(Some(&SNAPSHOTS));
    for _ in 0..FRAMES.get() {
        director.advance(FRAME).expect("the loop plays");
    }
    from.elapsed()
}

/// What a round of the script took.
fn by_script() -> Duration {
    let frame = SessionSpan::new(i64::from(FRAME.get()) * 1_000);
    let pacing = Pacing {
        frame,
        last: SessionSpan::new(frame.get() * i64::from(FRAMES.get())),
        then: AtLast::Stops,
    };
    let opened = Value::Map(vec![("widget".to_owned(), Value::Text("the view".to_owned()))]);
    let answers = [
        ("view.show", Value::Unit),
        ("view.glide", Value::Unit),
        ("layouts.open_widget", opened),
        ("layouts.close_widget", Value::Unit),
    ];
    let language: Arc<dyn Language> = Arc::new(Stepped::new(Arc::new(Rhai), pacing, answers));
    let commands = process(Some(language));
    commands.set_snapshots(&SNAPSHOTS);
    let served = commands.served();
    let cx = CallContext::local();
    let new = NewScriptOwned {
        name: MaxLen::new(START_PAGE.name.to_owned()).expect("a name"),
        used_as: ScriptUse::Program,
        text: MaxLen::new(START_PAGE.text.to_owned()).expect("a text"),
    };
    let script = block_on(served.scripts().create(&cx, new)).expect("it is made");
    let report = block_on(served.scripts().check(&cx, script)).expect("it is checked");
    let spec = ScriptRunSpec {
        script,
        revision: report.revision,
        on: ScriptRunOn::Session,
        seen: Some(report.list),
    };
    let from = Instant::now();
    let run = block_on(served.scripts().run(&cx, spec)).expect("it starts");
    loop {
        let status = block_on(served.scripts().status(&cx, run)).expect("the run is kept");
        if status.ended.is_some() {
            assert_eq!(status.state, ScriptRunStateOwned::Stopped, "it plays to the end of the round");
            return from.elapsed();
        }
        std::thread::sleep(LOOK);
    }
}

/// The table: the shortest and the longest of some rounds of each.
pub(crate) fn run() -> String {
    let mut table = "| A round of the start page, 60 s, by | Shortest | Longest |\n|---|---:|---:|\n".to_owned();
    for (by, round) in [("the Rust loop", by_rust as fn() -> Duration), ("the script", by_script)] {
        let took: Vec<Duration> = (0..OPENS).map(|_| round()).collect();
        let (shortest, longest) = (took.iter().min().expect("some"), took.iter().max().expect("some"));
        writeln!(table, "| {by} | {} | {} |", millis(*shortest), millis(*longest)).expect("a string");
    }
    table
}
