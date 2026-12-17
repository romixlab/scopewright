//! `capture.live`: how the tracks of a recording grow, told at most once per interval.

use super::{Opened, Reply, time};
use crate::calls::invalid;
use crate::state::Session;
use crate::{Clock, marks};
use core::future::poll_fn;
use futures_lite::stream;
use std::collections::VecDeque;
use std::sync::{Arc, Weak};
use sw_api_types::{SessionTime, TrackRef};
use sw_capture::Tick;
use sw_capture::eventfull_store::{RunSnapshot, Subscription};
use sw_capture_api::{ItemPlace, LIVE_EVERY_MAX, LIVE_EVERY_MIN, TrackTick};
use sw_reader::Grown;
use wire_weaver::call::{Error, ItemStream, item_stream};
use ww_si::{Index, Millis, Nanos};

/// The growth of `tracks`: each as it is now, then at most once per `every` those that grew.
pub(crate) fn live(session: &Arc<Session>, tracks: &[TrackRef], every: Millis<u32>) -> Reply<ItemStream<TrackTick>> {
    if tracks.is_empty() {
        return Err(invalid(0, "name a track to follow"));
    }
    if !(LIVE_EVERY_MIN..=LIVE_EVERY_MAX).contains(&every) {
        return Err(invalid(1, "from 10 ms to 60 s"));
    }
    let mut followed = Vec::with_capacity(tracks.len());
    for track in tracks {
        if !followed.iter().any(|known: &Followed| known.track == *track) {
            Opened::new(session, *track)?;
            followed.push(Followed { track: *track, told: None });
        }
    }
    let news = session.tapes().captures().store().subscribe();
    let every = Nanos::new(i64::from(every.get()).saturating_mul(1_000_000));
    let live = Live {
        session: Arc::downgrade(session),
        clock: session.clock.clone(),
        news,
        tracks: followed,
        ready: VecDeque::new(),
        every,
        looked: None,
    };
    Ok(item_stream(stream::unfold(live, |mut live| async move {
        live.next().await.map(|tick| (Ok::<_, Error>(tick), live))
    })))
}

/// A track followed, and how far it had grown when the caller was last told.
struct Followed {
    track: TrackRef,
    told: Option<Grown>,
}

/// One caller's view of growing tracks. It ends with the session, or once no track of it can grow.
struct Live {
    session: Weak<Session>,
    clock: Arc<dyn Clock>,
    /// Tells that the store changed.
    news: Subscription,
    /// The tracks that can still grow.
    tracks: Vec<Followed>,
    /// What the last look found, not told yet.
    ready: VecDeque<TrackTick>,
    every: Nanos<i64>,
    /// When the tracks were last looked at.
    looked: Option<SessionTime>,
}

impl Live {
    async fn next(&mut self) -> Option<TrackTick> {
        loop {
            if let Some(tick) = self.ready.pop_front() {
                return Some(tick);
            }
            if self.tracks.is_empty() {
                return None;
            }
            if let Some(looked) = self.looked {
                // The store wakes at each change; what it held before the look is in the look.
                poll_fn(|cx| self.news.poll_changed(cx).map(|_| ())).await;
                let next = SessionTime::new(Nanos::new(looked.raw().saturating_add(self.every.get())));
                if self.clock.now() < next {
                    self.clock.sleep_until(next).await;
                }
            }
            self.look()?;
        }
    }

    /// Looks at every track. `None` once the session ended.
    fn look(&mut self) -> Option<()> {
        let session = self.session.upgrade()?;
        self.looked = Some(session.clock.now());
        // From here on a change is news: a look drops what the store told before it.
        self.news.take();
        let (ready, clock) = (&mut self.ready, &session);
        self.tracks.retain_mut(|followed| {
            let Some((run, ended)) = run_of(clock, followed.track) else {
                return false;
            };
            let cache = clock.tapes().captures().store().cache().clone();
            match Grown::of(&run, followed.track.track, &cache) {
                Ok(grown) => {
                    if followed.told.replace(grown) != Some(grown) {
                        ready.push_back(told(followed.track, grown));
                    }
                }
                Err(error) => marks::not_read(&error),
            }
            !ended
        });
        Some(())
    }
}

/// What the run of `track` holds now, and whether its recording ended. `None` once its run left the session or its
/// run closed.
fn run_of(session: &Session, track: TrackRef) -> Option<(RunSnapshot, bool)> {
    let tapes = session.tapes();
    let run = super::run_of(&tapes, track).ok()?;
    Some((run.snapshot()?, run.end().is_some()))
}

fn told(track: TrackRef, grown: Grown) -> TrackTick {
    let place = |(at, nth): (Tick, u64)| ItemPlace { track, at: time(at), nth: Index::new(nth) };
    let last_item = grown.last.map(place);
    TrackTick {
        track,
        items: grown.items,
        last: last_item.map(|item| item.at),
        last_item,
    }
}
