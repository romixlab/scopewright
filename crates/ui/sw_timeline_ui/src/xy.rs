//! The XY view (TL-262): two series channels on one clock, of one run or two (TL-307), drawn against each other, the
//! first across and the second up, on eventfull's `XyView`. It draws the runs of the two lanes that the timeline's
//! selection covers, and those it was opened on until something is selected. It shares the cursor, the skim and the selection with the timeline through the view
//! context (module `linked`): a click on the path puts the cursor at that sample's time, and the timeline's cursor
//! shows on the path as a dot. Its Phosphor switch draws the path as a CRT's light instead of lines, in the colour of
//! the tube chosen beside it, over a grid. The look (module `xy_look`) is saved with the view, and commands change it.
//! While the run records, each frame reads and draws only the samples the path grew by.

use crate::linked::{self, Follow};
use crate::xy_look::Look;
use eventfull_gpu::GpuLanes;
use eventfull_time::{Clock, ClockKey};
use eventfull_timeline::phosphor::BeamProvider;
use eventfull_timeline::xy::{XyCost, XyFrame, XyLayer, XyResponse, XyView};
use eventfull_view::xy::{XyChannel, XyError, XyPath, XyRead, XyRuns, XyTracks};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_api_types::{WidgetRefOwned, WidgetSourceOwned};
use sw_api_types::ww_si::units::Sample;
use sw_api_types::ww_si::{Count, Millis};
use sw_api_types::{RunId, SeriesChannel, TrackId, TrackPair};
use sw_capture::eventfull_store::{Described, HeldRun, StoreError};
use sw_capture::{Captures, Tick, TickSpan, Ticks};
use sw_commands::{Commands, XyViewLink, XyWanted};
use sw_jobs::xy::XY_VIEW;
use sw_panels::{Home, WidgetKind};
use ve_theme::{Tip, Tone};
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Owner, Widget};
use ww_api::prelude::MaxLen;

/// What the XY view is called before it reads its pair.
pub(crate) const TITLE: &str = "XY view";
/// What a view without a pair says: why, and what to do.
const NO_PAIR: &str = "This XY view names no pair of series: it was opened without one, or saved by an earlier version, \
                       which named the pair in a form no longer read. Remove it and open a new one from a series lane's \
                       menu, Analyse ▸ XY with.";
/// How often the view of a run that records draws, and so reads on, while nothing else draws a frame.
const LIVE_REPAINT: Millis<u64> = Millis::new(100);
/// How long after a failed read the path of a run that records is read from its start again.
const RETRY_AFTER: Millis<u64> = Millis::new(1_000);
/// The most samples of the channel across the view reads: a path keeps about 20 bytes a sample.
pub const SAMPLES_MAX: Count<Sample, u64> = Count::new(8_000_000);

inventory::submit!(WidgetKind {
    kind: XY_VIEW,
    about: "Two series on one clock drawn against each other, linked to the timeline's cursor and selection",
    traits: &[],
    spawn: |source| Box::new(XyWidget { bound: PairBound::of(source), ..XyWidget::default() }),
});

/// The pair an XY view is bound to, as a layout saves it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct PairBound {
    x: Side,
    y: Side,
}

/// One side of a pair, as a layout saves it: its run, its track and its channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Side {
    record: [u8; 16],
    nonce: u64,
    track: u64,
    channel: u16,
}

impl Side {
    /// The channel.
    const fn channel(self) -> SeriesChannel {
        SeriesChannel {
            run: RunId { record: self.record, nonce: self.nonce },
            track: TrackId(self.track),
            channel: self.channel,
        }
    }
}

impl From<SeriesChannel> for Side {
    fn from(c: SeriesChannel) -> Self {
        Self {
            record: c.run.record,
            nonce: c.run.nonce,
            track: c.track.0,
            channel: c.channel,
        }
    }
}

