//! `capture.find` (AI-35): the tracks, the time and the items meant by the selection, a link or a lane's name.

use crate::Bench;
use crate::project::at;
use crate::reads::{everything, listed, of_current, of_text, page, query, span};
use sw_api::Scopewright as _;
use sw_api_types::{ItemRef, LookupError, RoleOwned, SelectionOwned, SourceRefOwned, TargetOwned, TimeRange, TrackRef};
use sw_capture_api::{Capture as _, CaptureError, FoundOwned, SoughtOwned};
use sw_session_api::{Project as _, Session as _};
use sw_view_api::View as _;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;

async fn find(bench: &Bench, sought: SoughtOwned) -> Result<FoundOwned, CallError<CaptureError>> {
    bench.served.capture().find(&Bench::agent(), sought).await
}

async fn named(bench: &Bench, text: &str) -> FoundOwned {
    let text = MaxLen::new(text.to_owned()).expect("short");
    find(bench, SoughtOwned::Named(text)).await.expect("a search")
}

/// What the person selects.
async fn selected(bench: &Bench, items: &[ItemRef], range: Option<TimeRange>, tracks: &[TrackRef]) -> FoundOwned {
    let selection = SelectionOwned {
        items: MaxLen::new(items.to_vec()).expect("few"),
        range,
        tracks: MaxLen::new(tracks.to_vec()).expect("few"),
    };
    bench.served.view().select(&Bench::person(), selection).await.expect("the person selects");
    find(bench, SoughtOwned::Selected).await.expect("the selection")
}

/// What a link to `target` leads to.
async fn linked(bench: &Bench, target: TargetOwned) -> FoundOwned {
    let name = MaxLen::new("here".to_owned()).expect("short");
    let link = bench.served.view().link(&Bench::agent(), target, name).await.expect("a link");
    let number = link
        .strip_prefix("sw:")
        .and_then(|link| link.strip_suffix("/here"))
        .and_then(|number| number.parse().ok());
    let number = number.expect("sw:N/here");
    find(bench, SoughtOwned::Link(number)).await.expect("where it leads")
}

fn tracks(found: &FoundOwned) -> Vec<TrackRef> {
    found.tracks.iter().map(|info| info.track).collect()
}

/// The names for good of the items of `track`.
async fn names(bench: &Bench, track: TrackRef) -> Vec<ItemRef> {
    let page = page(bench, query(track, span(0, 1_000_000))).await;
    page.items.iter().map(|item| item.lasting.expect("the recording stopped")).collect()
}

/// The lines of the items found, read at their places, and those a read of the range found gives.
async fn read(bench: &Bench, found: &FoundOwned) -> (Vec<String>, Vec<String>) {
    let mut at_places = Vec::new();
    for place in found.items.iter() {
        let item = bench.served.capture().item(&Bench::agent(), *place).await.expect("the item is there");
        at_places.push(item.view.line.to_string());
    }
    let track = found.tracks.first().expect("a track").track;
    let in_range = page(bench, query(track, found.range.expect("a time"))).await;
    (at_places, in_range.items.iter().map(|item| item.line.to_string()).collect())
}

#[tokio::test(start_paused = true)]
async fn what_the_person_selected_is_found_with_its_tracks_and_time() {
    let bench = Bench::new();
    let nothing = find(&bench, SoughtOwned::Selected).await.expect("no error");
    assert_eq!((nothing.tracks.len(), nothing.range, nothing.items.len(), nothing.cut), (0, None, 0, false));

    let text = of_text(&bench).await;
    let items = names(&bench, text).await;
    let found = selected(&bench, &[items[2], items[1]], None, &[]).await;
    assert_eq!((tracks(&found), found.cut), (vec![text], false), "the track of the items");
    let (at_places, in_range) = read(&bench, &found).await;
    assert_eq!((at_places.len(), &at_places), (2, &in_range), "the range holds the items, the last one too");

    let stretch = selected(&bench, &[], Some(span(1, 3)), &[text]).await;
    assert_eq!((tracks(&stretch), stretch.range, stretch.items.len()), (vec![text], Some(span(1, 3)), 0));
    let whole = selected(&bench, &[], None, &[text]).await;
    assert_eq!((tracks(&whole), whole.range), (vec![text], None));
}

