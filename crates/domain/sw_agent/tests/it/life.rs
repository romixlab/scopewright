//! Seats, tokens and ends.

use crate::support::{Clock, Counted, start, token};
use core::net::IpAddr;
use futures_lite::future::{block_on, poll_once};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Wake, Waker};
use std::time::Duration;
use sw_agent::{AGENTS_MAX, Agents, Calls, HoldError, Link, Phase, Preset, Seat, SitError, TILE_SESSIONS_MAX, TellError, TileId};
use sw_api_types::{SessionId, SessionTime};
use ww_si::Nanos;

#[test]
fn a_token_is_good_while_its_program_runs() {
    let agents = Agents::default();
    let (shown, program) = start(&agents, 1, 1);
    let mut held = Box::pin(agents.hold(&token(1)).expect("it runs").ended());
    assert!(block_on(poll_once(held.as_mut())).is_none(), "the connection goes on");
    assert!(agents.hold(&token(2)).is_err(), "a token of no tile");
    agents.tell(TileId(1), "[sw:1 I2C1]").expect("it takes a line");
    assert_eq!(program.lines(), ["[sw:1 I2C1]"]);
    agents.end(TileId(1));
    block_on(held);
    assert!(agents.hold(&token(1)).is_err(), "its token is spent");
    assert_eq!(agents.tell(TileId(1), "x"), Err(TellError::Ended));
    drop(shown);
    assert_eq!(program.ends(), 1, "asked once");
}

#[test]
fn a_run_is_over_with_its_program_and_not_with_its_tile() {
    let agents = Agents::default();
    assert!(agents.run(TileId(1)).is_none(), "nothing runs there");
    let _first = start(&agents, 1, 1);
    let first = agents.run(TileId(1)).expect("it runs");
    assert!(first.is_running());
    let _second = agents.sit(seat(1), token(2)).expect("it takes the place of the one before");
    let second = agents.run(TileId(1)).expect("it runs");
    assert!(!first.is_running() && second.is_running(), "the tile is the same, the program is not");
    agents.on_end(&token(2))();
    assert!(!second.is_running(), "it ended by itself");
    assert!(agents.run(TileId(1)).is_none());
}

#[test]
fn the_names_a_project_keeps_differ_too() {
    let agents = Agents::default();
    let there = |tile: u64, host: &str| Seat {
        name: format!("Claude@{host}"),
        host: Some(host.to_owned()),
        ..seat(tile)
    };
    let seats = [seat(1), there(2, "build"), there(3, "bench")];
    let _shown: Vec<_> = (1..).zip(seats).map(|(at, seat)| agents.sit(seat, token(at)).expect("room")).collect();
    let names: Vec<String> = agents.seats().into_iter().map(|seat| seat.name).collect();
    assert_eq!(names, ["Claude", "Claude@build 2", "Claude@bench 3"]);
    let kept: Vec<String> = agents.seats().iter().map(Seat::kept_name).collect();
    assert_eq!(kept, ["Claude", "Claude 2", "Claude 3"]);
}

#[test]
fn a_closing_project_ends_its_agents_alone() {
    let agents = Agents::default();
    let (_one, first) = start(&agents, 1, 1);
    let (_two, second) = start(&agents, 2, 2);
    let names: Vec<String> = agents.seats().into_iter().map(|seat| seat.name).collect();
    assert_eq!(names, ["Claude", "Claude 2"]);
    agents.set_phase(TileId(1), Phase::Working);
    assert_eq!(agents.working(None).len(), 1);
    assert_eq!(agents.working(Some(SessionId(2))), []);
    agents.end_session(SessionId(1));
    assert_eq!((first.ends(), second.ends()), (1, 0));
}

#[test]
fn a_bounded_number_runs() {
    let agents = Agents::default();
    let tiles = 0..u64::try_from(AGENTS_MAX).expect("small");
    let _shown: Vec<_> = tiles.map(|tile| start(&agents, tile, 1)).collect();
    assert_eq!(agents.sit(seat(99), token(99)).err(), Some(SitError::Full));
}