impl PairBound {
    /// The pair `source` names; `None` for a track, a device or no source.
    fn of(source: Option<&WidgetSourceOwned>) -> Option<Self> {
        match source? {
            WidgetSourceOwned::Pair(pair) => Some(Self::from(*pair)),
            WidgetSourceOwned::Track(_) | WidgetSourceOwned::Device(_) | WidgetSourceOwned::Unknown(_) => None,
        }
    }

    /// The pair.
    const fn pair(self) -> TrackPair {
        TrackPair { x: self.x.channel(), y: self.y.channel() }
    }
}

impl From<TrackPair> for PairBound {
    fn from(pair: TrackPair) -> Self {
        Self { x: pair.x.into(), y: pair.y.into() }
    }
}

/// Why the path of a pair could not be read.
#[derive(Debug)]
pub enum XyFailure {
    /// The store failed, a channel is no series of real numbers, or the two count different clocks.
    Read(XyError),
    /// The channel across holds more samples than [SAMPLES_MAX].
    Long(Count<Sample, u64>),
}

impl core::fmt::Display for XyFailure {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Read(e) => e.fmt(f),
            Self::Long(samples) => write!(
                f,
                "the series holds {} samples, more than the {} the XY view reads",
                samples.get(),
                SAMPLES_MAX.get()
            ),
        }
    }
}

impl core::error::Error for XyFailure {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Read(e) => Some(e),
            Self::Long(_) => None,
        }
    }
}

impl From<XyError> for XyFailure {
    fn from(e: XyError) -> Self {
        Self::Read(e)
    }
}

impl From<StoreError> for XyFailure {
    fn from(e: StoreError) -> Self {
        Self::Read(XyError::Store(e))
    }
}

/// A pair's path read on while its run is written: each read takes only the samples past those read before (eventfull's
/// TL-271), so a live path costs what it grew by.
pub(crate) struct PairRead {
    pair: TrackPair,
    /// The run of the channel across.
    held: HeldRun,
    /// The run of the one up, when it is another.
    up: Option<HeldRun>,
    read: XyRead,
    placed: Option<Placed>,
}

/// Where the ticks of a pair on a file's clock stand on the session's.
struct Placed {
    /// The file's clock.
    clock: ClockKey,
    /// The ticks to add to each.
    shift: Ticks,
    /// The path on the file's clock, which the read goes on in.
    path: XyPath,
}

impl PairRead {
    /// Reads the path of `pair` in the store of `captures` from its start, its ticks on the session's clock, with its
    /// name: the channel across "against" the one up. A run that no longer `grows` is read to its end.
    ///
    /// # Errors
    ///
    /// [XyFailure] when the store fails, a channel is no series of real numbers, the two count different clocks or a
    /// clock the session cannot place, or the channel across holds more than [SAMPLES_MAX] samples.
    pub(crate) fn begin(captures: &Captures, pair: TrackPair, grows: bool) -> Result<(Self, XyLayer), XyFailure> {
        let store = captures.store();
        let described = store.described(pair.x.run)?;
        let def = described.track_by_id(pair.x.track).ok_or(XyError::NotSeries(pair.x.track))?;
        let counts = described.clocks.get(&def.clock.get()).map(Clock::key);
        let other = XyError::OtherClock { track: pair.x.track, clock: counts };
        let (Some(clock), Some(shift)) = (counts, linked::shift_of(captures, counts)?) else {
            return Err(other.into());
        };
        let channel = |c: SeriesChannel| XyChannel { track: c.track, channel: c.channel };
        let tracks = XyTracks { x: channel(pair.x), y: channel(pair.y), heading: None };
        let mut read = Self {
            pair,
            held: store.read_run(pair.x.run)?,
            up: if pair.y.run == pair.x.run {
                None
            } else {
                Some(store.read_run(pair.y.run)?)
            },
            read: XyRead::new(tracks, clock),
            placed: (shift.0 != 0).then(|| Placed { clock, shift, path: XyPath::new(false) }),
        };
        let mut path = XyPath::new(false);
        read.take(&mut path, grows)?;
        let name = format!("{} against {}", label_of(&described, pair.x), label_of(&*store.described(pair.y.run)?, pair.y));
        Ok((read, XyLayer { name, path: Arc::new(path) }))
    }

