//! An agent asks for the person's voice on its film (REC-13): the app asks on its screen, listens only from there on, and films with
//! the sound card the person answers with. The card is one in memory behind the port of the real ones.

use egui_kittest::kittest::Queryable as _;
use eventfull_audio_in::{FakeEndpoint, FakeInput, UMC202HD_ID};
use futures_lite::future::{block_on, poll_once};
use std::cell::RefCell;
use std::pin::pin;
use std::sync::Arc;
use sw_agent_ui::AgentWidget;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::TileNumber;
use sw_api::sw_layouts_api::TileStepOwned;
use sw_api::sw_picture_api::video::{ClipId, ClipInfoOwned, ClipSound, ClipStateOwned, Videos as _};
use sw_api::sw_picture_api::{Pictures as _, SubjectOwned};
use sw_devices::{NoDevices, SoundPort};
use wire_weaver::CallContext;

use crate::keep::{until, while_drawn};
use crate::project_layout::on_files;
use crate::settled::TestSession;
use crate::ui::app_on;
use crate::video_live::{App, HOW, Paint, Shows, agent, arrange, go_on, info, open, stop};
use crate::video_private::starts;

/// The app's question.
const QUESTION: &str = "Record your voice with the video of Red?";

/// Whether `clip` is filmed now.
fn is_running(clip: &ClipInfoOwned) -> bool {
    matches!(clip.state, ClipStateOwned::Filming | ClipStateOwned::Paused)
}

/// The app with a sound card, an agent and a red tile.
struct Bench {
    h: App,
    session: TestSession,
    card: Arc<FakeInput>,
    agent: CallContext,
    red: TileNumber,
    _folder: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let card = Arc::new(FakeInput::new(FakeEndpoint::umc202hd()));
        let session = on_files(folder.path());
        session.commands().use_voices(Arc::new(SoundPort::new(Arc::new(NoDevices), Arc::clone(&card))));
        let mut h = app_on(session.clone());
        open(&mut h, &session, Box::new(AgentWidget::default()));
        starts(&mut h, folder.path(), "own", "");
        let agent = agent(&session);
        let red = open(&mut h, &session, Paint::new(Shows::Red));
        arrange(&mut h, &session, TileStepOwned::Front(red));
        Self { h, session, card, agent, red, _folder: folder }
    }

    /// The agent asks for a film of the red tile with the voice; the person lets the call through and clicks `answer` in the
    /// question. The film, or `None` when there is none.
    fn asks(&mut self, answer: &str) -> Option<ClipId> {
        let served = self.session.served();
        let picture = served.picture();
        let video = picture.video();
        let mut call = pin!(video.start_with_voice(&self.agent, SubjectOwned::Tile(self.red), HOW));
        let opened = self.card.opens();
        assert!(block_on(poll_once(&mut call)).is_none(), "the person is asked");
        until(&mut self.h, "the call that waits", |h| h.query_by_label("1 call waits").is_some());
        self.h.get_by_label("1 call waits").click();
        until(&mut self.h, "its window", |h| h.query_by_label("Approve once").is_some());
        // the window takes its size
        self.h.run_steps(6);
        assert!(self.h.query_by_label(QUESTION).is_none());
        self.h.get_by_label("Approve once").click();
        self.h.run_steps(4);
        assert_eq!(self.card.opens(), opened, "nothing listens before the question");
        let waits = RefCell::new(call.as_mut());
        until(&mut self.h, "the question", |h| {
            let ended = block_on(poll_once(&mut *waits.borrow_mut()));
            assert!(ended.is_none(), "it waits for the person's answer: {ended:?}");
            h.query_by_label(QUESTION).is_some()
        });
        until(&mut self.h, "the level of the card", |h| h.query_by_label_contains("Level of ").is_some());
        assert!(self.card.streaming(UMC202HD_ID), "the person sees that it is heard");
        assert!(self.session.commands().clips().seen(sw_video::Looks::Person).iter().all(|clip| !is_running(clip)));
        self.h.get_by_label(answer).click();
        let begun = while_drawn(&mut self.h, call);
        until(&mut self.h, "the question goes with its answer", |h| h.query_by_label(QUESTION).is_none());
        begun.ok()
    }

    /// Waits until nobody listens: the card is closed on a thread of its own.
    fn waits_for_silence(&mut self) {
        let card = Arc::clone(&self.card);
        until(&mut self.h, "the card closes", |_| !card.streaming(UMC202HD_ID));
    }
}

#[test]
fn an_agents_film_has_the_voice_once_the_person_says_so() {
    let mut bench = Bench::new();
    let film = bench.asks("Film with my voice").expect("it films");
    go_on(&mut bench.h, &bench.session, film, 3);
    assert!(bench.card.streaming(UMC202HD_ID), "the film hears the card");
    until(&mut bench.h, "the chip shows the voice", |h| h.query_by_label("Mute your voice").is_some());
    stop(&mut bench.h, &bench.session, film);
    assert_eq!(info(&bench.session, film).sounds.as_slice(), [ClipSound::Voice]);
    bench.waits_for_silence();
}

#[test]
fn a_no_closes_the_card_and_films_without_it_or_not_at_all() {
    let mut bench = Bench::new();
    let film = bench.asks("Without the voice").expect("it films");
    bench.waits_for_silence();
    go_on(&mut bench.h, &bench.session, film, 3);
    assert!(bench.h.query_by_label("Mute your voice").is_none(), "there is no voice to mute");
    stop(&mut bench.h, &bench.session, film);
    assert!(info(&bench.session, film).sounds.is_empty());

    assert_eq!(bench.asks("No film"), None);
    bench.waits_for_silence();
    assert_eq!(bench.session.commands().clips().seen(sw_video::Looks::Person).len(), 1, "the one before alone");
}
