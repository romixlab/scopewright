//! `capture.live`: how the tracks of a recording grow, told at most once per interval.

use super::{Opened, Reply, find, time, unread};
use crate::Clock;
use crate::calls::invalid;
use crate::state::Session;
use core::future::poll_fn;
use futures_lite::stream;
use std::collections::VecDeque;
use std::sync::{Arc, Weak};
use sw_api_types::{SessionTime, TrackId, TrackRef};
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
            Opened::new(&find(session, *track)?)?;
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
        let ready = &mut self.ready;
        self.tracks.retain_mut(|followed| {
            let (grown, ended) = match grown(&session, followed.track) {
                Ok(looked) => looked,
                // its run left the session, or it does not read, which the log tells
                Err(_) => return false,
            };
            if followed.told.replace(grown) != Some(grown) {
                ready.push_back(told(followed.track, grown));
            }
            !ended
        });
        Some(())
    }
}

/// What `track` holds now, and whether it can grow no more: its recording ended, or its run closed.
fn grown(session: &Session, track: TrackRef) -> Reply<(Grown, bool)> {
    let written = {
        let tapes = session.tapes();
        let cache = tapes.captures().store().cache().clone();
        let run = tapes.run(track.run).map(|(_, run)| run);
        run.and_then(|run| Some((run.snapshot()?, run.end().is_some(), cache)))
    };
    let ended = written.as_ref().is_none_or(|(_, ended, _)| *ended);
    match written {
        Some((run, _, cache)) if holds(&run, track.track) => {
            Ok((Grown::of(&run, track.track, &cache).map_err(|error| unread(&error))?, ended))
        }
        // a series, or a run that closed
        _ => {
            let placed = find(session, track)?;
            let grown = Opened::new(&placed)?.reader.grown().map_err(|error| unread(&error))?;
            Ok((grown, ended))
        }
    }
}

/// Whether `run` keeps the items of events track `track` in memory.
fn holds(run: &RunSnapshot, track: TrackId) -> bool {
    run.tracks.contains_key(&track) || run.backfill.as_ref().is_some_and(|run| run.tracks.contains_key(&track))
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
