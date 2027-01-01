//! Links that outlast the session (PLAT-86): made of a target of a saved project, they lead to the same place when it is
//! opened on another day, and tell what the project has not.

use crate::project::at;
use crate::session::cycle;
use crate::{Bench, WALL_ZERO};
use std::path::{Path, PathBuf};
use sw_address::{Clock, Place, Track};
use sw_api::Scopewright as _;
use sw_api_types::{ItemRef, SessionTime, TargetOwned, TimeRange, TrackRef};
use sw_commands::{Commands, LinkFor, Tick};
use sw_session_api::{Project as _, Session as _};
use sw_view_api::View as _;
use ww_si::{Index, Nanos};

/// Nanoseconds in a day.
const DAY: i64 = 86_400_000_000_000;

fn span(from: i64, to: i64) -> TimeRange {
    TimeRange::new(SessionTime::new(Nanos::new(from)), SessionTime::new(Nanos::new(to))).expect("in order")
}

/// The place a link of the bench to `target` names.
fn linked(bench: &Bench, target: &TargetOwned, whom: LinkFor) -> Place {
    let text = bench.commands.lasting_link(target, whom).expect("a saved project");
    let read = sw_address::read(&text).expect("it reads its own link");
    assert!(read.notes.is_empty(), "all of {text}: {:?}", read.notes);
    read.place
}

/// A bench whose project, with an act of the person, is saved in `file`; the act.
async fn saved(file: &Path) -> (Bench, ItemRef) {
    let bench = Bench::on_files_at([1; 16], Tick(WALL_ZERO.0 - DAY));
    let run = cycle(&bench).await.run;
    let track = bench.commands.who_lane(Bench::person_id()).expect("the person acted");
    bench.served.session().project().save_as(&Bench::person(), at(file)).await.expect("saved");
    (bench, ItemRef { run, track, ordinal: 0 })
}

/// The bench of the day after, with the project in `file` open.
async fn day_after(file: &Path) -> Bench {
    let bench = Bench::on_files_at([2; 16], WALL_ZERO);
    bench.served.session().open(&Bench::person(), at(file)).await.expect("opened");
    bench
}

#[tokio::test(start_paused = true)]
async fn a_link_leads_to_its_item_and_zoom_on_the_day_after() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("bench.wwt");
    let (bench, act) = saved(&file).await;
    let target = TargetOwned::Item(act);
    let (when, _) = bench.commands.target_place(bench.commands.focused(), &target).expect("it is there");
    let (before, after) = (2_000_000, 5_000_000);
    let shown = span(when.start.raw() - before, when.end.raw() + after);
    bench.served.view().show(&Bench::person(), shown, None).await.expect("shown");
    let place = linked(&bench, &target, LinkFor::ThisPc);
    assert_eq!(place.path.as_deref(), file.to_str());
    assert_eq!(place.item, Some(Index::new(0)));
    let time = place.time.expect("an item has a time");
    assert!(matches!(time.clock, Clock::Run(_)), "it counts on the clock of the run: {time:?}");
    drop(bench);

    let bench = day_after(&file).await;
    let session = bench.commands.focused();
    assert_eq!(bench.commands.session_of_project(place.project), Some(session));
    assert_eq!(bench.commands.show_lasting(session, &place), Ok(vec![]), "the project has all of it");
    let view = bench.served.view().get(&Bench::person()).await.expect("readable");
    assert_eq!(view.selection.items.as_slice(), [act]);
    let (when, _) = bench.commands.target_place(session, &target).expect("it is there");
    assert_eq!(view.visible.range, span(when.start.raw() - before, when.end.raw() + after), "the zoom, by the item");
    assert_eq!(bench.commands.take_timeline_reveals(), [session], "the timeline comes to the front");
}

#[tokio::test(start_paused = true)]
async fn a_time_without_a_track_leads_to_the_same_moment_in_utc() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("bench.wwt");
    let (bench, _) = saved(&file).await;
    let place = linked(&bench, &TargetOwned::Range(span(1_000, 3_000)), LinkFor::Anyone);
    assert_eq!((place.path.as_deref(), place.track.as_ref()), (None, None));
    assert_eq!(place.time.map(|time| time.clock), Some(Clock::Utc));
    drop(bench);

    let bench = day_after(&file).await;
    bench.commands.show_lasting(bench.commands.focused(), &place).expect("the same project");
    let view = bench.served.view().get(&Bench::person()).await.expect("readable");
    assert_eq!(view.selection.range, Some(span(1_000 - DAY, 3_000 - DAY)), "a day before this session's start");
}

#[tokio::test(start_paused = true)]
async fn what_the_project_has_not_is_told_and_the_rest_is_shown() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("bench.wwt");
    let (bench, act) = saved(&file).await;
    let session = bench.commands.focused();
    let place = linked(&bench, &TargetOwned::Item(act), LinkFor::Anyone);
    let track = place.track.clone().expect("it is on one");

    let gone = Place { item: Some(Index::new(99)), ..place.clone() };
    let notes = bench.commands.show_lasting(session, &gone).expect("the rest is there");
    assert!(notes.iter().any(|note| note.contains("item")), "{notes:?}");
    let view = bench.served.view().get(&Bench::person()).await.expect("readable");
    let lane = TrackRef { run: act.run, track: act.track };
    assert_eq!((view.selection.items.len(), view.selection.tracks.as_slice()), (0, [lane].as_slice()));

    let renamed = Place {
        track: Some(Track { name: "no such lane".to_owned(), at: None }),
        ..place.clone()
    };
    let notes = bench.commands.show_lasting(session, &renamed).expect("the time is there");
    assert!(notes.iter().any(|note| note.contains("no such lane")), "{notes:?}");

    let by_name = Place {
        track: Some(Track { at: None, ..track }),
        item: None,
        ..place.clone()
    };
    assert_eq!(bench.commands.show_lasting(session, &by_name), Ok(vec![]), "the name alone finds it");

    let other = Place { project: sw_api_types::ProjectId([9; 16]), ..place };
    assert!(bench.commands.show_lasting(session, &other).is_err(), "a place of another project shows nothing");
}

#[tokio::test(start_paused = true)]
async fn a_project_never_saved_and_the_demo_give_no_link() {
    let bench = Bench::on_files();
    let why = |bench: &Bench| [LinkFor::Anyone, LinkFor::ThisPc].map(|whom| bench.commands.may_link(whom).expect_err("no link"));
    assert!(why(&bench).iter().all(|why| why.contains("Save the project first")));
    bench.served.session().demo(&Bench::person(), None).await.expect("the demo opens");
    assert!(why(&bench).iter().all(|why| why.contains("demo")));
}

#[tokio::test(start_paused = true)]
async fn a_projects_file_is_found_by_its_id_among_others() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("bench.wwt");
    let (bench, _) = saved(&file).await;
    let id = bench.commands.project_id(bench.commands.focused()).expect("open");
    let (gone, text) = (kept.path().join("gone.wwt"), kept.path().join("text.wwt"));
    std::fs::write(&text, "no project").expect("written");
    let files: Vec<PathBuf> = vec![gone, text, kept.path().to_owned(), file.clone()];
    assert_eq!(Commands::project_file(&files, id), Some(file.as_path()));
    assert_eq!(Commands::project_file(&files[..3], id), None);
}