    /// Adds to `path` the points the pair's runs of `captures` got since the last read; the rest too once it no longer
    /// `grows`.
    ///
    /// # Errors
    ///
    /// As [Self::begin]; the path is then read from its start again.
    pub(crate) fn read_on(&mut self, captures: &Captures, path: &mut XyPath, grows: bool) -> Result<(), XyFailure> {
        for held in core::iter::once(&mut self.held).chain(&mut self.up) {
            if let Some(e) = captures.store().refresh_held(held).failed {
                return Err(e.into());
            }
        }
        self.take(path, grows)
    }

    /// Whether the session's clock stands elsewhere on the pair's clock than when the read began, such as a file's
    /// recording moved in time: the path is then read from its start again.
    fn moved(&self, captures: &Captures) -> bool {
        self.placed
            .as_ref()
            .is_some_and(|placed| captures.placement().shift(placed.clock) != Some(placed.shift))
    }

    /// Adds the points `held` has past those read to `path`.
    fn take(&mut self, path: &mut XyPath, grows: bool) -> Result<(), XyFailure> {
        let (timeline, _) = self.held.chain_of(self.pair.x.track).series_timeline(self.pair.x.track)?;
        let samples = timeline.stretches().iter().map(|s| s.end_item.get().saturating_sub(s.first_item.get())).sum();
        if samples > SAMPLES_MAX.get() {
            return Err(XyFailure::Long(Count::new(samples)));
        }
        let from = self.placed.as_ref().map_or(0, |placed| placed.path.len());
        let into = self.placed.as_mut().map_or(&mut *path, |placed| &mut placed.path);
        let y = self.up.as_ref().unwrap_or(&self.held);
        self.read.read_on(XyRuns { x: &self.held, y, heading: &self.held }, into)?;
        if !grows {
            self.read.settle(into)?;
        }
        match &self.placed {
            Some(placed) => Ok(placed.add_from(from, path)?),
            None => Ok(()),
        }
    }
}

impl Placed {
    /// Adds its points from `from` on to `path`, on the session's clock, cut where it is cut.
    fn add_from(&self, from: usize, path: &mut XyPath) -> Result<(), XyError> {
        for (i, &tick) in self.path.ticks().iter().enumerate().skip(from) {
            if self.path.pieces().binary_search(&i).is_ok() {
                path.cut();
            }
            let (Some([x, y]), Some(tick)) = (self.path.point(i), Tick(tick).checked_add(self.shift)) else {
                continue;
            };
            path.push(tick, x, y, None)?;
        }
        Ok(())
    }
}

/// The label of channel `c` in `described` ([sw_jobs::xy::channel_label]).
fn label_of(described: &Described, c: SeriesChannel) -> String {
    sw_jobs::xy::channel_label(described, c).unwrap_or_else(|| format!("track {:016x}", c.track.0))
}

/// The XY view widget: the pair it is bound to, in the runs the selection covers, drawn against each other.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct XyWidget {
    /// Settings: the pair, as the layout saves it; `None` too for one saved in a form no longer read.
    #[serde(deserialize_with = "sw_layouts::readable")]
    bound: Option<PairBound>,
    /// Settings: how it draws the path, as chosen on the view or by a command; `None` before it first draws, for
    /// [Look::DEMO] in the demo project and lines in any other.
    look: Option<Look>,
    /// Transient: the session, taken from the context in [Widget::init].
    #[serde(skip)]
    commands: Option<Commands>,
    /// Transient: the window it is in.
    #[serde(skip)]
    home: Home,
    /// Transient: the view, opened again when its project's store changes.
    #[serde(skip)]
    shown: Option<Shown>,
    /// Transient: the project it reads, whichever is in front.
    #[serde(skip)]
    follow: Follow,
    /// Transient: the span of the last selection it looked at.
    #[serde(skip)]
    looked: Option<TickSpan>,
    /// Transient: the pair in the runs the last selection covered; `None` before the first, for the runs it is bound to.
    #[serde(skip)]
    selected: Option<TrackPair>,
    /// Transient: where the commands leave what they want of its look.
    #[serde(skip)]
    link: Option<Arc<XyViewLink>>,
    /// Transient: the picture window its menu opened (TL-61).
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pictures: crate::pictures::Pictures,
}

