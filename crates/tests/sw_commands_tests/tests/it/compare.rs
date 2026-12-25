//! Comparisons (PLAT-32): several projects on one timeline, lined up, each in lanes of its own; an edit on one
//! project's tracks lands in that project's session, one on two projects in the comparison.

use crate::Bench;
use crate::edits::{on, text, time};
use crate::project::at;
use crate::record::{of_pw0, record};
use crate::session::{cycle, name, refused};
use std::time::Duration;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{
    DeviceMatchOwned, Effects, EntryRef, GrantEnd, GrantSpecOwned, MarkerKind, SessionId, SessionTime, TargetOwned, TrackRef,
};
use sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_commands::SESSION;
use sw_session_api::{
    AlignmentOwned, COMPARED_MAX, CompareError, ComparisonOwned, History as _, KeptOwned, Project as _, Session as _, SessionError,
    Threads as _, UserItemKindOwned, ViewLayoutOwned,
};
use sw_view_api::View as _;
use ww_api::prelude::MaxLen;
use ww_si::Index;

/// The stream both projects record.
const RX: &str = "uart[0].rx";

/// The person records pw0's UART receiver for a second and stops.
async fn uart(bench: &Bench) {
    record(bench, of_pw0(&[RX])).await.expect("the port's rx records");
    tokio::time::advance(Duration::from_secs(1)).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("a recording runs");
}

/// The receiver's track in the person's session.
async fn rx(bench: &Bench) -> TrackRef {
    let filter = TrackFilterOwned { tape: None, source: None, name: None };
    let page = bench.served.capture().tracks(&Bench::person(), filter, None, 50).await.expect("listed");
    let of = |info: &&sw_capture_api::TrackInfoOwned| info.source.as_ref().is_some_and(|source| source.path.as_str() == RX);
    page.tracks.iter().find(of).expect("the receiver has a track").track
}

/// A marker of the person at `nanos` of session time.
async fn mark(bench: &Bench, nanos: i64) -> EntryRef {
    bench
        .served
        .view()
        .mark(&Bench::person(), time(nanos), text("go"), MarkerKind::Flag)
        .await
        .expect("put")
}

/// Two projects of the same tracks, each saved under a name: A of session 1 records at 0 s with a marker at 0.5 s,
/// B six seconds later with one at 6.5 s. The person is on B. B's id, the tracks and the markers.
async fn two(bench: &Bench) -> (SessionId, [TrackRef; 2], [EntryRef; 2]) {
    let session = bench.served.session();
    let person = Bench::person();
    uart(bench).await;
    let in_a = (rx(bench).await, mark(bench, 500_000_000).await);
    session.project().save_as(&person, at(&bench.root.path().join("a.wwt"))).await.expect("saved");
    tokio::time::advance(Duration::from_secs(5)).await;
    let b = session.new(&person, name("bench B")).await.expect("room for one more");
    uart(bench).await;
    let in_b = (rx(bench).await, mark(bench, 6_500_000_000).await);
    session.project().save_as(&person, at(&bench.root.path().join("b.wwt"))).await.expect("saved");
    (b, [in_a.0, in_b.0], [in_a.1, in_b.1])
}

fn sessions(ids: &[SessionId]) -> MaxLen<Vec<SessionId>, COMPARED_MAX> {
    MaxLen::new(ids.to_vec()).expect("a few")
}

fn markers(ids: &[EntryRef]) -> AlignmentOwned {
    AlignmentOwned::Markers { markers: MaxLen::new(ids.to_vec()).expect("a few") }
}

/// What the person's comparison compares.
async fn compared(bench: &Bench) -> ComparisonOwned {
    bench.served.session().compared(&Bench::person()).await.expect("a comparison")
}

/// Where each compared project starts on the comparison's timeline.
async fn starts(bench: &Bench) -> Vec<SessionTime> {
    compared(bench).await.projects.iter().map(|project| project.start.expect("a run placed")).collect()
}

/// The comments and markers of the person's session, by text or name.
async fn items(bench: &Bench) -> Vec<String> {
    let page = bench.served.session().threads().user_items(&Bench::person(), None, 50).await.expect("readable");
    let said = |item: &sw_session_api::UserItemInfoOwned| match &item.what {
        UserItemKindOwned::Marker { name, .. } => Some(name.as_str().to_owned()),
        UserItemKindOwned::Comment { text, .. } => Some(text.as_str().to_owned()),
        UserItemKindOwned::Unknown(_) => None,
    };
    page.items.iter().filter_map(said).collect()
}

