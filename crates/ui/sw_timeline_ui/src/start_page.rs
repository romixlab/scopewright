//! Which timeline of a session without a track shows its start page: one of them has the start card and the demo loop
//! (PLAT-56), the others their empty lanes and a line.
//!
//! The first to show takes it, the active one before the others. It keeps it while it shows, then hands it with the
//! loop, where that stood, to the next. The timelines of all windows share the pages. No window waits for the frame of
//! another: the one that shows the page keeps the loop to itself and tells the others where it stands ([Told]).

use crate::TimelinePanel;
use crate::demo::{Loop, Scene, Session};
use crate::hints::{self, Card};
use crate::start_script::{Part, ScriptPage};
use crate::transport::{self, Ask, State};
use eventfull_timeline::active::{self, TimelineId};
use eventfull_view::ViewState;
use eventfull_view::series::ValueAxis;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_across::{Across, Viewers, WindowId};
use sw_api_types::SessionId;
use sw_api_types::ww_si::{Micros, Millis};
use sw_capture::{Captures, TickSpan};
use sw_demo::{LaneKind, XyPair};
use ve_widget::Widget;

/// A timeline for the stage of a start page: it shows no start page of its own while its session holds no track.
pub(crate) fn on_stage() -> Box<dyn Widget> {
    let mut panel = TimelinePanel::default();
    panel.start.is_off = true;
    Box::new(panel)
}

/// How often a timeline that shows no page looks whether the one that does is still there.
const HOST_CHECK: Millis<u64> = Millis::new(500);

/// The most start pages kept while no timeline shows them; the oldest goes first.
const PAGES_MAX: usize = 8;

/// A session's demo loop, which the timeline that shows the start page draws and the others' transport drives.
#[derive(Default)]
pub(crate) struct Shared {
    /// Held by the timeline that shows the page, while it draws.
    demo: Mutex<Loop>,
    told: Mutex<Told>,
}

/// Where a loop stood after its last frame, and what the other timelines ask of it.
#[derive(Default)]
struct Told {
    /// Its transport; `None` while it does not play.
    state: Option<State>,
    /// The two series its scene draws against each other.
    xy: Option<Pair>,
    /// A click on the bottom bar's transport beside another timeline.
    ask: Option<Ask>,
    /// The windows that show any of it.
    viewers: Viewers,
}

/// Two series a scene draws against each other, and the store that holds them.
#[derive(Clone)]
pub(crate) struct Pair {
    /// The director's count of scenes when this one began.
    pub(crate) begun: u64,
    pub(crate) pair: XyPair,
    pub(crate) captures: Captures,
}

impl Shared {
    /// Draws a frame of the loop, as [Loop::frame], and tells the other windows where it stands then.
    fn frame(
        &self,
        ui: &mut egui::Ui,
        id: egui::Id,
        (session, ask): (&Session, &mut Option<Ask>),
        (scene, pointer): (&mut Scene, &ViewState),
    ) -> bool {
        let mut asked = locked(&self.told).ask.take();
        let mut demo = locked(&self.demo);
        if asked.is_some() {
            demo.take(ui.ctx(), &mut asked);
        }
        let drew = demo.frame(ui, id, (session, ask), (scene, pointer));
        let (state, xy) = (demo.transport(), pair_of(&demo));
        drop(demo);
        let mut told = locked(&self.told);
        let same = told.state == state && told.xy.as_ref().map(|xy| (xy.begun, xy.pair)) == xy.as_ref().map(|xy| (xy.begun, xy.pair));
        (told.state, told.xy) = (state, xy);
        let viewers = told.viewers.clone();
        drop(told);
        if !same {
            Across::of(ui.ctx()).wake(&viewers, Some(WindowId::of(ui.ctx())));
        }
        drew
    }

    /// Puts the loop to rest, as a script is the start page, and tells the other windows where that one's transport stands.
    fn rest(&self, ctx: &egui::Context, state: Option<State>) {
        locked(&self.demo).end();
        let mut told = locked(&self.told);
        let same = told.state == state && told.xy.is_none();
        (told.state, told.xy) = (state, None);
        let viewers = told.viewers.clone();
        drop(told);
        if !same {
            Across::of(ctx).wake(&viewers, Some(WindowId::of(ctx)));
        }
    }