/// A view of its pair.
struct Shown {
    view: XyView,
    /// What draws the phosphor's light; `None` where the window draws without wgpu.
    lanes: Option<GpuLanes>,
    /// The path's read, while its run records.
    reading: Option<PairRead>,
    /// When it last read the path from its start, or failed to read it, in egui's seconds; `None` before the first read.
    begun_at: Option<f64>,
    /// Why the last read failed, until one goes through.
    failed: Option<XyFailure>,
    /// What the view did in the last frame.
    response: Option<XyResponse>,
}

impl XyWidget {
    /// An XY view of `pair`.
    pub fn on(pair: TrackPair) -> Self {
        Self { bound: Some(PairBound::from(pair)), ..Self::default() }
    }

    /// The path it draws, once read.
    pub fn path(&self) -> Option<&XyLayer> {
        self.shown.as_ref()?.view.path()
    }

    /// Where sample `i` of the path was drawn in the last frame.
    pub fn screen_of(&self, i: usize) -> Option<egui::Pos2> {
        let shown = self.shown.as_ref()?;
        let rect = shown.response.as_ref()?.response.rect;
        let frame = XyFrame { rect, transform: shown.view.transform()? };
        Some(frame.to_screen(shown.view.path()?.path.point(i)?))
    }

    /// Takes the pair in the runs that draw its lanes over the span selected, when that is a new one; what it showed of
    /// others goes. A selection of other lanes, or where a lane of the pair shows nothing, and a cleared one leave it as
    /// it is.
    fn look_at_selection(&mut self, ctx: &egui::Context, captures: &Captures, bound: TrackPair) {
        let shared = linked::view_context(ctx, captures.clock().key()).get().1;
        let ours = |tracks: &[TrackId]| tracks.contains(&bound.x.track) || tracks.contains(&bound.y.track);
        let span = shared
            .selection
            .range()
            .filter(|span| !span.is_instant() && shared.selection.tracks().is_none_or(ours));
        if span.is_none() || self.looked == span {
            return;
        }
        self.looked = span;
        // a timeline that does not read fails the path's read too, which says so
        let found = span.and_then(|span| sw_jobs::xy::pair_over(captures, bound, span).ok().flatten());
        if let Some(pair) = found
            && pair != self.selected.unwrap_or(bound)
        {
            (self.selected, self.shown) = (Some(pair), None);
        }
    }

    /// Takes what the commands want of its look, before it draws and in a tab behind too, so that a save has it. A view
    /// that found no project waits: its first look depends on that.
    fn take_wanted(&mut self) {
        let (Some(commands), Some(bound)) = (&self.commands, self.bound) else {
            return;
        };
        let link = self.link.get_or_insert_with(|| commands.xy_view(bound.pair()));
        if self.follow.missing().is_some() {
            return;
        }
        let wanted = link.take();
        if wanted != XyWanted::default() {
            let look = self.look.unwrap_or_else(|| first_look(&self.follow, commands));
            self.look = Some(look.with(wanted));
        }
    }

