//! The tiles of the app's windows as the commands know them (PLAT-9, AI-28): what each window tells, what an arrangement
//! makes of a desk, whom it takes a tile from, and what undoes it.
//!
//! `sw_commands` serves `layouts.tiles` with this crate. It keeps the one [Tiling] of the app behind a lock, asks a [Plan]
//! what a call does, waits through [Told] for what the windows tell, and orders the desk from the app through a [Tiler].
//!
//! An agent's changes of one desk close behind each other are one run: one notice, one undo.
//!
//! The scripts of a stretch of the timeline (SCR-13) change the tiles for as long as play is in it. Once play left the last
//! stretch the tiles go back to what they were before the first, under the rule of an agent's undo: only while nobody else
//! changed them since.

#[cfg(feature = "test-support")]
mod fake;
mod list;
mod plan;
mod seen;
mod told;
mod tour;

#[cfg(feature = "test-support")]
pub use fake::FakeTiler;
pub use list::list;
pub use plan::{
    ARRANGING, CLOSING, OPENING, Plan, UNDOING, WHOLE, Who, Wish, anchored, asks, closing_asks, is_checked, opening_asks, projects_showing,
    whole_asks,
};
pub use seen::{CameraLeave, Terminal, TileSeen, Viewer};
pub use told::{HANDS_WAIT_MAX, TILES_WAIT_MAX, Told};
pub use tour::{Back, PutBack};

use futures_channel::oneshot;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use sw_api_types::{ActorId, SessionId, SessionSpan, SessionTime, TileNumber, WidgetRefOwned};
use sw_layouts::tiles::Tiles;
use sw_layouts_api::{LAYOUT_WIDGETS_MAX, TileSize, TilesError};
use tour::Tour;
use wire_weaver::call::BoxFuture;

/// Longest pause between two changes of one agent that are undone together.
pub const RUN_PAUSE_MAX: SessionSpan = SessionSpan::new(10_000_000_000);

/// Most runs of changes kept to undo, and most desks with an enlarged tile; the oldest is forgotten past it.
pub const RUNS_MAX: usize = 32;

/// The app whose windows show the tiles.
pub trait Tiler: Send + Sync {
    /// Shows the desk as `order` says, as one change of the screen, and tells its tiles before it answers.
    fn arrange(&self, order: Order) -> BoxFuture<'static, Result<(), TilesError>>;
}

/// Which desk: a project's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeskKey {
    /// The project.
    pub session: SessionId,
    /// The page.
    pub page: String,
}

/// A desk to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    /// Which one.
    pub desk: DeskKey,
    /// Its tiles.
    pub tiles: Tiles,
    /// The agent that arranged them, to name in a notice with Undo; `None` when no notice is due.
    pub notice: Option<String>,
}

/// Who tells tiles: one window of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Teller(pub u64);

/// What a window tells of its tiles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TilesTold {
    /// The tiles it draws.
    pub tiles: Vec<TileHere>,
    /// The desks it holds.
    pub desks: Vec<Desk>,
}

/// A tile as its window has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileHere {
    /// What it is and shows.
    pub seen: TileSeen,
    /// The widget of the layout in it.
    pub widget: Option<WidgetRefOwned>,
    /// How large it was drawn last.
    pub size: Option<TileSize>,
}

/// A desk as its window has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Desk {
    /// Which one.
    pub key: DeskKey,
    /// Whether its page is the one shown.
    pub is_shown: bool,
    /// Where its tiles are.
    pub tiles: Tiles,
    /// What the person does with them.
    pub hands: HandsOn,
}

/// What the person does with the tiles of a desk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HandsOn {
    /// Drags a tile or an edge between two.
    pub is_dragging: bool,
    /// Types in this one.
    pub typing: Option<TileNumber>,
}

/// The changes of one agent close behind each other.
#[derive(Debug, Clone)]
struct Run {
    desk: DeskKey,
    actor: ActorId,
    /// The desk before the first, and what it was before a tile was enlarged.
    before: (Tiles, Option<Enlarged>),
    /// The desk after the last.
    after: Tiles,
    last: SessionTime,
}