#[tokio::test(start_paused = true)]
async fn two_projects_line_up_by_wall_time_then_by_a_marker_in_each() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let person = Bench::person();
    let (b, _, [in_a, in_b]) = two(&bench).await;
    let c = session.compare(&person, sessions(&[SESSION, b]), AlignmentOwned::Wall).await.expect("compared");
    assert_eq!(session.current(&person).await.expect("readable").id, c, "the caller is on the comparison");
    assert!(session.current(&person).await.expect("readable").compares);

    let comparison = compared(&bench).await;
    let open: Vec<_> = comparison.projects.iter().map(|project| project.session).collect();
    assert_eq!(open, [Some(SESSION), Some(b)]);
    let apart = sw_session::apart(&comparison.layout.bytes);
    assert!(comparison.projects.iter().all(|project| apart.contains(&project.project)), "a lane per project");
    let [a0, b0] = starts(&bench).await[..] else {
        panic!("two projects")
    };
    assert_eq!(b0.raw() - a0.raw(), 6_000_000_000, "each where its wall clock ran");

    session.align(&person, markers(&[in_a, in_b])).await.expect("lined up");
    let [a1, b1] = starts(&bench).await[..] else {
        panic!("two projects")
    };
    assert_eq!((a1, b1), (a0, a0), "B moved six seconds back, its marker onto A's");
    session.history().undo(&person).await.expect("the alignment is an entry");
    assert_eq!(starts(&bench).await, [a0, b0], "undone, B is back on its wall time");
}

#[tokio::test(start_paused = true)]
async fn a_marker_on_one_projects_lane_lands_in_its_session_and_a_comment_on_two_in_the_comparison() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let person = Bench::person();
    let (b, [a_rx, b_rx], _) = two(&bench).await;
    let c = session.compare(&person, sessions(&[SESSION, b]), AlignmentOwned::Wall).await.expect("compared");

    let marked = bench.served.view().mark(&person, TargetOwned::Track(b_rx), text("in B"), MarkerKind::Note).await;
    marked.expect("put in B");
    let tags = MaxLen::new(Vec::new()).expect("none");
    let both = on(&[TargetOwned::Track(a_rx), TargetOwned::Track(b_rx)]);
    session.threads().comment(&person, both, text("both"), tags).await.expect("put in the comparison");
    assert_eq!(items(&bench).await, ["both"], "the comparison holds the comment on two projects alone");

    session.attach(&person, b).await.expect("open");
    assert!(items(&bench).await.contains(&"in B".to_owned()), "the marker is B's");
    assert!(session.current(&person).await.expect("readable").unsaved, "an unsaved change of B");
    session.attach(&person, SESSION).await.expect("open");
    assert!(!items(&bench).await.contains(&"in B".to_owned()), "A is untouched");
    assert!(!session.current(&person).await.expect("readable").unsaved);
    session.attach(&person, c).await.expect("open");
}

/// The agent, which may delete on the app, makes a project and records in it; the person compares it with session 1.
/// The receiver's track in the agent's project.
async fn agents_own_compared(bench: &Bench) -> TrackRef {
    let session = bench.served.session();
    let (person, agent) = (Bench::person(), Bench::agent());
    let spec = GrantSpecOwned {
        actor: Bench::agent_id(),
        device: DeviceMatchOwned::App,
        effects: Effects::DESTRUCTIVE | Effects::EDIT,
        ends: GrantEnd::SessionEnd,
    };
    uart(bench).await;
    let theirs = rx(bench).await;
    let own = session.new(&agent, name("scratch")).await.expect("room for one more");
    session.attach(&agent, own).await.expect("open");
    bench.served.actors().grant(&person, spec).await.expect("it counts in the agent's project");
    bench.served.capture().record(&agent, of_pw0(&[RX])).await.expect("the port's rx records");
    tokio::time::advance(Duration::from_secs(1)).await;
    bench.served.capture().stop(&agent, None).await.expect("a recording runs");
    session.compare(&person, sessions(&[SESSION, own]), AlignmentOwned::Wall).await.expect("compared");
    let filter = TrackFilterOwned { tape: None, source: None, name: None };
    let page = bench.served.capture().tracks(&agent, filter, None, 50).await.expect("listed");
    let of = |info: &&sw_capture_api::TrackInfoOwned| info.source.as_ref().is_some_and(|source| source.path.as_str() == RX);
    let track = page.tracks.iter().find(of).expect("the receiver has a track").track;
    assert_ne!(track.run, theirs.run);
    track
}

