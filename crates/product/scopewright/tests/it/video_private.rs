//! What an agent may not see is on no picture of its films, at the very instant a tab, a size or a tile changes too (PLAT-82).
//! The private tile is the terminal of another program, painted blue by that program.

use futures_lite::future::{block_on, poll_once};
use std::path::Path;
use sw_agent_ui::AgentWidget;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{TileNumber, WidgetRefOwned, cut_text};
use sw_api::sw_layouts_api::{Layouts as _, TileStepOwned, Tiles as _, WidgetPlace};
use sw_api::sw_picture_api::SubjectOwned;
use sw_api::sw_picture_api::video::ClipId;
use sw_commands::AreaHold;
use ve_app::prelude::Widget;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;

use egui_kittest::kittest::Queryable as _;

use crate::keep::until;
use crate::lasso::{run_script, screens};
use crate::project_layout::on_files;
use crate::settled::TestSession;
use crate::ui::app_on;
use crate::video_live::{
    App, BLUE, GREY, HOW, Paint, RED, RED_PAINT, Shows, agent, area, arrange, film_as, go_on, open, part, pictures, put, share, stop,
};

/// The most of a picture that may be blue: none, but for what the encoder makes of an edge.
const BLUE_MAX: f64 = 0.0005;

/// Starts a program that says `word` after it wrote `paint`, as the agent of the start page shown.
pub(crate) fn starts(h: &mut App, folder: &Path, word: &str, paint: &str) {
    let script = folder.join(format!("{word}.sh"));
    // it asks for pastes in brackets, as the agents' own programs do
    let reads = format!("printf '\\033[?2004h{paint}'\necho {word}\nwhile read -r line; do :; done\n");
    std::fs::write(&script, reads).expect("the scratch folder takes it");
    run_script(h, &script);
    until(h, word, |h| screens(h).contains(word));
}

/// A red tile beside a private one, both filmed by an agent: the red tile, and the area it had at first.
struct Bench {
    h: App,
    session: TestSession,
    red: TileNumber,
    private: TileNumber,
    films: [ClipId; 2],
    _area: AreaHold,
    _folder: tempfile::TempDir,
}

impl Bench {
    /// The films run, the private tile at `place` of the red one.
    fn new(place: WidgetPlace) -> Self {
        let mut bench = Self::of(place, Paint::new(Shows::Red));
        bench.goes_on();
        bench
    }

    /// The films run, `red` drawing the red tile and the private one at `place` of it.
    fn of(place: WidgetPlace, red: Box<dyn Widget>) -> Self {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let session = on_files(folder.path());
        let mut h = app_on(session.clone());
        // the agent that films: this terminal alone is its own
        let its_own = open(&mut h, &session, Box::new(AgentWidget::default()));
        starts(&mut h, folder.path(), "own", "");
        let own = session.commands().agents().seats().first().expect("it runs").tile;
        let agent = agent(&session);
        let private = open(&mut h, &session, Box::new(AgentWidget::default()));
        starts(&mut h, folder.path(), "painted", "\\033[48;2;30;30;200m\\033[2J");
        let person = CallContext::local();
        let seen = film_as(&mut h, &session, &person, (SubjectOwned::Tile(private), HOW));
        go_on(&mut h, &session, seen, 2);
        stop(&mut h, &session, seen);
        let blue = pictures(&session, seen).last().map(|frame| part(frame, BLUE));
        assert!(blue.is_some_and(|blue| blue > 0.2), "the person sees the terminal blue: {blue:?}");

        let red = open(&mut h, &session, red);
        arrange(&mut h, &session, put(private, WidgetPlace::Beside, red));
        // behind the private one, which takes the room of the red one as that closes
        arrange(&mut h, &session, put(its_own, WidgetPlace::Tab, private));
        arrange(&mut h, &session, TileStepOwned::Front(private));
        let held = area(&session, h.get_by_label(RED_PAINT).rect().shrink(4.0));
        session.commands().give_area(held.id(), own).expect("the agent gets it");
        h.run_steps(4);
        arrange(&mut h, &session, put(private, place, red));
        arrange(&mut h, &session, TileStepOwned::Front(red));

        let films = [SubjectOwned::Tile(red), SubjectOwned::Area(held.id())].map(|what| film_as(&mut h, &session, &agent, (what, HOW)));
        Self { h, session, red, private, films, _area: held, _folder: folder }
    }

    /// Both films get two frames more.
    fn goes_on(&mut self) {
        for film in self.films {
            go_on(&mut self.h, &self.session, film, 2);
        }
    }

    fn arrange(&mut self, step: TileStepOwned) {
        arrange(&mut self.h, &self.session, step);
    }

