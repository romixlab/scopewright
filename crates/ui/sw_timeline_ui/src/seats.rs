//! Play that goes on while a layout is loaded (SCR-13). A layout builds every widget of a desk anew, the timeline too,
//! but where play is belongs to the session, not to the layout: a timeline that goes hands its view, its player and how it
//! plays to the one that takes its seat.
//!
//! The app holds a [KeptPlay] while it closes the old tiles and opens the new ones. The timelines that close meanwhile leave
//! what they had ([Handed]), those that open claim a seat, each in the order of the desk. As the [KeptPlay] goes, each
//! gets the seat of its number; the new timeline takes it at its first frame. What nobody takes over pauses.

use crate::TimelinePanel;
use crate::drawn::Held;
use crate::glide;
use crate::place::{self, Put};
use crate::play::Playback;
use crate::transport::Seen;
use eventfull_timeline::active::TimelineId;
use sw_across::{Across, WindowId};
use sw_commands::Commands;
use sw_linked_ui::linked;
use sw_panels::{Api, Home};
use sw_script_track_ui::ScriptTrack;

/// What a timeline that goes leaves to the one in its seat.
struct Handed {
    /// The count of the session's stores it was built on.
    stores: u64,
    project: place::Home,
    held: Held,
    playback: Playback,
    seen: Seen,
    scripts: ScriptTrack,
    /// What its calls and its player wake.
    home: Home,
    api: Option<Api>,
}

/// What a timeline of a loaded layout begins with: what the one before it left, or nothing.
type Seat = Option<Box<Handed>>;

/// The timelines of a desk while a layout is loaded.
struct Loading {
    window: WindowId,
    left: Vec<Box<Handed>>,
    claims: Vec<TimelineId>,
}

/// The seats of all windows.
#[derive(Default)]
struct Seats {
    loading: Vec<Loading>,
    /// Those given and not taken yet: a timeline takes its own at its first frame, or as it goes.
    given: Vec<(TimelineId, Seat)>,
}

impl Seats {
    fn of(&mut self, window: WindowId) -> Option<&mut Loading> {
        self.loading.iter_mut().find(|loading| loading.window == window)
    }

    fn take(&mut self, id: TimelineId) -> Option<Seat> {
        let at = self.given.iter().position(|(of, _)| *of == id)?;
        Some(self.given.swap_remove(at).1)
    }
}

/// Gives each of `claims` what the one of its number `left`, and gives back the rest. One that `plays` and has no
/// counterpart goes to the first, so that play goes on.
fn seated<T>(claims: Vec<TimelineId>, mut left: Vec<T>, plays: impl Fn(&T) -> bool) -> (Vec<(TimelineId, Option<T>)>, Vec<T>) {
    if !claims.is_empty()
        && let Some(playing) = left.iter().position(plays)
        && playing >= claims.len()
    {
        left.swap(0, playing);
    }
    let mut left = left.into_iter();
    let seats = claims.into_iter().map(|claim| (claim, left.next())).collect();
    (seats, left.collect())
}

/// Keeps play going while the window of `ctx` loads a layout, until the answer is dropped.
#[must_use = "the timelines of the new layout get their seats as it is dropped"]
pub fn keep_play(ctx: &egui::Context) -> KeptPlay {
    let (across, window) = (Across::of(ctx), WindowId::of(ctx));
    across.with(|seats: &mut Seats| seats.loading.push(Loading { window, left: Vec::new(), claims: Vec::new() }));
    KeptPlay { across, window }
}

/// A layout being loaded ([keep_play]).
#[derive(Debug)]
pub struct KeptPlay {
    across: Across,
    window: WindowId,
}

impl Drop for KeptPlay {
    fn drop(&mut self) {
        let rest = self.across.with(|seats: &mut Seats| {
            let at = seats.loading.iter().position(|loading| loading.window == self.window)?;
            let Loading { left, claims, .. } = seats.loading.swap_remove(at);
            let (given, rest) = seated(claims, left, |handed| handed.held.plays());
            seats.given.extend(given);
            Some(rest)
        });
        for handed in rest.iter().flatten() {
            glide::resign(&handed.held.view);
        }
        // a play that ends here tells the session so, which takes locks of its own
        drop(rest);
    }
}