#[tokio::test(start_paused = true)]
async fn what_is_gone_from_the_selection_is_told_as_cut() {
    let bench = Bench::new();
    let text = of_text(&bench).await;
    let items = names(&bench, text).await;
    let gone = ItemRef { ordinal: 99, ..items[0] };
    let found = selected(&bench, &[items[0], gone], None, &[]).await;
    assert_eq!((found.items.len(), found.cut), (1, true));
}

#[tokio::test(start_paused = true)]
async fn a_link_is_found_by_its_number() {
    let bench = Bench::new();
    let text = of_text(&bench).await;
    let items = names(&bench, text).await;
    let two = linked(&bench, TargetOwned::Items { first: items[0], count: Count::new(2) }).await;
    let (at_places, in_range) = read(&bench, &two).await;
    assert_eq!((at_places.len(), &at_places), (2, &in_range));

    let stretch = linked(&bench, TargetOwned::Stretch { track: text, range: span(1, 3) }).await;
    assert_eq!((tracks(&stretch), stretch.range), (vec![text], Some(span(1, 3))));
    let whole = linked(&bench, TargetOwned::Track(text)).await;
    assert_eq!(read(&bench, &whole).await.1.len(), 3, "its range is that of its run");
    let time = linked(&bench, TargetOwned::Range(span(2, 4))).await;
    assert_eq!((time.tracks.len(), time.range), (0, Some(span(2, 4))), "a time is on no track");

    let path = MaxLen::new("console[0].received".to_owned()).expect("short");
    let role = RoleOwned(MaxLen::new("pw0".to_owned()).expect("short"));
    let source = linked(&bench, TargetOwned::Source(SourceRefOwned { role, path })).await;
    assert_eq!(tracks(&source), [text]);

    let unknown = find(&bench, SoughtOwned::Link(77)).await.expect_err("never made");
    let expected = CaptureError::Lookup { lookup: LookupError::UnknownEntry };
    assert!(matches!(&unknown, CallError::Api(error) if *error == expected), "{unknown:?}");
}

#[tokio::test(start_paused = true)]
async fn a_lane_is_found_by_words_of_its_name_and_device() {
    let bench = Bench::new();
    let (text, current) = (of_text(&bench).await, of_current(&bench).await);
    assert_eq!(tracks(&named(&bench, "PW0 current").await), [current], "in any case and order");
    assert_eq!(tracks(&named(&bench, "received console").await), [text]);
    assert_eq!(tracks(&named(&bench, "pw0").await).len(), 2);
    let none = named(&bench, "current console").await;
    assert_eq!((none.tracks.len(), none.cut), (0, false), "no lane has both");
    let blank = SoughtOwned::Named(MaxLen::new(" ".to_owned()).expect("short"));
    assert!(find(&bench, blank).await.is_err(), "a blank name is refused");
}

#[tokio::test(start_paused = true)]
async fn an_opened_project_is_found_in_as_the_one_saved() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("found.swp");
    let bench = Bench::on_files();
    let cx = Bench::person();
    let text = of_text(&bench).await;
    let items = names(&bench, text).await;
    bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
    drop(bench);
    let bench = Bench::on_files_at([8; 16], crate::WALL_ZERO);
    bench.served.session().open(&cx, at(&file)).await.expect("opened");
    bench.agent_to_front().await;
    assert_eq!(listed(&bench, everything()).await.len(), 1);
    assert_eq!(tracks(&named(&bench, "pw0 received").await), [text]);
    let found = selected(&bench, &items, None, &[]).await;
    let (at_places, in_range) = read(&bench, &found).await;
    assert_eq!((at_places.len(), &at_places), (3, &in_range));
}
