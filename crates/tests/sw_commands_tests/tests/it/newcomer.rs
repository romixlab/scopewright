//! A caller that leaves, and the next one on its connection: what the first began never goes on for the second.

use crate::videos::{HOW, asked_each_time, card, filmed, tile, voiced, wanted};
use crate::{AGENT, Bench};
use std::sync::{Arc, Weak};
use sw_actors::Joining;
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, Face};
use sw_commands::{FakeVideographer, FilmWanted, RenderWanted, Videographer, VoiceAnswer};
use sw_picture_api::video::{ClipEnd, ClipId, ClipStateOwned, Videos as _};
use sw_picture_api::{PictureError, Pictures as _};
use sw_video::ClipTeller;
use wire_weaver::call::{BoxFuture, ErrorKind};

/// The agent leaves, and another one joins on its connection.
pub(crate) fn replaces_the_agent(bench: &Bench) {
    let actors = bench.commands.actors();
    actors.leave(AGENT);
    let newcomer = Joining {
        name: "other",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    actors.join(AGENT, &newcomer, bench.commands.now()).expect("the number is free");
}

#[tokio::test(start_paused = true)]
async fn a_picked_microphone_films_for_nobody_who_gets_the_connection() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let _voices = card(&bench);
    let call = voiced(&bench, Bench::agent());
    asked_each_time(&bench, "picture.video.start_with_voice").await;
    let film = wanted(&bench, 1).await.remove(0);
    replaces_the_agent(&bench);
    bench.commands.answer_voice(film.id, VoiceAnswer::WithoutVoice);
    let refused = call.await.expect("the task ends").expect_err("its caller left");
    assert_eq!(refused.kind(), Some(ErrorKind::Denied), "{refused:?}");
    assert!(films.films().is_empty(), "nothing is filmed");
}

/// An app that films as `films` does, but before the first frame another agent replaces that of `bench`.
struct SlowToBegin {
    films: Arc<FakeVideographer>,
    bench: Weak<Bench>,
}

impl Videographer for SlowToBegin {
    fn film(&self, wanted: FilmWanted, teller: ClipTeller) -> BoxFuture<'static, Result<(), PictureError>> {
        replaces_the_agent(&self.bench.upgrade().expect("the test goes on"));
        self.films.film(wanted, teller)
    }

    fn stop(&self, clip: ClipId, end: ClipEnd) {
        self.films.stop(clip, end);
    }

    fn render(&self, wanted: RenderWanted, teller: ClipTeller) {
        self.films.render(wanted, teller);
    }
}

#[tokio::test(start_paused = true)]
async fn a_film_ends_with_its_caller_also_when_another_gets_its_connection() {
    let bench = Arc::new(Bench::on_files());
    let (_seat, films) = filmed(&bench);
    bench.commands.use_videographer(Arc::new(SlowToBegin { films, bench: Arc::downgrade(&bench) }));
    let clip = bench.served.picture().video().start(&Bench::agent(), tile(1), HOW).await.expect("it began");
    let info = bench.commands.clips().one(sw_video::Looks::Person, clip).expect("on the list");
    assert_eq!(info.state, ClipStateOwned::Ready(ClipEnd::CallerGone));
}
