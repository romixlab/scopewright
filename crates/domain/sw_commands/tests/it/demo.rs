//! `session.demo` (PLAT-60): the start page's demo opened as an untitled project, each scene a tape written whole, the
//! loop's analyses run as the caller's jobs, and the PWM outputs in the XY view; the empty session the caller left
//! closes.

use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::ended;
use crate::rate::SNAPSHOTS;
use sw_api::Scopewright as _;
use sw_api_types::WidgetSourceOwned;
use sw_layouts_api::Layouts as _;
use sw_session_api::{JobStateOwned, Jobs as _, Project as _, Session as _, Tapes as _};

#[tokio::test(start_paused = true)]
async fn the_demo_opens_every_scene_as_a_tape_with_its_analyses() {
    let bench = Bench::new();
    bench.commands.set_snapshots(&SNAPSHOTS);
    bench.commands.set_widget_kinds([sw_jobs::xy::XY_VIEW.to_owned()]);
    let session = bench.served.session();
    let person = Bench::person();
    let left = session.current(&person).await.expect("readable").id;

    let id = session.demo(&person).await.expect("the demo opens");
    assert_ne!(id, left, "a new session");
    assert_eq!(session.current(&person).await.expect("readable").id, id, "the caller is bound to it");
    let open: Vec<_> = session.list(&person).await.expect("readable").iter().map(|info| info.id).collect();
    assert_eq!(open, [id], "the empty session left closed");

    let tapes = session.tapes().list(&person).await.expect("readable");
    let names: Vec<_> = tapes.iter().map(|tape| tape.name.as_str().to_owned()).collect();
    assert_eq!(names, sw_demo::Take::ALL.map(|take| take.name().to_owned()), "a tape a scene, in the loop's order");
    let runs: Vec<_> = tapes.iter().map(|tape| tape.runs.as_slice()).collect();
    assert!(runs.iter().all(|runs| runs.len() == 1), "one run a tape: {runs:?}");
    assert!(
        runs.windows(2).all(|pair| pair[0][0].end.is_some_and(|end| end.raw() < pair[1][0].start.raw())),
        "the scenes ended, one after another"
    );

    let jobs = session.jobs().list(&person).await.expect("readable").into_inner();
    for job in &jobs {
        assert_eq!(ended(&bench, job.id).await, JobStateOwned::Done, "{job:?}");
    }
    let analyses = analysed(&session, &person).await;
    assert_eq!(analyses.spectrograms.len(), 1, "the sound's spectrogram");
    assert_eq!(analyses.filters.len(), sw_demo::can_filters().len(), "every filter lane");
    assert_eq!(analyses.heat_maps.len(), 1, "the frames per identifier");
    assert!(
        analyses.heat_maps[0].settings.low_end_on_top,
        "the lowest identifiers on top, as the word's top row"
    );
    assert!(analyses.filters.iter().all(|filter| filter.events.get() > 0), "each lane holds a part of the word");

    let widgets = bench.served.layouts().widgets(&person).await.expect("readable").into_inner();
    let xy = widgets
        .iter()
        .find(|widget| widget.kind.as_str() == sw_jobs::xy::XY_VIEW)
        .expect("the XY view open");
    assert!(matches!(xy.source, Some(WidgetSourceOwned::Pair(_))), "on the filtered outputs: {xy:?}");
}

/// A process that draws no XY view, such as a command line, opens the demo without one.
#[tokio::test(start_paused = true)]
async fn a_process_without_the_xy_view_opens_the_demo_without_it() {
    let bench = Bench::new();
    bench.commands.set_snapshots(&SNAPSHOTS);
    let person = Bench::person();
    bench.served.session().demo(&person).await.expect("the demo opens");
    let tapes = bench.served.session().tapes().list(&person).await.expect("readable");
    assert_eq!(tapes.len(), sw_demo::Take::ALL.len(), "every scene");
    let widgets = bench.served.layouts().widgets(&person).await.expect("readable").into_inner();
    assert!(widgets.iter().all(|widget| widget.kind.as_str() != sw_jobs::xy::XY_VIEW), "{widgets:?}");
}

/// The demo's project closed leaves an untitled one in its place, its name gone with it.
#[tokio::test(start_paused = true)]
async fn the_demo_closed_leaves_an_untitled_project() {
    let bench = Bench::new();
    bench.commands.set_snapshots(&SNAPSHOTS);
    let person = Bench::person();
    let session = bench.served.session();
    session.demo(&person).await.expect("the demo opens");
    session.project().discard_and_close(&person).await.expect("closed");
    let names: Vec<_> = session
        .list(&person)
        .await
        .expect("readable")
        .iter()
        .map(|info| info.name.as_str().to_owned())
        .collect();
    assert_eq!(names, [sw_commands::UNTITLED], "no name of the demo's left");
    assert_eq!(bench.commands.session_name(), sw_commands::UNTITLED, "nor in the window's title");
}
