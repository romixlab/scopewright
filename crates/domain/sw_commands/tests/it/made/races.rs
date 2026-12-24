//! Actors that arrive and leave while tracks are made (SCR-1): the clock lets another one act between two steps.

use super::{OTHER, other_arrives, track, tracks};
use crate::{AGENT, Bench, TokioClock, TokioTasks};
use futures_lite::future::{block_on, poll_once};
use std::sync::{Arc, Mutex};
use sw_api::Scopewright as _;
use sw_api_types::SessionTime;
use sw_capture_api::{Capture as _, TrackKind};
use sw_commands::{Commands, Tick};
use sw_session_api::{Session as _, Tapes as _};
use sw_session_host::Clock;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;

/// What happens at a read of a [MeddledClock].
type Meddling = Box<dyn FnOnce() + Send>;

/// The clock of a bench at one read of which something else happens, as another thread could do it there.
struct MeddledClock {
    clock: Arc<TokioClock>,
    /// How many reads pass before it, and what happens.
    next: Mutex<Option<(u32, Meddling)>>,
}

impl MeddledClock {
    /// `meddling` happens once `reads` more reads passed.
    fn after(&self, reads: u32, meddling: Meddling) {
        *self.next.lock().expect("no panic holds it") = Some((reads, meddling));
    }

    /// Whether it still waits for its read; it happens no more.
    fn still_waits(&self) -> bool {
        self.next.lock().expect("no panic holds it").take().is_some()
    }

    /// What happens at this read.
    fn due(&self) -> Option<Meddling> {
        let mut next = self.next.lock().expect("no panic holds it");
        match next.take()? {
            (0, meddling) => Some(meddling),
            (reads, meddling) => {
                *next = Some((reads - 1, meddling));
                None
            }
        }
    }
}

impl Clock for MeddledClock {
    fn now(&self) -> SessionTime {
        if let Some(meddling) = self.due() {
            meddling();
        }
        self.clock.now()
    }

    fn wall_zero(&self) -> Tick {
        self.clock.wall_zero()
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.clock.sleep_until(at)
    }
}

/// A bench whose clock can be meddled with.
fn meddled() -> (Bench, Arc<MeddledClock>) {
    let mut kept = None;
    let bench = Bench::made(|actors, clock, root| {
        let clock = Arc::new(MeddledClock { clock, next: Mutex::new(None) });
        kept = Some(clock.clone());
        let commands = Commands::new(actors, clock, Arc::new(TokioTasks), [7; 16]);
        commands.use_folders(sw_paths::Folders::under(root.to_owned()));
        commands
    });
    (bench, kept.expect("the bench made its commands"))
}

/// Whether each run on the tapes ended, as the person sees them.
async fn ends(bench: &Bench) -> Vec<bool> {
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    tapes.iter().flat_map(|tape| tape.runs.iter()).map(|run| run.end.is_some()).collect()
}

/// The most reads of the clock one call of these tests makes.
const READS_MAX: u32 = 32;

#[tokio::test(start_paused = true)]
async fn an_actor_that_leaves_while_it_makes_tracks_leaves_no_open_run() {
    let mut made = 0;
    for reads in 0..READS_MAX {
        let (bench, clock) = meddled();
        let actors = bench.commands.actors().clone();
        clock.after(reads, Box::new(move || actors.leave(AGENT)));
        let asked = tracks(None, vec![track("rail", TrackKind::Series, "V")]);
        // refused when the agent left before the call knew it
        let reply = bench.served.capture().create_tracks(&Bench::agent(), asked).await;
        if clock.still_waits() {
            assert!(made > 0, "the agent left at least once between the call's start and its run");
            return;
        }
        let ends = ends(&bench).await;
        made += ends.len();
        assert!(ends.iter().all(|ended| *ended), "left after {reads} reads of the clock: {ends:?}, {reply:?}");
    }
    panic!("a call read the clock {READS_MAX} times");
}

#[tokio::test(start_paused = true)]
async fn an_actor_that_arrives_while_another_leaves_keeps_its_run() {
    for reads in 0..READS_MAX {
        let (bench, clock) = meddled();
        let (actors, served) = (bench.commands.actors().clone(), bench.served.clone());
        clock.after(
            reads,
            Box::new(move || {
                other_arrives(&actors);
                let cx = CallContext::local().with_connection(OTHER);
                let asked = tracks(None, vec![track("rail", TrackKind::Series, "V")]);
                let made = block_on(poll_once(served.capture().create_tracks(&cx, asked)));
                made.expect("answered at once").expect("made");
            }),
        );
        bench.commands.actors().leave(AGENT);
        if clock.still_waits() {
            assert!(reads > 0, "the end of an actor's runs reads the clock");
            return;
        }
        assert_eq!(ends(&bench).await, [false], "arrived after {reads} reads of the clock");
    }
    panic!("a leave read the clock {READS_MAX} times");
}
