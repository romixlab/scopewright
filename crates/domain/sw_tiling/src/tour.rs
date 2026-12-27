//! The tiles while play is in a stretch of the timeline (SCR-13): what they were before, and what puts them back.

use crate::{Desk, DeskKey, Enlarged, Order, Plan, TILES_WAIT_MAX, Tiling};
use std::sync::Arc;
use sw_api_types::{EntryRef, SessionId, SessionTime};
use sw_layouts::tiles::Tiles;

/// Shows the layout again that was there before a script loaded another.
pub type PutBack = Arc<dyn Fn() + Send + Sync>;

/// What puts the tiles of a project back once play left its last stretch.
pub enum Back {
    /// These desks, which no notice names.
    Desks(Vec<Order>),
    /// The layout before.
    Layout(PutBack),
}

/// A desk while play is in a stretch.
struct Toured {
    key: DeskKey,
    /// The desk before the first stretch, and what it was before a tile was enlarged.
    before: (Tiles, Option<Enlarged>),
    /// As the scripts of play left it: once it differs, somebody else changed it.
    left: Tiles,
    /// Its next changes are those of play.
    settles: Option<Settles>,
}

/// How long the changes of a desk are those of play, each until a time at most.
#[derive(Clone, Copy)]
enum Settles {
    /// It goes back: the next change is that.
    Back(SessionTime),
    /// A layout loads, which may take several changes.
    Loads(SessionTime),
}

/// The stretches of a project that play is in, and the desks as they were before.
pub(crate) struct Tour {
    session: SessionId,
    /// None once play left the last one, while the tiles go back.
    inside: Vec<EntryRef>,
    desks: Vec<Toured>,
    /// The layout before a script loaded another.
    layout: Option<PutBack>,
}

/// Whether `a` and `b` have the same tiles, wherever they are.
fn has_same_tiles(a: &Tiles, b: &Tiles) -> bool {
    let sorted = |tiles: &Tiles| {
        let mut all = tiles.all();
        all.sort_unstable_by_key(|tile| tile.0);
        all
    };
    sorted(a) == sorted(b)
}

impl Toured {
    /// Whether its next change is one of play still at `now`.
    fn is_settling(&self, now: SessionTime) -> bool {
        self.settles.is_some_and(|(Settles::Back(until) | Settles::Loads(until))| now < until)
    }

    /// Until when at most it goes back, if it does so at `now`.
    fn goes_back(&self, now: SessionTime) -> Option<SessionTime> {
        match self.settles? {
            Settles::Back(until) => (now < until).then_some(until),
            Settles::Loads(_) => None,
        }
    }
}

impl Tour {
    /// Whether it is one of project `session`.
    pub(crate) fn is_of(&self, session: SessionId) -> bool {
        self.session == session
    }
}

impl Tiling {
    /// Whether the person moved the tiles of `desk`, told at `now`. A change that play made is taken as its own.
    pub(crate) fn is_by_hand(&mut self, desk: &Desk, now: SessionTime) -> bool {
        let Some(was) = self.desk(&desk.key).map(|was| &was.tiles).filter(|was| !was.is_like(&desk.tiles)) else {
            return false;
        };
        let is_moved = has_same_tiles(was, &desk.tiles);
        let mut desks = self.tours.iter_mut().flat_map(|tour| &mut tour.desks);
        if let Some(toured) = desks.find(|toured| toured.key == desk.key && toured.is_settling(now)) {
            toured.left = desk.tiles.clone();
            if matches!(toured.settles, Some(Settles::Back(_))) {
                toured.settles = None;
            }
            return false;
        }
        is_moved && !self.ordered.iter().any(|(key, until)| *key == desk.key && now < *until)
    }

    /// Takes that play entered the stretch `entry` of project `session` at `now`: before the first one the desks are kept as
    /// they are.
    pub fn enter(&mut self, session: SessionId, entry: EntryRef, now: SessionTime) {
        // tiles that go back still are as they will be, not as they are
        let goes_on = |tour: &Tour| !tour.inside.is_empty() || tour.desks.iter().any(|desk| desk.goes_back(now).is_some());
        self.tours.retain(|tour| tour.session != session || goes_on(tour));
        if let Some(tour) = self.tours.iter_mut().find(|tour| tour.session == session) {
            if !tour.inside.contains(&entry) {
                tour.inside.push(entry);
            }
            return;
        }
        let own = self.desks().filter(|desk| desk.key.session == session);
        let desks = own.map(|desk| self.toured(&desk.key, &desk.tiles)).collect();
        self.tours.push(Tour { session, inside: vec![entry], desks, layout: None });
    }

    /// The desk `key` with its `tiles`, before play changes it.
    fn toured(&self, key: &DeskKey, tiles: &Tiles) -> Toured {
        let enlarged = self.enlarged(key).cloned();
        Toured {
            key: key.clone(),
            before: (tiles.clone(), enlarged),
            left: tiles.clone(),
            settles: None,
        }
    }