/// A seat for a Claude in tile `tile` of session 1.
fn seat(tile: u64) -> Seat {
    Seat {
        tile: TileId(tile),
        session: SessionId(1),
        name: "Claude".to_owned(),
        preset: Preset::Claude,
        host: None,
    }
}

#[test]
fn a_start_refused_for_room_keeps_the_tile_s_old_text() {
    let agents = Agents::default();
    let (_over, _program) = start(&agents, 99, 1);
    agents.on_end(&token(99))();
    let tiles = 0..u64::try_from(AGENTS_MAX).expect("small");
    let _shown: Vec<_> = tiles.map(|tile| start(&agents, tile, 1)).collect();
    assert_eq!(agents.sit(seat(99), token(100)).err(), Some(SitError::Full));
    assert!(agents.show(TileId(99), SessionId(1)).is_some(), "the text of the ended one is still there");
}

#[test]
fn a_restart_needs_no_room_of_its_own() {
    let agents = Agents::default();
    let tiles = 0..u64::try_from(AGENTS_MAX).expect("small");
    let shown: Vec<_> = tiles.map(|tile| start(&agents, tile, 1)).collect();
    let _again = agents.sit(seat(0), token(99)).expect("it takes the place of the one before");
    assert_eq!(shown[0].1.ends(), 1);
}

#[test]
fn names_differ_however_many_ended_ones_keep_theirs() {
    let agents = Agents::default();
    let count = u64::try_from(AGENTS_MAX).expect("small") + 1;
    let mut shown = Vec::new();
    for tile in 0..count {
        shown.push(start(&agents, tile, 1));
        agents.on_end(&token(tile))();
    }
    let names: Vec<String> = [count, count + 1]
        .into_iter()
        .map(|tile| {
            shown.push(start(&agents, tile, 1));
            agents.seats().pop().expect("it runs").name
        })
        .collect();
    assert_eq!(names, [format!("Claude {}", count + 1), format!("Claude {}", count + 2)]);
}

#[test]
fn an_agent_that_works_and_lost_its_tile_is_told_once() {
    let clock = Clock::default();
    let agents = clock.agents();
    let (working, _one) = start(&agents, 1, 1);
    let (idle, _two) = start(&agents, 2, 1);
    let (_shown, _three) = start(&agents, 3, 1);
    agents.set_phase(TileId(1), Phase::Working);
    agents.set_phase(TileId(3), Phase::Working);
    assert_eq!(agents.take_lost(), [], "each has its tile");
    drop((working, idle));
    let lost = || agents.take_lost().into_iter().map(|lost| lost.seat.tile).collect::<Vec<_>>();
    assert_eq!(lost(), [TileId(1)]);
    assert_eq!(lost(), [], "once per loss");

    let again = agents.show(TileId(1), SessionId(1)).expect("it still runs");
    assert_eq!(lost(), []);
    drop(again);
    assert_eq!(lost(), [TileId(1)], "the next loss is a new one");
    clock.pass(2_000);
    assert_eq!(lost(), [], "it ended");
}

#[test]
fn a_copy_of_a_tile_in_another_project_gets_nothing_of_its_program() {
    let clock = Clock::default();
    let agents = clock.agents();
    let (shown, program) = start(&agents, 1, 1);
    let (tile, other) = (TileId(1), SessionId(2));
    assert!(agents.show(tile, other).is_none(), "it runs for the first project");
    assert!(agents.show_left(tile).is_none(), "its own tile shows it");
    let seat = Seat {
        session: other,
        ..agents.seats().first().expect("it runs").clone()
    };
    assert_eq!(agents.sit(seat, token(2)).err(), Some(SitError::Elsewhere));
    assert_eq!(program.ends(), 0, "a start of the copy ends nothing");
    assert_eq!(agents.session_of(tile), Some(SessionId(1)));

    drop(shown);
    assert!(agents.show_left(tile).is_some(), "a tile built anew finds the program the old one left");
}

