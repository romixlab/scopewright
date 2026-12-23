//! Which timeline of a session without a track shows its start page: one of them has the start card and the demo loop
//! (PLAT-56), the others their empty lanes and a line.
//!
//! The first to show takes it, the active one before the others. It keeps it while it shows, then hands it with the
//! loop, where that stood, to the next. The timelines meet in egui's memory, whichever window draws them.

use crate::TimelinePanel;
use crate::demo::{Loop, Scene, Session};
use crate::hints::{self, Card};
use crate::transport::{Ask, State};
use eventfull_timeline::active::{self, TimelineId};
use eventfull_view::ViewState;
use eventfull_view::series::ValueAxis;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::SessionId;
use sw_api_types::ww_si::Micros;
use sw_capture::TickSpan;
use sw_demo::LaneKind;
use ve_widget::context::Context;

/// The most start pages kept while no timeline shows them; the oldest goes first.
const PAGES_MAX: usize = 8;

/// A session's demo loop, which the timeline that shows the start page draws and the others' transport drives.
pub(crate) type Shared = Arc<Mutex<Loop>>;

/// A timeline and the session it last showed.
#[derive(Debug, Clone, Copy)]
struct Seat {
    timeline: TimelineId,
    session: SessionId,
    viewport: egui::ViewportId,
    /// The pass of its viewport that drew it last, and the first one that drew it over this session.
    pass: u64,
    since: u64,
}

/// The start page of a session without a track.
struct Page {
    session: SessionId,
    /// The timeline that shows it.
    host: TimelineId,
    demo: Shared,
}

impl Page {
    /// What `timeline` shows of the page, which it takes over if it `takes` it.
    fn part_of(&mut self, timeline: TimelineId, takes: bool) -> Turn {
        if takes {
            self.host = timeline;
        }
        let demo = Arc::clone(&self.demo);
        if self.host == timeline {
            Turn::Hosts(demo)
        } else {
            Turn::Waits(Some(demo))
        }
    }
}

/// The start pages of an egui context, and the timelines that may show them.
#[derive(Default)]
struct Pages {
    seats: Vec<Seat>,
    pages: Vec<Page>,
}

/// What a timeline shows of its session's start page.
#[derive(Default)]
enum Turn {
    /// Nothing: the session holds a track.
    #[default]
    None,
    /// The page: the card, and the loop while it plays.
    Hosts(Shared),
    /// A line, another timeline shows the page; none for the frame before one does.
    Waits(Option<Shared>),
}

impl Pages {
    /// What `me` shows, whose session is `empty` or not, `active` its window's active timeline.
    fn turn(&mut self, me: Seat, empty: bool, active: Option<TimelineId>) -> Turn {
        let since = self.sit(me);
        if !empty {
            self.pages.retain(|page| page.session != me.session);
            return Turn::None;
        }
        // an active one drawn after this one says which session it shows by the next pass
        let first = active.is_none_or(|active| active == me.timeline || (!self.shows(active, me.session) && since < me.pass));
        let hosted = |page: &Page| self.shows(page.host, me.session);
        let vacant = !self.pages.iter().find(|page| page.session == me.session).is_some_and(hosted);
        match self.pages.iter_mut().find(|page| page.session == me.session) {
            Some(page) => page.part_of(me.timeline, first && vacant),
            None if first => Turn::Hosts(self.open(me)),
            None => Turn::Waits(None),
        }
    }

    /// Notes that `me` is drawn; the first pass that drew it over this session.
    fn sit(&mut self, me: Seat) -> u64 {
        let before = self.seats.iter().position(|seat| seat.timeline == me.timeline).map(|at| self.seats.remove(at));
        let since = before.filter(|seat| seat.session == me.session).map_or(me.pass, |seat| seat.since);
        self.seats.push(Seat { since, ..me });
        since
    }

    /// Whether `timeline` shows `session`.
    fn shows(&self, timeline: TimelineId, session: SessionId) -> bool {
        self.seats.iter().any(|seat| seat.timeline == timeline && seat.session == session)
    }

    /// The loop of a page `me` shows from now on.
    fn open(&mut self, me: Seat) -> Shared {
        // one that moves to another empty session takes its loop along
        if let Some(page) = self.pages.iter_mut().find(|page| page.host == me.timeline) {
            page.session = me.session;
            return Arc::clone(&page.demo);
        }
        if self.pages.len() >= PAGES_MAX {
            self.pages.remove(0);
        }
        let demo = Shared::default();
        self.pages.push(Page { session: me.session, host: me.timeline, demo: Arc::clone(&demo) });
        demo
    }
}

/// The start pages of `ctx`.
fn pages(ctx: &egui::Context) -> Arc<Mutex<Pages>> {
    let id = egui::Id::new("sw_timeline_ui::start_pages");
    ctx.data_mut(|data| Arc::clone(data.get_temp_mut_or_default::<Arc<Mutex<Pages>>>(id)))
}

/// The loop of session `id`'s start page in the timelines of `ctx`, whichever draws it.
pub(crate) fn loop_over(ctx: &egui::Context, id: SessionId) -> Option<Shared> {
    let pages = pages(ctx);
    let pages = pages.lock().unwrap_or_else(PoisonError::into_inner);
    pages.pages.iter().find(|page| page.session == id).map(|page| Arc::clone(&page.demo))
}