    /// Ends the films: no picture of them shows the private tile, and the one of the area is grey where it was.
    fn is_kept_private(mut self) {
        for film in self.films {
            stop(&mut self.h, &self.session, film);
        }
        let [tile, area] = self.films.map(|film| pictures(&self.session, film));
        for (what, frames) in [("tile", &tile), ("area", &area)] {
            assert!(frames.first().is_some_and(|frame| part(frame, RED) > 0.3), "the {what} was filmed");
            for (n, frame) in frames.iter().enumerate() {
                let blue = part(frame, BLUE);
                assert!(blue < BLUE_MAX, "picture {n} of the {what} shows the terminal: {blue}");
            }
        }
        let most = area.iter().map(|frame| part(frame, GREY)).fold(0.0, f64::max);
        assert!(most > 0.2, "the terminal came into the area: {most}");
    }
}

#[test]
fn a_private_tile_is_on_no_picture_as_the_tab_changes() {
    let mut bench = Bench::new(WidgetPlace::Tab);
    for _ in 0..3 {
        bench.arrange(TileStepOwned::Front(bench.private));
        bench.h.run_steps(3);
        bench.arrange(TileStepOwned::Front(bench.red));
        bench.goes_on();
    }
    bench.is_kept_private();
}

/// The tile comes to the front and goes in the very next pass: it counts as shown in both.
#[test]
fn a_private_tile_in_front_for_a_single_pass_is_on_no_picture() {
    let mut bench = Bench::new(WidgetPlace::Tab);
    for _ in 0..4 {
        bench.arrange(TileStepOwned::Front(bench.private));
        bench.arrange(TileStepOwned::Front(bench.red));
        bench.goes_on();
    }
    bench.is_kept_private();
}

/// A picture that equals the one before it is skipped, and the ones after it are still judged by the right passes.
#[test]
fn a_private_tile_is_on_no_picture_after_a_picture_that_stood_still() {
    let mut bench = Bench::of(WidgetPlace::Tab, Paint::still());
    // one skipped picture is the case that counts, and how soon it comes is the reel's matter
    for steps in 0..=12 {
        bench.h.run_steps(steps);
        bench.arrange(TileStepOwned::Front(bench.private));
        bench.h.run_steps(3);
        bench.arrange(TileStepOwned::Front(bench.red));
    }
    bench.is_kept_private();
}

#[test]
fn a_private_tile_is_on_no_picture_as_the_sizes_change() {
    let mut bench = Bench::new(WidgetPlace::Beside);
    for percent in [20, 80, 35, 60] {
        bench.arrange(share(bench.red, percent));
        bench.goes_on();
    }
    bench.is_kept_private();
}

#[test]
fn a_private_tile_is_on_no_picture_as_it_closes_over_the_filmed_one() {
    let mut bench = Bench::new(WidgetPlace::Tab);
    bench.arrange(TileStepOwned::Front(bench.private));
    bench.h.run_steps(3);
    bench.h.state_mut().app_mut().shell_mut().retain(|widget, _| widget.base_title() == "Red");
    bench.goes_on();
    bench.is_kept_private();
}

#[test]
fn a_private_tile_is_on_no_picture_as_the_filmed_one_closes() {
    let mut bench = Bench::new(WidgetPlace::Beside);
    bench.h.state_mut().app_mut().shell_mut().retain(|widget, _| widget.base_title() != "Red");
    let [_, area] = bench.films;
    go_on(&mut bench.h, &bench.session, area, 3);
    bench.is_kept_private();
}

/// It comes to the front and closes at the end of the very pass that drew it: no pass has it open, and its picture shows it.
#[test]
fn a_private_tile_that_closes_in_the_only_pass_that_drew_it_is_on_no_picture() {
    let mut bench = Bench::new(WidgetPlace::Tab);
    let cx = CallContext::local();
    let session = bench.session.clone();
    let served = session.served();
    let layouts = served.layouts();
    let tiles = layouts.tiles();
    let front = MaxLen::new(vec![TileStepOwned::Front(bench.private)]).expect("one");
    let mut arranged = std::pin::pin!(tiles.arrange(&cx, front));
    assert!(block_on(poll_once(&mut arranged)).is_none(), "the app is asked and answers in its next pass");
    {
        let seat = bench.session.commands().agents().seats().last().expect("it runs").tile;
        let ctx = bench.h.ctx.clone();
        let app = bench.h.state().app();
        let widget = app
            .shell()
            .widgets()
            .find(|widget| sw_agent_ui::tile_of(*widget) == Some(seat))
            .expect("it is open");
        let named = WidgetRefOwned { kind: cut_text("agent"), source: None, instance: 0 };
        sw_panels::ask_to_close(&ctx, widget, named);
    }
    bench.h.step();
    bench.goes_on();
    bench.is_kept_private();
}