#[test]
fn a_tile_rebuilt_within_2_s_keeps_its_program_and_its_connections() {
    let clock = Clock::default();
    let agents = clock.agents();
    let (shown, program) = start(&agents, 1, 1);
    let mut held = Box::pin(agents.hold(&token(1)).expect("it runs").ended());
    drop(shown);
    clock.pass(1_999);
    assert!(agents.hold(&token(1)).is_ok(), "it still runs, and may connect");
    let (again, seat, _program) = agents.show(TileId(1), SessionId(1)).expect("the tile of the other window finds it");
    assert_eq!(seat.name, "Claude");
    clock.pass(10_000);
    assert_eq!(program.ends(), 0, "the wait is off");
    assert!(block_on(poll_once(held.as_mut())).is_none(), "its connection never noticed");

    drop(again);
    clock.pass(1_999);
    assert_eq!(program.ends(), 0, "the next wait is a whole one");
    clock.pass(1);
    assert_eq!(program.ends(), 1, "no tile came");
    block_on(held);
    assert!(agents.show(TileId(1), SessionId(1)).is_none() && agents.hold(&token(1)).is_err());
}

#[test]
fn a_tile_that_moves_twice_in_2_s_has_the_whole_time_again() {
    let clock = Clock::default();
    let agents = clock.agents();
    let (shown, program) = start(&agents, 1, 1);
    drop(shown);
    clock.pass(1_500);
    drop(agents.show(TileId(1), SessionId(1)).expect("it runs"));
    clock.pass(1_500);
    assert_eq!(program.ends(), 0, "the first wait is over, the second is not");
    clock.pass(500);
    assert_eq!(program.ends(), 1);
}

#[test]
fn a_program_goes_on_while_one_of_two_tiles_shows_it() {
    let clock = Clock::default();
    let agents = clock.agents();
    let (one, program) = start(&agents, 1, 1);
    let two = agents.show(TileId(1), SessionId(1)).expect("it runs");
    drop(one);
    clock.pass(5_000);
    assert_eq!(program.ends(), 0);
    drop(two);
    clock.pass(2_000);
    assert_eq!(program.ends(), 1);
}

#[test]
fn the_program_before_in_a_tile_takes_nothing_from_the_next() {
    let clock = Clock::default();
    let agents = clock.agents();
    let (old, first) = start(&agents, 1, 1);
    let (_new, second) = start(&agents, 1, 1);
    assert_eq!(first.ends(), 1, "a restart ends the one before");
    drop(old);
    clock.pass(5_000);
    assert_eq!(second.ends(), 0, "the new one has its own tile");
}

#[test]
fn a_program_that_ended_by_itself_leaves_its_text_and_a_spent_token() {
    let clock = Clock::default();
    let agents = clock.agents();
    let (_shown, _program) = start(&agents, 1, 1);
    let mut ended = agents.on_end(&token(1));
    agents.set_phase(TileId(1), Phase::Working);
    let held = agents.hold(&token(1)).expect("it runs").ended();
    ended();
    block_on(held);
    assert!(agents.hold(&token(1)).is_err(), "nobody speaks for it any more");
    agents.set_phase(TileId(1), Phase::Working);
    assert_eq!(agents.working(None), [], "a late status asks nothing at a close");
    assert_eq!(agents.phase(TileId(1)), None);
    assert_eq!(agents.tell(TileId(1), "x"), Err(TellError::Ended));
    assert_eq!(agents.seats(), []);
    assert!(agents.show(TileId(1), SessionId(1)).is_some(), "a tile rebuilt shows its last text");
}

