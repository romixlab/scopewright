//! `picture.video` through the gate (PLAT-82, PLAT-83): who films what, who sees which clip, and what asks the person.

use crate::Bench;
use crate::pictures::{OWN, seated, shown};
use crate::session::refused;
use std::sync::Arc;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{AnswerOwned, TileNumber};
use sw_commands::{FakeVideographer, FilmOf, Viewer};
use sw_picture_api::video::{ClipEnd, ClipId, ClipStateOwned, FILMING_MAX, Filming, SheetTimesOwned, VideoError, Videos as _};
use sw_picture_api::{PictureError, Pictures as _, Subject};
use wire_weaver::call::ErrorKind;
use ww_si::{Count, Percent};

const HOW: Filming = Filming {
    longest: None,
    rate: Count::new(30),
    scale: Percent::new(100),
    pointer: false,
    sound: true,
};

fn tile(number: u32) -> Subject {
    Subject::Tile(TileNumber(number))
}

/// The bench with its agent in [OWN], and the app that films.
fn filmed(bench: &Bench) -> (sw_agent::Shown, Arc<FakeVideographer>) {
    let (seat, app) = shown(bench);
    let films = FakeVideographer::new(app);
    bench.commands.use_videographer(films.clone());
    bench.commands.use_clip_reader(Arc::new(sw_video::FakeReader));
    (seat, films)
}

#[tokio::test(start_paused = true)]
async fn an_agent_films_a_tile_stops_it_and_looks_at_a_sheet() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let picture = bench.served.picture();
    let video = picture.video();
    let cx = Bench::agent();
    let clip = video.start(&cx, tile(1), HOW).await.expect("it runs unasked");
    let [wanted] = films.films().try_into().expect("one film");
    assert_eq!(wanted.of, FilmOf::Tile { tile: TileNumber(1), title: None });
    assert!(
        matches!(wanted.viewer, Viewer::Agent { .. }),
        "the app asks for every frame whether the agent sees it"
    );
    assert!(wanted.folder.ends_with("videos/agents"), "{:?}", wanted.folder);

    let even = SheetTimesOwned::Even(Count::new(3));
    assert_eq!(refused(video.sheet(&cx, clip, even.clone(), 600).await), Some(VideoError::NotReady));
    let listed = video.clips(&cx).await.expect("the list");
    assert_eq!(
        listed.iter().map(|info| (info.clip, &info.state)).collect::<Vec<_>>(),
        [(clip, &ClipStateOwned::Filming)]
    );

    let info = video.stop(&cx, clip).await.expect("it ends");
    assert_eq!(info.state, ClipStateOwned::Ready(ClipEnd::Done));
    assert_eq!(info.length.get(), 4_000_000_000);
    assert_eq!(video.stop(&cx, clip).await.expect("again").state, info.state, "a second stop changes nothing");
    let sheet = video.sheet(&cx, clip, even, 600).await.expect("a sheet");
    let times: Vec<u64> = sheet.cells.iter().map(|cell| cell.at.get()).collect();
    assert_eq!(times, [0, 1_999_999_999, 3_999_999_999]);
    assert_eq!(sheet.picture.size.width, 600);
}

#[tokio::test(start_paused = true)]
async fn an_agent_sees_no_clip_of_the_person_who_sees_and_stops_every_one() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let picture = bench.served.picture();
    let video = picture.video();
    let (agent, person) = (Bench::agent(), Bench::person());
    let own = video.start(&agent, tile(1), HOW).await.expect("it runs");
    let persons = video.start(&person, tile(5), HOW).await.expect("a person films any tile");
    assert!(films.films()[1].folder.ends_with("videos"), "{:?}", films.films()[1].folder);
    assert_eq!(FILMING_MAX, 2);
    assert_eq!(refused(video.start(&agent, tile(1), HOW).await), Some(VideoError::Busy));

    assert_eq!(video.clips(&agent).await.expect("the list").len(), 1);
    assert_eq!(refused(video.stop(&agent, persons).await), Some(VideoError::UnknownClip));
    assert_eq!(video.clips(&person).await.expect("the list").len(), 2);
    let stopped = video.stop(&person, own).await.expect("the person stops any");
    assert_eq!(stopped.state, ClipStateOwned::Ready(ClipEnd::Stopped));
}

#[tokio::test(start_paused = true)]
async fn what_gives_no_picture_gives_no_film_and_leaves_no_clip() {
    let bench = Bench::on_files();
    let (_seat, _films) = filmed(&bench);
    let picture = bench.served.picture();
    let video = picture.video();
    let cx = Bench::agent();
    for (number, why) in [
        (4, PictureError::Private),
        (7, PictureError::Hidden),
        (99, PictureError::UnknownTile),
    ] {
        assert_eq!(
            refused(video.start(&cx, tile(number), HOW).await),
            Some(VideoError::Picture { picture: why }),
            "tile {number}"
        );
    }
    assert!(video.clips(&cx).await.expect("the list").is_empty());
    assert_eq!(refused(video.stop(&cx, ClipId(1)).await), Some(VideoError::UnknownClip));
}

#[tokio::test(start_paused = true)]
async fn a_session_without_an_app_films_nothing() {
    let bench = Bench::new();
    let _seat = seated(&bench, OWN, Arc::default());
    let refusal = bench.served.picture().video().start(&Bench::agent(), tile(1), HOW).await.expect_err("no app");
    assert_eq!(refusal.kind(), Some(ErrorKind::Unavailable), "{refusal:?}");
}

/// REC-13: a policy that lets an agent do outbound things unasked does not cover the microphone.
#[tokio::test(start_paused = true)]
async fn the_microphone_asks_the_person_each_time() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    for _ in 0..2 {
        let served = bench.served.clone();
        let call = tokio::spawn(async move {
            let cx = Bench::agent();
            served.picture().video().start_with_voice(&cx, tile(1), HOW).await
        });
        let approval = bench.pending().await.remove(0);
        assert_eq!(approval.path.as_str(), "picture.video.start_with_voice");
        let always = bench.served.actors().answer(&Bench::person(), approval.id, AnswerOwned::Always).await;
        assert!(always.is_err(), "no yes covers the next film");
        bench.approve_next().await;
        call.await.expect("the task ends").expect_err("not built yet");
    }
    assert!(films.films().is_empty());
}