/// A desk with a tile enlarged.
#[derive(Debug, Clone)]
struct Enlarged {
    /// As it was before.
    before: Tiles,
    /// As the last arrangement left it: once it differs, the person changed it.
    left: Tiles,
}

/// What the app tells of its tiles, and what a command left to undo.
#[derive(Default)]
pub struct Tiling {
    /// The app; `None` in a session without one.
    pub tiler: Option<Arc<dyn Tiler>>,
    told: BTreeMap<Teller, TilesTold>,
    /// The commands that wait for a change of `told`.
    waiting: Vec<oneshot::Sender<()>>,
    runs: VecDeque<Run>,
    enlarged: VecDeque<(DeskKey, Enlarged)>,
    /// The widgets closed by a command, whose tiles the app closes: at most [LAYOUT_WIDGETS_MAX].
    closed: VecDeque<WidgetRefOwned>,
    /// At most one a project.
    tours: Vec<Tour>,
    /// The desks a command changes now, each until when at most: their change is not the person's.
    ordered: Vec<(DeskKey, SessionTime)>,
}

/// Adds `new` to `kept`, which forgets its oldest past `kept_max`.
fn keep<T>(kept: &mut VecDeque<T>, new: T, kept_max: usize) {
    if kept.len() >= kept_max {
        kept.pop_front();
    }
    kept.push_back(new);
}

/// Gives each of `tiles` that shows whichever project is in front the project whose desk among `desks` has it: one in a
/// window of its own cannot tell.
fn settle(tiles: &mut [TileHere], desks: &[Desk]) {
    for here in tiles.iter_mut().filter(|here| here.seen.project.is_none()) {
        let tile = here.seen.tile;
        let desk = desks.iter().find(|desk| desk.tiles.all().contains(&tile));
        here.seen.project = desk.map(|desk| desk.key.session);
    }
}

impl Tiling {
    /// Takes what `teller` tells at `now`; `None` once it closed. The projects whose tiles the person moved by hand: no
    /// command changed them, and none opened or closed.
    pub fn tell(&mut self, teller: Teller, mut told: Option<TilesTold>, now: SessionTime) -> Vec<SessionId> {
        if let Some(told) = &mut told {
            let desks: Vec<Desk> = told.desks.iter().chain(self.desks()).cloned().collect();
            settle(&mut told.tiles, &desks);
        }
        if self.told.get(&teller) == told.as_ref() {
            return Vec::new();
        }
        let desks = told.as_ref().map(|told| told.desks.as_slice()).unwrap_or_default();
        let by_hand = desks.iter().filter(|desk| self.is_by_hand(desk, now)).map(|desk| desk.key.session).collect();
        match told {
            Some(told) => self.told.insert(teller, told),
            None => self.told.remove(&teller),
        };
        let desks: Vec<Desk> = self.desks().cloned().collect();
        for told in self.told.values_mut() {
            settle(&mut told.tiles, &desks);
        }
        for waiting in self.waiting.drain(..) {
            // one that gave up is gone
            let _unheard = waiting.send(());
        }
        by_hand
    }

    /// Notes that a command changes the desk `key`, for at most until `until`; [Self::order_done] ends it.
    pub fn order(&mut self, key: &DeskKey, until: SessionTime) {
        self.order_done(key);
        self.ordered.push((key.clone(), until));
    }

    /// The change of the desk `key` by a command is over.
    pub fn order_done(&mut self, key: &DeskKey) {
        self.ordered.retain(|(of, _)| of != key);
    }

    /// The desk of `plan` as its window shows it, which may leave out a split it has no use for.
    fn shown(&self, plan: &Plan) -> Tiles {
        self.desk(&plan.desk).map_or_else(|| plan.after.clone(), |desk| desk.tiles.clone())
    }