impl TimelinePanel {
    /// Takes a seat where the layout it belongs to is being loaded.
    pub(crate) fn claim_seat(&self) {
        let Some(ctx) = self.home.ctx() else { return };
        let (window, id) = (WindowId::of(&ctx), self.seen.id());
        Across::of(&ctx).with(|seats: &mut Seats| {
            if let Some(loading) = seats.of(window) {
                loading.claims.push(id);
            }
        });
    }

    /// Goes on as the timeline did whose seat this one took, on the session of `commands`: the view that one had, and what
    /// this one's own place still says.
    pub(crate) fn sit(&mut self, ctx: &egui::Context, commands: &Commands) -> (Option<Held>, Put) {
        let id = self.seen.id();
        let Some(seat) = Across::of(ctx).with(|seats: &mut Seats| seats.take(id)) else {
            return (None, Put::Place);
        };
        let Some(handed) = seat else { return (None, Put::AtPlayhead) };
        if handed.stores != commands.stores() || handed.project != place::Home::of(&commands.captures()) {
            // another project came to the front since
            glide::resign(&handed.held.view);
            return (None, Put::Place);
        }
        let Handed { held, playback, seen, scripts, home, api, .. } = *handed;
        self.playback = playback;
        self.seen.go_on(seen);
        self.scripts = scripts;
        self.scripts.timeline_changed();
        self.live_in(home, api);
        (Some(held), Put::Zoom)
    }

    /// Makes `home` the window it is in, and `api` what its calls go to.
    pub(crate) fn live_in(&mut self, home: Home, api: Option<Api>) {
        self.home = home;
        self.owned = linked::Owned::default();
        self.owned.init(&self.home);
        self.api = api;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.analyses = self.api.clone().map(crate::analyse::Analyses::new);
        }
    }

    /// What it leaves; `None` when it draws no track.
    fn leave(&mut self) -> Option<Box<Handed>> {
        let drawn = self.drawn.take().filter(|_| !self.empty)?;
        Some(Box::new(Handed {
            stores: drawn.stores,
            project: drawn.home,
            held: drawn.into_held(),
            playback: core::mem::take(&mut self.playback),
            seen: core::mem::take(&mut self.seen),
            scripts: core::mem::take(&mut self.scripts),
            home: self.home.clone(),
            api: self.api.take(),
        }))
    }
}

impl Drop for TimelinePanel {
    /// Leaves its play to the timeline of the layout being loaded, if one is; else another timeline may lead.
    fn drop(&mut self) {
        let Some(ctx) = self.home.ctx() else { return };
        let (across, window, id) = (Across::of(&ctx), WindowId::of(&ctx), self.seen.id());
        let (seat, is_loading) = across.with(|seats: &mut Seats| {
            let is_loading = seats.of(window).map(|loading| loading.claims.retain(|claim| *claim != id)).is_some();
            (seats.take(id), is_loading)
        });
        if !is_loading {
            if let Some(drawn) = &self.drawn {
                glide::resign(&drawn.view);
            }
            return;
        }
        // one that went before its first frame hands on what it was given
        let Some(handed) = seat.flatten().or_else(|| self.leave()) else {
            return;
        };
        across.with(|seats: &mut Seats| {
            if let Some(loading) = seats.of(window) {
                loading.left.push(handed);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{TimelineId, seated};

    /// What each of `count` new timelines gets of `left`, whose numbers above 9 play, and what nobody gets.
    fn given(count: usize, left: &[u8]) -> (Vec<Option<u8>>, Vec<u8>) {
        let claims: Vec<_> = (0..count).map(|_| TimelineId::new()).collect();
        let (seats, rest) = seated(claims.clone(), left.to_vec(), |handed| *handed > 9);
        assert!(seats.iter().map(|(id, _)| *id).eq(claims), "each seat goes to its own claim");
        (seats.into_iter().map(|(_, handed)| handed).collect(), rest)
    }

    #[test]
    fn each_timeline_goes_on_as_the_one_of_its_number() {
        assert_eq!(given(2, &[1, 12]), (vec![Some(1), Some(12)], vec![]));
        assert_eq!(given(2, &[11]), (vec![Some(11), None], vec![]), "a lone one goes to the first");
        assert_eq!(given(1, &[11, 2]), (vec![Some(11)], vec![2]));
        assert_eq!(given(0, &[11]), (vec![], vec![11]), "no timeline takes the play over");
    }

    #[test]
    fn a_play_without_a_counterpart_goes_on_in_the_first() {
        assert_eq!(given(1, &[1, 12]), (vec![Some(12)], vec![1]));
    }
}