    /// Leaves `ask`, a click on the transport beside another timeline, for the loop while it plays. `host` is the window
    /// that draws it.
    fn leave(&self, ctx: &egui::Context, host: Option<WindowId>, ask: &mut Option<Ask>) {
        let mut told = locked(&self.told);
        told.viewers.show(ctx);
        if told.state.is_none() || ask.is_none() {
            return;
        }
        told.ask = ask.take();
        drop(told);
        if let Some(host) = host {
            Across::of(ctx).wake_window(host);
        }
    }

    /// The two series its scene draws against each other, for a view in the window of `ctx`.
    pub(crate) fn pair(&self, ctx: &egui::Context) -> Option<Pair> {
        let mut told = locked(&self.told);
        told.viewers.show(ctx);
        told.xy.clone()
    }
}

/// The two series the scene of `demo` draws against each other.
fn pair_of(demo: &Loop) -> Option<Pair> {
    let director = demo.director()?;
    Some(Pair {
        begun: director.begun(),
        pair: director.xy()?,
        captures: director.captures()?.clone(),
    })
}

/// A timeline and the session it last showed.
#[derive(Debug, Clone, Copy)]
struct Seat {
    timeline: TimelineId,
    session: SessionId,
    window: WindowId,
    /// The pass of its window that drew it last, and the first one that drew it over this session.
    pass: u64,
    since: u64,
}

/// The start page of a session without a track.
struct Page {
    session: SessionId,
    /// The timeline that shows it.
    host: TimelineId,
    demo: Arc<Shared>,
}

impl Page {
    /// What `timeline` shows of the page, which it takes over if it `takes` it.
    fn part_of(&mut self, (timeline, host): (TimelineId, Option<WindowId>), takes: bool) -> Turn {
        if takes {
            self.host = timeline;
        }
        let demo = Arc::clone(&self.demo);
        if self.host == timeline {
            Turn::Hosts(demo)
        } else {
            Turn::Waits(Some((demo, host)))
        }
    }
}

/// The start pages of the app, and the timelines that may show them.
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
    Hosts(Arc<Shared>),
    /// A line, another timeline shows the page; none for the frame before one does.
    /// With it, the window that shows the page.
    Waits(Option<(Arc<Shared>, Option<WindowId>)>),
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
        let host = self.pages.iter().find(|page| page.session == me.session).map(|page| page.host);
        let window = host.and_then(|host| self.seats.iter().find(|seat| seat.timeline == host)).map(|seat| seat.window);
        match self.pages.iter_mut().find(|page| page.session == me.session) {
            Some(page) => page.part_of((me.timeline, window), first && vacant),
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
    fn open(&mut self, me: Seat) -> Arc<Shared> {
        // one that moves to another empty session takes its loop along
        if let Some(page) = self.pages.iter_mut().find(|page| page.host == me.timeline) {
            page.session = me.session;
            return Arc::clone(&page.demo);
        }
        if self.pages.len() >= PAGES_MAX {
            self.pages.remove(0);
        }
        let demo = Arc::<Shared>::default();
        self.pages.push(Page { session: me.session, host: me.timeline, demo: Arc::clone(&demo) });
        demo
    }
}

/// The loop of session `id`'s start page, whichever timeline draws it.
pub(crate) fn loop_over(ctx: &egui::Context, id: SessionId) -> Option<Arc<Shared>> {
    Across::of(ctx).with(|pages: &mut Pages| {
        let page = pages.pages.iter().find(|page| page.session == id);
        page.map(|page| Arc::clone(&page.demo))
    })
}

/// What the timeline of `session` shows of its start page in the pass `ctx` draws.
fn turn(ctx: &egui::Context, session: &Session) -> Turn {
    let active = active::active(ctx);
    let (across, pass) = (Across::of(ctx), ctx.cumulative_pass_nr());
    let windows: Vec<_> = across.with(|pages: &mut Pages| pages.seats.iter().map(|seat| seat.window).collect());
    let passes = across.passes(ctx, &windows);
    let me = Seat {
        timeline: session.timeline,
        session: session.id,
        window: WindowId::of(ctx),
        pass,
        since: pass,
    };
    across.with(|pages: &mut Pages| {
        // one closed or hidden misses its window's last pass; a window idle since counts none. One that sat down since
        // the passes were counted stays.
        pages.seats.retain(|seat| {
            let at = passes.iter().find(|(window, _)| *window == seat.window);
            at.map_or(!windows.contains(&seat.window), |(_, pass)| seat.pass + 1 >= *pass)
        });
        pages.turn(me, session.empty, active)
    })
}

/// What `part` holds, a panic while it was drawn or not: each frame builds on what it finds.
fn locked<T>(part: &Mutex<T>) -> MutexGuard<'_, T> {
    part.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A panel's part in its session's start page.