    /// Whether play is in a stretch of project `session`.
    pub fn is_toured(&self, session: SessionId) -> bool {
        self.tours.iter().any(|tour| tour.session == session && !tour.inside.is_empty())
    }

    /// Until when the tiles of project `session` go back at most, if they do so at `now`.
    pub fn goes_back(&self, session: SessionId, now: SessionTime) -> Option<SessionTime> {
        let tour = self.tours.iter().find(|tour| tour.session == session)?;
        tour.desks.iter().filter_map(|desk| desk.goes_back(now)).max()
    }

    /// Notes that a script that play started made `plan`, which the app shows now; outside a stretch it stays.
    pub fn note_toured(&mut self, plan: &Plan) {
        let after = self.shown(plan);
        let is_new = !self.tours.iter().any(|tour| tour.desks.iter().any(|desk| desk.key == plan.desk));
        let new = is_new.then(|| self.toured(&plan.desk, &plan.before));
        let Some(tour) = self.tours.iter_mut().find(|tour| tour.session == plan.desk.session) else {
            return;
        };
        tour.desks.extend(new);
        let desk = tour.desks.iter_mut().find(|desk| desk.key == plan.desk);
        // changed by another before: theirs stays
        if let Some(desk) = desk.filter(|desk| desk.left.is_like(&plan.before)) {
            desk.left = after;
        }
    }

    /// Notes that a script that play started loads a layout at `now`, in a stretch of project `session`; `before` shows the
    /// one again that is there now.
    pub fn load_toured(&mut self, session: SessionId, before: PutBack, now: SessionTime) {
        let shown: Vec<(DeskKey, Tiles)> = self.desks().map(|desk| (desk.key.clone(), desk.tiles.clone())).collect();
        let Some(tour) = self.tours.iter_mut().find(|tour| tour.session == session) else {
            return;
        };
        tour.layout.get_or_insert(before);
        for desk in &mut tour.desks {
            let is_own = shown.iter().any(|(key, tiles)| *key == desk.key && tiles.is_like(&desk.left));
            desk.settles = is_own.then_some(Settles::Loads(now + TILES_WAIT_MAX));
        }
    }

    /// Takes that play left the stretch `entry` of project `session` at `now`: what puts the tiles back, once it was the
    /// last one. A desk that anybody else changed stays as it is; so does a layout, when any desk was.
    pub fn leave(&mut self, session: SessionId, entry: EntryRef, now: SessionTime) -> Option<Back> {
        let at = self.tours.iter().position(|tour| tour.session == session && tour.inside.contains(&entry))?;
        let mut tour = self.tours.swap_remove(at);
        tour.inside.retain(|inside| *inside != entry);
        if !tour.inside.is_empty() {
            self.tours.push(tour);
            return None;
        }
        let is_own = |desk: &Toured| desk.is_settling(now) || self.desk(&desk.key).is_none_or(|now| now.tiles.is_like(&desk.left));
        let until = now + TILES_WAIT_MAX;
        if let Some(before) = tour.layout.clone() {
            if !tour.desks.iter().all(is_own) {
                return None;
            }
            tour.desks.iter_mut().for_each(|desk| desk.settles = Some(Settles::Back(until)));
            self.tours.push(tour);
            return Some(Back::Layout(before));
        }
        tour.desks.retain(is_own);
        let orders: Vec<Order> = tour.desks.iter_mut().filter_map(|desk| self.put_back(desk, until)).collect();
        if orders.is_empty() {
            return None;
        }
        self.tours.push(tour);
        Some(Back::Desks(orders))
    }

    /// The order that puts `toured` back until `until`; `None` when it is as it was, or its window closed.
    fn put_back(&mut self, toured: &mut Toured, until: SessionTime) -> Option<Order> {
        let now = self.desk(&toured.key)?.tiles.clone();
        let (before, enlarged) = &toured.before;
        let tiles = now.put_back(before.clone());
        if now.is_like(&tiles) {
            return None;
        }
        // nothing of play is left to undo there
        self.runs.retain(|run| run.desk != toured.key || !run.after.is_like(&now));
        self.set_enlarged(&toured.key, enlarged.clone());
        toured.left = tiles.clone();
        toured.settles = Some(Settles::Back(until));
        Some(Order { desk: toured.key.clone(), tiles, notice: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HandsOn, Teller, TilesTold};
    use sw_api_types::TileNumber;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_layouts::tiles::{Axis, Node, Part, TileWindow, WindowNumber};
    use ww_si::Nanos;

    const PROJECT: SessionId = SessionId(1);
    const WINDOW: Teller = Teller(1);

    fn at(nanos: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanos))
    }