    /// Offers to remove the view, which cannot show its pair.
    // spirit-level: allow(ui-destructive-unconfirmed) it closes a view that shows nothing; the recorded data stays
    fn remove_ui(&self, ui: &mut egui::Ui) {
        let remove = Tip::new("Remove")
            .text("Closes this view and takes it out of the layout. The recorded data stays.")
            .show(ui.button("Remove"));
        if remove.clicked()
            && let Ok(kind) = MaxLen::new(XY_VIEW.to_owned())
        {
            let source = self.bound.map(|bound| WidgetSourceOwned::Pair(bound.pair()));
            sw_panels::ask_to_close(ui.ctx(), self, WidgetRefOwned { kind, source, instance: 0 });
        }
    }

    /// Offers the picture of the view just drawn in its menu (TL-61), and shows the window that asks for it.
    #[cfg(not(target_arch = "wasm32"))]
    fn picture(&mut self, (ctx, cx): (&egui::Context, &Context), (commands, captures): (&Commands, &Captures)) {
        let drawn = self.shown.as_ref().and_then(|shown| Some((&shown.view, &shown.response.as_ref()?.response)));
        if let Some((view, response)) = drawn {
            let off = view.path().is_none().then_some("The view shows no path yet");
            let size = response.rect.size();
            if crate::pictures::menu(response, off)
                && let Some(path) = crate::pictures::Path::of(ctx, captures.clock(), (view, size))
            {
                let project = self.follow.owner(commands).map_or_else(|| commands.session_name(), |owner| owner.name);
                self.pictures.open(path.request(&project, size), Box::new(path));
            }
        }
        self.pictures.show(ctx, cx);
    }

    /// What drawing the path took in the last frame.
    pub fn cost(&self) -> Option<XyCost> {
        Some(self.shown.as_ref()?.view.cost())
    }

    /// Why the path could not be read, if it could not.
    pub fn error(&self) -> Option<String> {
        let failed = self.shown.as_ref().and_then(|shown| shown.failed.as_ref());
        self.follow.error_or(failed.map(ToString::to_string))
    }
}

impl Shown {
    /// Reads the path of `pair` when it never did; while its run records, each frame reads on what the path grew by. A
    /// live path that could not be read is read from its start again after [RETRY_AFTER].
    fn read(&mut self, ctx: &egui::Context, captures: &Captures, pair: TrackPair) {
        let now = sw_across::time(ctx);
        // Looked at before the read: runs that end between the two are read to their ends in the next frame.
        let live = recording(captures, pair.x.run) || recording(captures, pair.y.run);
        if live {
            ctx.request_repaint_after(Duration::from_millis(LIVE_REPAINT.get()));
        }
        if self.reading.as_ref().is_some_and(|reading| reading.moved(captures)) {
            (self.reading, self.begun_at) = (None, None);
        }
        let read = match (&mut self.reading, self.view.path_mut()) {
            (Some(reading), Some(path)) => reading.read_on(captures, path, live),
            _ => {
                let due = |at: f64| live && now - at >= Duration::from_millis(RETRY_AFTER.get()).as_secs_f64();
                if !self.begun_at.is_none_or(due) {
                    return;
                }
                PairRead::begin(captures, pair, live).map(|(reading, layer)| {
                    self.view.set_path(Some(layer));
                    self.reading = Some(reading);
                })
            }
        };
        self.failed = read.err();
        if self.failed.is_some() || !live {
            (self.reading, self.begun_at) = (None, Some(now));
        }
    }

    /// Draws the path as `look` says, and puts there what a person chose on the view.
    fn ui(&mut self, ui: &mut egui::Ui, look: &mut Look) {
        let theme = linked::lane_theme(ui);
        let rect = ui.available_rect_before_wrap();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let beams = self.lanes.as_mut().map(|lanes| lanes as &mut dyn BeamProvider);
        self.view.set_look((*look).into());
        let response = self.view.show(&mut child, rect, (&theme, beams), None);
        if let Some(chosen) = response.look_changed {
            *look = chosen.into();
        }
        self.response = Some(response);
        ui.advance_cursor_after_rect(rect);
    }
}