#[derive(Default)]
pub(crate) struct StartPage {
    turn: Turn,
    /// The demo's scene while this panel draws the loop.
    scene: Scene,
    /// The page as a script while this panel draws it (SCR-13).
    script: ScriptPage,
    /// The panel shows none: it is part of one itself.
    is_off: bool,
}

impl StartPage {
    /// Whether the panel is part of a start page itself.
    pub(crate) const fn is_off(&self) -> bool {
        self.is_off
    }

    /// The panel moved to another window: the scene, drawn with the last window's GPU, is built again where the loop
    /// stands.
    pub(crate) fn moved(&mut self) {
        self.scene = Scene::default();
        self.script.end();
    }

    /// Takes its turn over `session` in `ui`, `id` the panel's widget, and plays a frame of the demo loop if it shows
    /// the page; whether the loop drew, so the panel draws the session only when it did not. `pointer` is the
    /// session's view, which maps the pointer to the session's time for a file dropped on the lanes. The loop takes
    /// `ask`, a click on the bottom bar's transport, while it plays, here or in another timeline.
    pub(crate) fn frame(
        &mut self,
        ui: &mut egui::Ui,
        id: egui::Id,
        (session, ask): (&Session, &mut Option<Ask>),
        pointer: &ViewState,
    ) -> bool {
        if self.is_off {
            return false;
        }
        self.turn = turn(ui.ctx(), session);
        if !matches!(self.turn, Turn::Hosts(_)) {
            self.scene = Scene::default();
            self.script.end();
        }
        match &self.turn {
            Turn::None => {
                crate::demo_leave::says_over(ui.ctx(), session.id, false);
                false
            }
            Turn::Hosts(demo) => {
                let demo = Arc::clone(demo);
                let part = self.script_frame(ui, session, (&demo, &mut *ask));
                if part == Part::None {
                    return demo.frame(ui, id, (session, ask), (&mut self.scene, pointer));
                }
                self.scene = Scene::default();
                demo.rest(ui.ctx(), self.script.transport());
                crate::demo_leave::says_over(ui.ctx(), session.id, self.script.plays_shipped());
                part == Part::Drew
            }
            Turn::Waits(Some((demo, host))) => {
                demo.leave(ui.ctx(), *host, ask);
                // the timeline that shows the page may be gone from another window, which does not say so
                ui.ctx().request_repaint_after(HOST_CHECK.into());
                false
            }
            Turn::Waits(None) => {
                ui.ctx().request_repaint();
                false
            }
        }
    }

    /// Plays a frame of the page as a script, which also takes what another timeline left for it in `demo`.
    fn script_frame(&mut self, ui: &mut egui::Ui, session: &Session, (demo, ask): (&Shared, &mut Option<Ask>)) -> Part {
        let mut left = self.script.transport().and_then(|_| locked(&demo.told).ask.take());
        let ask = if left.is_some() { &mut left } else { ask };
        self.script.frame(ui, session, ask)
    }

    /// The loop, while this panel shows the page.
    fn hosted(&self) -> Option<MutexGuard<'_, Loop>> {
        match &self.turn {
            Turn::Hosts(demo) => Some(locked(&demo.demo)),
            Turn::None | Turn::Waits(_) => None,
        }
    }

    /// Whether the loop plays in this panel, at rest or paused included.
    pub(crate) fn plays(&self) -> bool {
        self.hosted().is_some_and(|demo| demo.plays())
    }

    /// Where the transport of the session's loop stands, for the bottom bar; none while it does not play.
    pub(crate) fn transport(&self) -> Option<State> {
        if let Some(script) = self.script.transport() {
            return Some(script);
        }
        match &self.turn {
            Turn::Hosts(demo) | Turn::Waits(Some((demo, _))) => locked(&demo.told).state.clone(),
            Turn::None | Turn::Waits(None) => None,
        }
    }

    /// Tells the bottom bar where the transport of the timeline `key` stands: the page's while one plays, else `own`. A
    /// timeline that is part of a page tells nothing, as the page has its own controls.
    pub(crate) fn publish(&self, ctx: &egui::Context, key: TimelineId, own: impl FnOnce() -> State) {
        if !self.is_off {
            transport::publish(ctx, key, self.transport().unwrap_or_else(own));
        }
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

    /// Whether the start page that is a script is paused (SCR-13); none while none plays here.
    pub fn page_paused(&self) -> Option<bool> {
        Some(self.start.script.transport()?.playing.is_none())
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