#[test]
fn only_agents_that_work_or_wait_are_asked_about() {
    let agents = Agents::default();
    let phases = [Phase::Idle, Phase::Working, Phase::Waiting, Phase::Done];
    let _shown: Vec<_> = (1..)
        .zip(phases)
        .map(|(tile, phase)| {
            let shown = start(&agents, tile, 1);
            agents.set_phase(TileId(tile), phase);
            shown
        })
        .collect();
    let tiles: Vec<TileId> = agents.working(Some(SessionId(1))).into_iter().map(|working| working.seat.tile).collect();
    assert_eq!(tiles, [TileId(2), TileId(3)]);
}

#[test]
fn a_quit_asks_every_program_and_waits_for_those_that_go_on() {
    let agents = Agents::default();
    let (_one, first) = start(&agents, 1, 1);
    let (_two, second) = start(&agents, 2, 2);
    let (mut over, goes_on) = (agents.on_end(&token(1)), agents.on_end(&token(2)));
    let ends = agents.end_all();
    assert_eq!((first.ends(), second.ends()), (1, 1));
    assert!(agents.hold(&token(1)).is_err() && agents.hold(&token(2)).is_err(), "no token is good any more");
    over();
    drop(over);
    assert!(!ends.wait(Duration::ZERO), "the second still runs");
    drop(goes_on);
    assert!(agents.end_all().wait(Duration::ZERO), "nothing is left to wait for");
}

#[test]
fn a_quit_waits_until_nothing_of_a_program_runs() {
    let agents = Agents::default();
    let (_shown, _program) = start(&agents, 1, 1);
    let mut over = agents.on_end(&token(1));
    over();
    assert!(!agents.end_all().wait(Duration::ZERO), "it is over, a child of it is not");

    let agents = Agents::default();
    let (_shown, _program) = start(&agents, 1, 1);
    let mut over = agents.on_end(&token(1));
    let ends = agents.end_all();
    let thread = std::thread::spawn(move || {
        over();
        drop(over);
    });
    assert!(ends.wait(Duration::from_secs(20)), "it returns as the program ends");
    thread.join().expect("no panic");
}

#[test]
fn a_quit_waits_for_the_programs_asked_to_end_before() {
    // each way a program leaves the table while it still runs
    let ways: [(&str, fn(&Agents)); 3] = [
        ("its project closed", |agents| agents.end_session(SessionId(1))),
        ("its tile closed", |agents| agents.end(TileId(1))),
        ("another took its tile", |agents| drop(start(agents, 1, 1))),
    ];
    for (way, leave) in ways {
        let clock = Clock::default();
        for is_gone in [false, true] {
            let agents = clock.agents();
            let (_shown, _program) = start(&agents, 1, 1);
            let over = agents.on_end(&token(1));
            leave(&agents);
            let held = (!is_gone).then_some(over);
            assert_eq!(agents.end_all().wait(Duration::ZERO), is_gone, "{way}");
            drop(held);
        }
    }

    let clock = Clock::default();
    let agents = clock.agents();
    let (shown, _program) = start(&agents, 1, 1);
    let _over = agents.on_end(&token(1));
    drop(shown);
    clock.pass(2_000);
    assert!(!agents.end_all().wait(Duration::ZERO), "no tile came");
}

#[test]
fn a_quit_waits_for_a_program_whose_project_closed_as_it_started() {
    for is_taken_before in [false, true] {
        let agents = Agents::default();
        let _shown = agents.sit(seat(1), token(1)).expect("room");
        let taken = is_taken_before.then(|| agents.on_end(&token(1)));
        agents.end_session(SessionId(1));
        let _over = taken.unwrap_or_else(|| agents.on_end(&token(1)));
        let program = Arc::new(Counted::default());
        agents.started(TileId(1), program.clone());
        assert_eq!(program.ends(), 1, "its seat is gone");
        assert!(!agents.end_all().wait(Duration::ZERO), "it still runs");
    }
}

#[test]
fn nothing_starts_once_the_app_quits() {
    let agents = Agents::default();
    assert!(agents.end_all().wait(Duration::ZERO));
    assert_eq!(agents.sit(seat(1), token(1)).err(), Some(SitError::Quits));
}