    /// Ready once a window tells something new.
    pub fn news(&mut self) -> oneshot::Receiver<()> {
        self.waiting.retain(|waiting| !waiting.is_canceled());
        let (tell, told) = oneshot::channel();
        self.waiting.push(tell);
        told
    }

    /// Every tile told.
    pub fn tiles(&self) -> impl Iterator<Item = &TileHere> {
        self.told.values().flat_map(|told| &told.tiles)
    }

    fn tile(&self, tile: TileNumber) -> Option<&TileHere> {
        self.tiles().find(|here| here.seen.tile == tile)
    }

    fn desks(&self) -> impl Iterator<Item = &Desk> {
        self.told.values().flat_map(|told| &told.desks)
    }

    fn desk(&self, key: &DeskKey) -> Option<&Desk> {
        self.desks().find(|desk| desk.key == *key)
    }

    /// What the desk `key` was before a tile was enlarged; `None` once the person changed it.
    fn enlarged(&self, key: &DeskKey) -> Option<&Enlarged> {
        let (_, enlarged) = self.enlarged.iter().find(|(of, _)| of == key)?;
        self.desk(key)?.tiles.is_like(&enlarged.left).then_some(enlarged)
    }

    fn set_enlarged(&mut self, key: &DeskKey, enlarged: Option<Enlarged>) {
        self.enlarged.retain(|(of, _)| of != key);
        if let Some(enlarged) = enlarged {
            keep(&mut self.enlarged, (key.clone(), enlarged), RUNS_MAX);
        }
    }

    /// Whether a change by `actor` at `now` goes on with the last run of the desk `key`: its own, not long ago, and
    /// nobody changed the tiles since.
    pub fn running(&self, key: &DeskKey, actor: ActorId, now: SessionTime) -> bool {
        let Some(run) = self.runs.iter().rfind(|run| run.desk == *key) else {
            return false;
        };
        let is_soon = now <= run.last + RUN_PAUSE_MAX;
        let is_unchanged = || self.desk(key).is_some_and(|desk| desk.tiles.is_like(&run.after));
        run.actor == actor && is_soon && is_unchanged()
    }

    /// Forgets project `id`, which closed.
    pub fn forget(&mut self, id: SessionId) {
        self.runs.retain(|run| run.desk.session != id);
        self.enlarged.retain(|(key, _)| key.session != id);
        self.tours.retain(|tour| !tour.is_of(id));
        self.ordered.retain(|(key, _)| key.session != id);
    }

    /// Notes that `widget` left the layout by a command.
    pub fn close(&mut self, widget: WidgetRefOwned) {
        if self.tiler.is_some() {
            keep(&mut self.closed, widget, LAYOUT_WIDGETS_MAX);
        }
    }

    /// Takes the widgets a command closed, whose tiles are to close.
    pub fn take_closed(&mut self) -> Vec<WidgetRefOwned> {
        self.closed.drain(..).collect()
    }

    /// Keeps what undoes `plan`, which the app shows since `last`, in the run that `goes_on` or a new one.
    pub fn note(&mut self, who: &Who, plan: &Plan, (wish, goes_on, last): (Wish<'_>, bool, SessionTime)) {
        let after = self.shown(plan);
        let was = self.enlarged.iter().find(|(key, _)| *key == plan.desk).map(|(_, enlarged)| enlarged.clone());
        self.set_enlarged(&plan.desk, plan.left(&after));
        if matches!(wish, Wish::Undo) {
            let at = self.runs.iter().rposition(|run| run.desk == plan.desk);
            at.and_then(|at| self.runs.remove(at));
            return;
        }
        if !who.is_agent() {
            return;
        }
        let run = self.runs.iter_mut().rfind(|run| run.desk == plan.desk);
        match run.filter(|_| goes_on) {
            Some(run) => {
                run.after = after;
                run.last = last;
            }
            None => {
                let run = Run {
                    desk: plan.desk.clone(),
                    actor: who.actor,
                    before: (plan.before.clone(), was),
                    after,
                    last,
                };
                keep(&mut self.runs, run, RUNS_MAX);
            }
        }
    }
}