/// The agent's `session.project.discard_and_close` waits for the person, and its project stays open.
async fn discard_asks(bench: &Bench) {
    let open = bench.served.session().list(&Bench::person()).await.expect("listed").len();
    let served = bench.served.clone();
    let call = tokio::spawn(async move { served.session().project().discard_and_close(&Bench::agent()).await });
    let approval = bench.pending().await.remove(0);
    assert_eq!(
        (approval.path.as_str(), approval.project.as_str()),
        ("session.project.discard_and_close", "scratch")
    );
    call.abort();
    assert_eq!(bench.served.session().list(&Bench::person()).await.expect("listed").len(), open);
}

#[tokio::test(start_paused = true)]
async fn a_comment_through_a_comparison_ends_the_projects_own_caller() {
    let bench = Bench::on_files();
    let track = agents_own_compared(&bench).await;
    let (tags, targets) = (MaxLen::new(Vec::new()).expect("none"), on(&[TargetOwned::Track(track)]));
    let threads = bench.served.session();
    threads
        .threads()
        .comment(&Bench::person(), targets, text("keep"), tags)
        .await
        .expect("put in the agent's project");
    discard_asks(&bench).await;
}

#[tokio::test(start_paused = true)]
async fn a_marker_through_a_comparison_ends_the_projects_own_caller() {
    let bench = Bench::on_files();
    let track = agents_own_compared(&bench).await;
    let marked = bench
        .served
        .view()
        .mark(&Bench::person(), TargetOwned::Track(track), text("keep"), MarkerKind::Note)
        .await;
    marked.expect("put in the agent's project");
    discard_asks(&bench).await;
}

#[tokio::test(start_paused = true)]
async fn a_colour_given_from_another_project_ends_the_projects_own_caller() {
    let bench = Bench::on_files();
    agents_own_compared(&bench).await;
    let own = bench.served.session().current(&Bench::agent()).await.expect("readable").id;
    bench
        .served
        .session()
        .set_colour(&Bench::person(), own, Index::new(1))
        .await
        .expect("in the palette");
    discard_asks(&bench).await;
}

#[tokio::test(start_paused = true)]
async fn a_comparison_alone_leaves_a_project_its_callers_own() {
    let bench = Bench::on_files();
    agents_own_compared(&bench).await;
    bench.served.session().project().discard_and_close(&Bench::agent()).await.expect("not asked");
}

/// Its follower waits on for the others: one that does not would keep the test's thread for ever.
#[tokio::test(start_paused = true)]
async fn a_comparison_goes_on_when_a_project_it_compares_closes() {
    let bench = Bench::on_files();
    agents_own_compared(&bench).await;
    bench.served.session().project().discard_and_close(&Bench::agent()).await.expect("not asked");
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(bench.served.session().current(&Bench::person()).await.expect("readable").compares);
}

/// The one comparison file in the projects folder.
fn comparison_file(bench: &Bench) -> std::path::PathBuf {
    let folder = sw_paths::Folders::under(bench.root.path().to_owned()).projects();
    let listed = std::fs::read_dir(folder).expect("the projects folder");
    let files: Vec<_> = listed.map(|entry| entry.expect("readable").path()).collect();
    let mut compared = files.into_iter().filter(|path| path.to_string_lossy().ends_with(".compare.wwt"));
    compared.next().expect("a comparison file")
}