/// What the timeline of `session` shows of its start page in the pass `ctx` draws.
fn turn(ctx: &egui::Context, session: &Session) -> Turn {
    let active = active::active(ctx);
    let (viewport, pass) = (ctx.viewport_id(), ctx.cumulative_pass_nr());
    let open: Vec<_> = ctx.input(|i| i.raw.viewports.keys().copied().collect());
    let passes: Vec<_> = open.into_iter().map(|viewport| (viewport, ctx.cumulative_pass_nr_for(viewport))).collect();
    let pages = pages(ctx);
    let mut pages = pages.lock().unwrap_or_else(PoisonError::into_inner);
    // one closed or hidden misses its window's last pass; a window idle since counts none
    pages
        .seats
        .retain(|seat| passes.iter().any(|(viewport, pass)| *viewport == seat.viewport && seat.pass + 1 >= *pass));
    let me = Seat {
        timeline: session.timeline,
        session: session.id,
        viewport,
        pass,
        since: pass,
    };
    pages.turn(me, session.empty, active)
}

/// The loop, a panic while it was drawn or not: each frame builds on what it finds.
pub(crate) fn locked(demo: &Shared) -> MutexGuard<'_, Loop> {
    demo.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A panel's part in its session's start page.
#[derive(Default)]
pub(crate) struct StartPage {
    turn: Turn,
    /// The demo's scene while this panel draws the loop.
    scene: Scene,
}

impl StartPage {
    /// Takes its turn over `session` in `ui`, `id` the panel's widget, and plays a frame of the demo loop if it shows
    /// the page; whether the loop drew, so the panel draws the session only when it did not. `pointer` is the
    /// session's view, which maps the pointer to the session's time for a file dropped on the lanes. The loop takes
    /// `ask`, a click on the bottom bar's transport, while it plays, here or in another timeline.
    pub(crate) fn frame(
        &mut self,
        ui: &mut egui::Ui,
        (cx, id): (&Context, egui::Id),
        (session, ask): (&Session, &mut Option<Ask>),
        pointer: &ViewState,
    ) -> bool {
        self.turn = turn(ui.ctx(), session);
        if !matches!(self.turn, Turn::Hosts(_)) {
            self.scene = Scene::default();
        }
        match &self.turn {
            Turn::None => {
                crate::demo::says_over(ui.ctx(), session.id, false);
                false
            }
            Turn::Hosts(demo) => locked(demo).frame(ui, (cx, id), (session, ask), (&mut self.scene, pointer)),
            Turn::Waits(Some(demo)) => {
                locked(demo).take(ui.ctx(), ask);
                false
            }
            Turn::Waits(None) => {
                ui.ctx().request_repaint();
                false
            }
        }
    }

    /// The loop, while this panel shows the page.
    fn hosted(&self) -> Option<MutexGuard<'_, Loop>> {
        match &self.turn {
            Turn::Hosts(demo) => Some(locked(demo)),
            Turn::None | Turn::Waits(_) => None,
        }
    }

    /// The session's loop, in this panel or another.
    fn any(&self) -> Option<MutexGuard<'_, Loop>> {
        match &self.turn {
            Turn::Hosts(demo) | Turn::Waits(Some(demo)) => Some(locked(demo)),
            Turn::None | Turn::Waits(None) => None,
        }
    }

    /// Whether the loop plays in this panel, at rest or paused included.
    pub(crate) fn plays(&self) -> bool {
        self.hosted().is_some_and(|demo| demo.plays())
    }

    /// Where the transport of the session's loop stands, for the bottom bar; none while it does not play.
    pub(crate) fn transport(&self) -> Option<State> {
        self.any()?.transport()
    }

    /// What stands over the lanes of a session without a track.
    pub(crate) fn card(&self) -> Option<Card> {
        match &self.turn {
            Turn::None => None,
            Turn::Hosts(_) => Some(Card::Start(if self.plays() { hints::DEMO_TITLE } else { hints::EMPTY_TITLE })),
            Turn::Waits(_) => Some(Card::Elsewhere),
        }
    }

    /// Why the loop stopped by itself, when it failed in this panel.
    pub(crate) fn failed(&self) -> Option<String> {
        self.hosted()?.failed().map(str::to_owned)
    }

    /// Whether the scene drawn shows what its store holds, its reads done; none while no scene is drawn.
    pub(crate) fn settled(&self) -> Option<bool> {
        self.scene.settled()
    }
}

/// The demo loop, in the timeline that plays it.
impl TimelinePanel {
    /// Time into the start page's demo loop while it plays here (PLAT-56); none once it stopped or before it began.
    pub fn demo_at(&self) -> Option<Micros<u32>> {
        self.start.hosted()?.at()
    }

    /// The span the demo loop's view shows, on its scene's clock (PLAT-57); none while no scene shows.
    pub fn demo_visible(&self) -> Option<TickSpan> {
        self.start.scene.visible()
    }

    /// The value axis each of the demo loop's lanes of `kind` was last drawn on, and how many marks the lane draws
    /// where that axis widened (PLAT-63); empty while no scene shows such a lane.
    pub fn demo_axes(&self, kind: LaneKind) -> Vec<(ValueAxis, usize)> {
        let lanes = self.start.scene.series_lanes(kind);
        lanes.filter_map(|lane| Some((lane.axis?, lane.widenings.len()))).collect()
    }

    /// Where the demo loop's newest time stands across the view, a share of its width from the left (PLAT-56); none
    /// while no scene shows.
    pub fn demo_place(&self) -> Option<f64> {
        self.start.hosted()?.place(&self.start.scene)
    }
}