/// How a view that follows `follow` draws before anybody chose: the demo project's as its loop does.
fn first_look(follow: &Follow, commands: &Commands) -> Look {
    if follow.is_demo(commands) { Look::DEMO } else { Look::default() }
}

/// What draws lanes and a path's phosphor light with the GPU of `home`, the window of `ctx`; `None` where it draws without
/// wgpu.
pub(crate) fn gpu_lanes(ctx: &egui::Context, home: &Home) -> Option<GpuLanes> {
    home.render_state().and_then(|rs| GpuLanes::new(ctx, Some(&rs)).ok())
}

/// Whether `run` of the store of `captures` is still being written: a run that ended is read from its file.
fn recording(captures: &Captures, run: RunId) -> bool {
    captures.store().snapshot().is_ok_and(|snap| snap.runs.contains_key(&run))
}

/// Whether `widget` is an XY view of a pair of tracks.
pub fn is_xy(widget: &dyn Widget) -> bool {
    widget.typetag_name() == "XyWidget"
}

#[typetag::serde]
impl Widget for XyWidget {
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
        self.home = Home::of(cx);
        self.follow.init(&self.home);
        self.logic(cx);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
        if let Some(shown) = &mut self.shown {
            shown.lanes = gpu_lanes(ctx, &self.home);
        }
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> egui::WidgetText {
        match self.path() {
            Some(layer) => format!("XY: {}", layer.name).into(),
            None => TITLE.into(),
        }
    }

    /// Follows its project from the start and before every frame, also in a tab behind: its tile has its owner undrawn.
    fn logic(&mut self, _cx: &Context) {
        let mut same = Some(());
        self.follow.look(self.commands.as_ref(), self.bound.map(|bound| bound.pair().x.run), &mut same);
        if same.is_none() {
            (self.shown, self.looked, self.selected) = (None, None, None);
        }
        self.take_wanted();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        let Some(bound) = self.bound else {
            ve_theme::props::notice(ui, Tone::Crit, NO_PAIR);
            self.remove_ui(ui);
            return;
        };
        let Some(commands) = self.commands.clone() else {
            ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this XY view no command API.");
            return;
        };
        if let Some(missing) = self.follow.missing() {
            ve_theme::props::notice(ui, Tone::Crit, missing);
            self.remove_ui(ui);
            return;
        }
        let captures = self.follow.captures(&commands);
        self.look_at_selection(ui.ctx(), &captures, bound.pair());
        let pair = self.selected.unwrap_or_else(|| bound.pair());
        let clock = captures.clock().key();
        let shown = self.shown.get_or_insert_with(|| {
            let clock = captures.clock();
            Shown {
                view: XyView::new(&linked::view_context(ui.ctx(), clock.key()), clock),
                lanes: gpu_lanes(ui.ctx(), &self.home),
                reading: None,
                begun_at: None,
                failed: None,
                response: None,
            }
        });
        shown.read(ui.ctx(), &captures, pair);
        if let Some(failed) = &shown.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The path could not be read: {failed}"));
            self.remove_ui(ui);
        }
        if let Some(shown) = &mut self.shown {
            shown.ui(ui, self.look.get_or_insert_with(|| first_look(&self.follow, &commands)));
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.picture((ui.ctx(), cx), (&commands, &captures));
        linked::drew(ui.ctx(), clock);
    }

    fn owner(&self) -> Option<Owner> {
        self.follow.owner(self.commands.as_ref()?)
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            led: self.error().map(|error| (Status::Crit, error)),
            about: "Two series on one clock drawn against each other, a point per sample, of the runs the timeline's selection covers. A click on the path puts the cursor at that sample's time; the timeline's cursor shows on the path. Phosphor draws it as a CRT would: bright where it is slow or crosses itself. The menus beside it choose the tube whose colour it glows in, the screen it is drawn on and the grid under it. A right-click offers a picture of the view.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