#[test]
fn an_agents_calls_are_counted_until_they_end() {
    let agents = Agents::default();
    let (_shown, _program) = start(&agents, 1, 1);
    let first = agents.call(TileId(1));
    let second = agents.call(TileId(1));
    assert_eq!(agents.calls(TileId(1)), Calls { begun: 2, open: 2 });
    drop(first);
    assert_eq!(agents.calls(TileId(1)), Calls { begun: 2, open: 1 }, "the other runs on");
    let (_next, _program) = start(&agents, 1, 1);
    drop((second, agents.call(TileId(7))));
    assert_eq!(agents.calls(TileId(1)), Calls::default(), "a call of the program before is not the next one's");
}

/// Counts how often it is woken.
#[derive(Default)]
struct Wakes(AtomicUsize);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }
}

#[test]
fn a_tile_hears_that_its_agent_connected_and_that_it_left() {
    let agents = Agents::default();
    let (_shown, _program) = start(&agents, 1, 1);
    let wakes = Arc::new(Wakes::default());
    let waker = Waker::from(wakes.clone());
    let link = |seconds| agents.link(TileId(1), at(seconds), &waker);
    let woken = || wakes.0.swap(0, Ordering::AcqRel);
    let since = at(5);
    assert_eq!(link(5), Some(Link::Awaited { since, is_open: false }));
    assert_eq!(link(6), Some(Link::Awaited { since, is_open: false }), "waited for since it was first asked");

    let first = agents.hold(&token(1)).expect("it runs");
    assert_eq!(woken(), 1, "however often it asked");
    assert_eq!(link(7), Some(Link::Awaited { since, is_open: true }));
    agents.joined(TileId(1));
    assert_eq!((woken(), link(8)), (1, Some(Link::Joined)));

    let second = agents.hold(&token(1)).expect("it runs");
    drop(first);
    assert_eq!(link(9), Some(Link::Joined), "one of two connections goes on");
    woken();
    drop(second);
    assert_eq!((woken(), link(10)), (1, Some(Link::Lost)), "the end is seen once the window is woken");

    let _third = agents.hold(&token(1)).expect("it runs");
    assert_eq!(link(30), Some(Link::Awaited { since: at(30), is_open: true }), "waited for anew");
    agents.end(TileId(1));
    assert_eq!(link(31), None, "no program");
}

fn at(seconds: i64) -> SessionTime {
    SessionTime::new(Nanos::new(seconds * 1_000_000_000))
}

#[test]
fn one_tile_has_so_many_connections_and_no_more() {
    let agents = Agents::default();
    let (_shown, _program) = start(&agents, 1, 1);
    let mut held: Vec<_> = (0..TILE_SESSIONS_MAX).map(|_| agents.hold(&token(1)).expect("room")).collect();
    assert_eq!(agents.hold(&token(1)).err(), Some(HoldError::Full));
    held.pop();
    assert!(agents.hold(&token(1)).is_ok(), "one that ended leaves its place");
}

#[test]
fn a_token_holds_for_the_address_that_used_it_first() {
    let agents = Agents::default();
    let there = Seat { host: Some("build".to_owned()), ..seat(1) };
    let _shown = agents.sit(there, token(1)).expect("room");
    let (first, other) = (IpAddr::from([100, 64, 0, 1]), IpAddr::from([100, 64, 0, 2]));
    drop(agents.hold_outside(&token(1), first).expect("it runs"));
    assert_eq!(agents.hold_outside(&token(1), other).err(), Some(HoldError::Elsewhere));
    assert!(agents.hold_outside(&token(1), first).is_ok(), "it may connect again");
    let (_here, _program) = start(&agents, 2, 1);
    assert_eq!(agents.hold_outside(&token(2), first).err(), Some(HoldError::Unknown), "an agent of this PC");
    assert!(agents.labelled(&token(1).label()).is_some() && agents.labelled(&token(2).label()).is_none());
}