#[tokio::test(start_paused = true)]
async fn a_comparison_reopens_with_its_layout_and_opens_the_projects_it_compares() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let person = Bench::person();
    let (b, ..) = two(&bench).await;
    let c = session.compare(&person, sessions(&[SESSION, b]), AlignmentOwned::Start).await.expect("compared");
    let before = compared(&bench).await;
    let junk = ViewLayoutOwned { bytes: MaxLen::new(vec![0xff; 3]).expect("short") };
    let refused_layout = refused(session.set_layout(&person, junk).await);
    assert_eq!(refused_layout, Some(SessionError::Compare { why: CompareError::NotLayout }));
    session.set_layout(&person, before.layout.clone()).await.expect("a layout");

    session.project().close(&person).await.expect("nothing to save");
    session.attach(&person, b).await.expect("open");
    session.project().close(&person).await.expect("saved");
    let file = comparison_file(&bench);
    let reopened = session.open(&person, at(&file)).await.expect("the comparison opens");
    assert_ne!(reopened, c);

    let after = compared(&bench).await;
    assert_eq!(after.layout, before.layout);
    let projects = |comparison: &ComparisonOwned| comparison.projects.iter().map(|project| project.project).collect::<Vec<_>>();
    assert_eq!(projects(&after), projects(&before));
    let [Some(a), Some(b_again)] = after.projects.iter().map(|project| project.session).collect::<Vec<_>>()[..] else {
        panic!("both projects open");
    };
    assert_eq!(a, SESSION, "A's session stayed open");
    assert_ne!(b_again, b, "B's opened again from its file");
}

#[tokio::test(start_paused = true)]
async fn a_session_in_ram_spills_to_be_compared_and_a_comparison_needs_two_projects() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let person = Bench::person();
    uart(&bench).await;
    let b = session.new(&person, name("bench B")).await.expect("room for one more");
    uart(&bench).await;
    let one = refused(session.compare(&person, sessions(&[b]), AlignmentOwned::Wall).await);
    assert_eq!(one, Some(SessionError::Compare { why: CompareError::TooFew }));
    let twice = refused(session.compare(&person, sessions(&[b, b]), AlignmentOwned::Wall).await);
    assert_eq!(twice, Some(SessionError::Compare { why: CompareError::TooFew }));

    let c = session.compare(&person, sessions(&[SESSION, b]), AlignmentOwned::Wall).await.expect("compared");
    session.attach(&person, b).await.expect("open");
    let storage = session.project().storage(&person).await.expect("readable");
    assert!(storage.compared, "the bar says why B is on disk");
    assert!(matches!(storage.kept, KeptOwned::Spilled { .. }), "B spilled: {:?}", storage.kept);
    let nested = refused(session.compare(&person, sessions(&[b, c]), AlignmentOwned::Wall).await);
    assert_eq!(nested, Some(SessionError::Compare { why: CompareError::Nested }));
}

#[tokio::test(start_paused = true)]
async fn a_session_closed_after_a_save_goes_on_untitled_on_a_clock_of_its_own() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let person = Bench::person();
    cycle(&bench).await;
    let a = bench.root.path().join("a.wwt");
    session.project().save_as(&person, at(&a)).await.expect("saved");
    session.project().close(&person).await.expect("nothing to save");

    cycle(&bench).await;
    let b = bench.root.path().join("b.wwt");
    session.project().save_as(&person, at(&b)).await.expect("the similar project saves");
    session.project().close(&person).await.expect("nothing to save");

    let a_id = session.open(&person, at(&a)).await.expect("the saved project opens");
    let b_id = session.open(&person, at(&b)).await.expect("the similar one opens");
    session
        .compare(&person, sessions(&[a_id, b_id]), AlignmentOwned::Wall)
        .await
        .expect("not on the same clock");
}

#[tokio::test(start_paused = true)]
async fn a_project_that_compares_nothing_reopens_with_its_layout() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let person = Bench::person();
    let (b, ..) = two(&bench).await;
    session.compare(&person, sessions(&[SESSION, b]), AlignmentOwned::Start).await.expect("compared");
    let layout = compared(&bench).await.layout;
    session.project().close(&person).await.expect("nothing to save");
    session.attach(&person, b).await.expect("open");
    let commands = &bench.commands;
    assert_eq!(commands.view_layout(), None);
    session.set_layout(&person, layout.clone()).await.expect("kept");
    let file = bench.root.path().join("ordered.wwt");
    session.project().save_as(&person, at(&file)).await.expect("saved");
    session.project().close(&person).await.expect("nothing to save");
    session.open(&person, at(&file)).await.expect("opens");
    assert_eq!(commands.view_layout(), Some(layout.bytes.to_vec()));
    assert_eq!(
        refused(session.compared(&person).await),
        Some(SessionError::Compare { why: CompareError::NotComparison })
    );
}
