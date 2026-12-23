//! An agent in a tile through the gate (AI-27, AI-28, AI-29): the project and the place it acts on, its links, and what
//! the person hands it.

use crate::session::name;
use crate::{AGENT, Bench};
use std::sync::{Arc, Mutex};
use sw_agent::{Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{SessionTime, TargetOwned, WidgetRefOwned};
use sw_commands::{HandOver, HandOverError, Placement, Reveal, SESSION};
use sw_layouts_api::{Layouts as _, WidgetPlace};
use sw_session_api::{Project as _, Session as _};
use sw_view_api::{LinkId, View as _, ViewError};
use wire_weaver::ConnectionId;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// A program that keeps the lines it is told.
#[derive(Default)]
struct Told(Mutex<Vec<String>>);

impl Program for Told {
    fn end(&self) {}

    fn paste(&self, line: &str) -> Result<(), TellError> {
        self.0.lock().expect("no test panicked").push(line.to_owned());
        Ok(())
    }
}

const TILE: TileId = TileId(5);

/// Seats the bench's agent in [TILE], which runs `program`.
fn seated(bench: &Bench, program: Arc<Told>) -> Shown {
    let seat = Seat {
        tile: TILE,
        session: bench.commands.focused(),
        name: "Claude".to_owned(),
        preset: Preset::Claude,
    };
    let shown = bench.commands.agents().sit(seat.clone(), Token::new([1; 16])).expect("room");
    bench.commands.agents().started(TILE, program);
    bench.commands.take_seat(ConnectionId(AGENT.0), &seat).expect("its project is open");
    shown
}

fn text<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn at(nanos: i64) -> TargetOwned {
    TargetOwned::Time(SessionTime::new(Nanos::new(nanos)))
}

#[tokio::test(start_paused = true)]
async fn what_an_agent_opens_goes_beside_its_own_tile() {
    let bench = Bench::new();
    let _shown = seated(&bench, Arc::default());
    let layouts = bench.served.layouts();
    let opened = layouts.open_widget(&Bench::agent(), text("terminal"), None, None).await.expect("a known kind");
    let beside = Placement { place: WidgetPlace::Beside, at: Some(TILE) };
    assert_eq!(bench.commands.take_placement(&opened), Some(beside));
    assert_eq!(bench.commands.take_placement(&opened), None, "taken once");

    let place = Some(WidgetPlace::Below);
    let asked = layouts.open_widget(&Bench::agent(), text("terminal"), None, place).await.expect("a known kind");
    let below = Placement { place: WidgetPlace::Below, at: Some(TILE) };
    assert_eq!(bench.commands.take_placement(&asked), Some(below), "the side it asked for");

    let own = layouts.open_widget(&Bench::person(), text("terminal"), None, None).await.expect("a known kind");
    assert_eq!(bench.commands.take_placement(&own), None, "the person's goes to a tab as always");
}

#[tokio::test(start_paused = true)]
async fn an_open_widget_comes_to_the_front_on_request() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    let widget = layouts.open_widget(&Bench::person(), text("terminal"), None, None).await.expect("a known kind");
    layouts.reveal(&Bench::agent(), widget.clone()).await.expect("it is open");
    let session = bench.commands.focused();
    assert_eq!(bench.commands.take_reveals(), [Reveal { widget: widget.clone(), session }]);
    assert_eq!(bench.commands.take_reveals(), [], "taken once");
    let closed = WidgetRefOwned { instance: 9, ..widget };
    assert!(layouts.reveal(&Bench::agent(), closed).await.is_err(), "no such widget is open");
}

#[tokio::test(start_paused = true)]
async fn a_link_keeps_its_number_and_leads_to_its_target() {
    let bench = Bench::new();
    let view = bench.served.view();
    let cx = Bench::agent();
    assert_eq!(view.link(&cx, at(5), text("the dip")).await.expect("room").as_str(), "sw:1");
    assert_eq!(view.link(&cx, at(9), text("the edge")).await.expect("room").as_str(), "sw:2");
    assert_eq!(view.link(&cx, at(5), text("the drop")).await.expect("room").as_str(), "sw:1", "the same target");
    let linked = view.linked(&cx, LinkId(1)).await.expect("made");
    assert_eq!((linked.name.as_str(), linked.target, linked.is_gone), ("the drop", at(5), false));
    let unknown = view.linked(&cx, LinkId(3)).await.expect_err("never made");
    assert!(matches!(unknown, CallError::Api(ViewError::Lookup { .. })), "{unknown:?}");
    assert!(view.link(&cx, at(1), text(" ")).await.is_err(), "a name is not blank");
}

#[tokio::test(start_paused = true)]
async fn what_the_person_hands_over_is_one_line_on_the_prompt() {
    let bench = Bench::new();
    let program = Arc::new(Told::default());
    let shown = seated(&bench, Arc::clone(&program));
    assert_eq!(bench.commands.agents_here(), [(TILE, "Claude".to_owned())]);
    let what = HandOver {
        target: at(5),
        name: "I2C1".to_owned(),
        what: "I2C1, 12.4 ms\r".to_owned(),
    };
    bench.commands.hand_over(TILE, what.clone()).expect("it runs");
    assert_eq!(*program.0.lock().expect("no test panicked"), ["[sw:1 I2C1, 12.4 ms]"], "no Enter");
    bench.commands.agents().end(TILE);
    drop(shown);
    let ended = bench.commands.hand_over(TILE, what);
    assert_eq!(ended, Err(HandOverError::Tell(TellError::Ended)));
}

/// The agent of the closed project is gone by the time the close answers: its next call acts on no other project.
async fn gone(bench: &Bench) {
    assert_eq!(bench.commands.agents().seats(), [], "its program ended");
    assert!(bench.commands.actors().me(AGENT).is_err(), "its actor left");
    assert_eq!(bench.commands.tile_of(ConnectionId(AGENT.0)), None);
    let late = bench.served.session().current(&Bench::agent()).await;
    assert!(late.is_err(), "a late call is refused: {late:?}");
}

#[tokio::test(start_paused = true)]
async fn a_closed_project_takes_its_agents_with_it() {
    let bench = Bench::new();
    let _shown = seated(&bench, Arc::default());
    let session = bench.served.session();
    let b = session.new(&Bench::person(), name("bench B")).await.expect("room for one more");
    // A window closes it: the main one stays on B, which is empty and would close when left.
    let window = bench.commands.window().expect("a window opens");
    let caller = window.commands().caller();
    caller.session().attach(&caller.cx(), SESSION).await.expect("its agent keeps it open");
    caller.session().project().discard_and_close(&caller.cx()).await.expect("closed");
    assert_eq!(bench.commands.focused(), b);
    gone(&bench).await;
}

#[tokio::test(start_paused = true)]
async fn the_only_project_takes_its_agents_with_it_too() {
    let bench = Bench::new();
    let _shown = seated(&bench, Arc::default());
    bench.served.session().project().discard_and_close(&Bench::person()).await.expect("closed");
    assert_eq!(bench.commands.focused(), SESSION, "the session goes on, untitled");
    gone(&bench).await;
}