    fn entry(ordinal: u64) -> EntryRef {
        EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal })
    }

    fn key() -> DeskKey {
        DeskKey { session: PROJECT, page: "timeline".to_owned() }
    }

    /// Two tiles beside each other, the first `weight` times as wide.
    fn beside(weight: f32) -> Tiles {
        let part = |weight, tile| Part { weight, node: Node::one(TileNumber(tile)) };
        let root = Node::Split { axis: Axis::Row, parts: vec![part(weight, 1), part(1.0, 2)] };
        Tiles {
            windows: vec![TileWindow { root: Some(root), ..TileWindow::empty(WindowNumber::MAIN) }],
        }
    }

    /// The window shows `tiles`; the projects whose tiles the person moved.
    fn shows(tiling: &mut Tiling, tiles: Tiles) -> Vec<SessionId> {
        shows_at(tiling, tiles, at(1))
    }

    fn shows_at(tiling: &mut Tiling, tiles: Tiles, now: SessionTime) -> Vec<SessionId> {
        let desk = Desk { key: key(), is_shown: true, tiles, hands: HandsOn::default() };
        tiling.tell(WINDOW, Some(TilesTold { tiles: Vec::new(), desks: vec![desk] }), now)
    }

    /// A script of play makes the desk as `tiles`.
    fn plays(tiling: &mut Tiling, tiles: Tiles) {
        let before = tiling.desk(&key()).expect("told").tiles.clone();
        tiling.order(&key(), at(100));
        assert!(shows(tiling, tiles.clone()).is_empty(), "no hand moved them");
        tiling.order_done(&key());
        tiling.note_toured(&Plan { desk: key(), before, after: tiles, enlarged: None });
    }

    fn put_back(back: Option<Back>) -> Vec<Tiles> {
        match back {
            Some(Back::Desks(orders)) => orders.into_iter().map(|order| order.tiles).collect(),
            Some(Back::Layout(_)) => panic!("no layout was loaded"),
            None => Vec::new(),
        }
    }

    #[test]
    fn the_tiles_go_back_once_the_last_stretch_is_left() {
        let mut tiling = Tiling::default();
        shows(&mut tiling, beside(1.0));
        tiling.enter(PROJECT, entry(1), at(1));
        plays(&mut tiling, beside(2.0));
        tiling.enter(PROJECT, entry(2), at(1));
        plays(&mut tiling, beside(3.0));
        assert!(put_back(tiling.leave(PROJECT, entry(1), at(1))).is_empty(), "it is in one still");
        assert_eq!(put_back(tiling.leave(PROJECT, entry(2), at(1))), [beside(1.0)]);

        // the next stretch begins before the window shows them
        assert!(tiling.goes_back(PROJECT, at(1)).is_some());
        tiling.enter(PROJECT, entry(3), at(1));
        assert!(shows(&mut tiling, beside(1.0)).is_empty(), "play put them back");
        assert_eq!(tiling.goes_back(PROJECT, at(1)), None);
        plays(&mut tiling, beside(4.0));
        assert_eq!(put_back(tiling.leave(PROJECT, entry(3), at(1))), [beside(1.0)]);
    }

    #[test]
    fn tiles_moved_by_hand_stay() {
        let mut tiling = Tiling::default();
        shows(&mut tiling, beside(1.0));
        tiling.enter(PROJECT, entry(1), at(1));
        plays(&mut tiling, beside(2.0));
        assert_eq!(shows(&mut tiling, beside(5.0)), [PROJECT], "the person did");
        plays(&mut tiling, beside(3.0));
        assert!(put_back(tiling.leave(PROJECT, entry(1), at(1))).is_empty(), "also under a later change of play");
    }

    #[test]
    fn what_a_moment_arranges_stays() {
        let mut tiling = Tiling::default();
        shows(&mut tiling, beside(1.0));
        plays(&mut tiling, beside(2.0));
        assert!(put_back(tiling.leave(PROJECT, entry(1), at(1))).is_empty(), "play was in no stretch");
    }

    #[test]
    fn a_loaded_layout_goes_back_unless_the_tiles_were_moved() {
        for is_moved in [false, true] {
            let mut tiling = Tiling::default();
            shows(&mut tiling, beside(1.0));
            tiling.enter(PROJECT, entry(1), at(1));
            tiling.load_toured(PROJECT, Arc::new(|| {}), at(1));
            assert!(shows(&mut tiling, beside(2.0)).is_empty(), "the layout's");
            assert!(shows(&mut tiling, beside(3.0)).is_empty(), "the layout's too, a frame later");
            let later = at(1) + TILES_WAIT_MAX;
            if is_moved {
                assert_eq!(shows_at(&mut tiling, beside(4.0), later), [PROJECT]);
            }
            let back = tiling.leave(PROJECT, entry(1), later);
            assert_eq!(matches!(back, Some(Back::Layout(_))), !is_moved);
        }
    }
}
