//! The XY view (TL-262): two series channels of one run drawn against each other, the first across and the second up,
//! on eventfull's `XyView`. It shares the cursor, the skim and the selection with the timeline through the view
//! context (module `linked`): a click on the path puts the cursor at that sample's time, and the timeline's cursor
//! shows on the path as a dot. While the run records, it reads the path again every [GROWTH_CHECK].

use crate::linked;
use eventfull_time::Clock;
use eventfull_timeline::theme::Theme;
use eventfull_timeline::xy::{XyFrame, XyLayer, XyResponse, XyView};
use eventfull_view::xy::{XyChannel, XyError, XyPath, XyPathBuilder, XyTracks, read_path};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::ww_si::units::Sample;
use sw_api_types::ww_si::{Count, Millis};
use sw_api_types::{RunId, SeriesChannel, TrackId, TrackPair};
use sw_capture::eventfull_store::{Described, StoreError};
use sw_capture::{Captures, Tick, Ticks};
use sw_commands::Commands;
use sw_panels::WidgetKind;
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Widget};

/// The kind of the XY view in a layout.
pub const XY_VIEW: &str = "xy-view";
/// What the XY view is called before it reads its pair.
const TITLE: &str = "XY view";
/// How often the view of a run that records reads its path again.
const GROWTH_CHECK: Millis<u64> = Millis::new(1_000);
/// The most samples of the channel across the view reads: a path keeps about 20 bytes a sample.
pub const SAMPLES_MAX: Count<Sample, u64> = Count::new(8_000_000);

inventory::submit!(WidgetKind {
    kind: XY_VIEW,
    about: "Two series of one run drawn against each other, linked to the timeline's cursor and selection",
    traits: &[],
    spawn: |source| Box::new(XyWidget { bound: PairBound::of(source), ..XyWidget::default() }),
});

/// The pair an XY view is bound to, as a layout saves it: the run, and each side's track and channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct PairBound {
    record: [u8; 16],
    nonce: u64,
    x: (u64, u16),
    y: (u64, u16),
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
    fn pair(self) -> TrackPair {
        let channel = |(track, channel): (u64, u16)| SeriesChannel { track: TrackId(track), channel };
        TrackPair {
            run: RunId { record: self.record, nonce: self.nonce },
            x: channel(self.x),
            y: channel(self.y),
        }
    }
}

impl From<TrackPair> for PairBound {
    fn from(pair: TrackPair) -> Self {
        Self {
            record: pair.run.record,
            nonce: pair.run.nonce,
            x: (pair.x.track.0, pair.x.channel),
            y: (pair.y.track.0, pair.y.channel),
        }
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

/// The path of `pair` in the store of `captures`, its ticks on the session's clock, with its name: the channel across
/// "against" the one up.
///
/// # Errors
///
/// [XyFailure] when the store fails, a channel is no series of real numbers, the two count different clocks or a clock
/// the session cannot place, or the channel across holds more than [SAMPLES_MAX] samples.
pub(crate) fn read_pair(captures: &Captures, pair: TrackPair) -> Result<XyLayer, XyFailure> {
    let store = captures.store();
    let described = store.described(pair.run)?;
    let def = described.track_by_id(pair.x.track).ok_or(XyError::NotSeries(pair.x.track))?;
    let counts = described.clocks.get(&def.clock.get()).map(Clock::key);
    let other = XyError::OtherClock { track: pair.x.track, clock: counts };
    let (Some(clock), Some(shift)) = (counts, linked::shift_of(captures, counts)?) else {
        return Err(other.into());
    };
    let held = store.read_run(pair.run)?;
    let (timeline, _) = held.chain_of(pair.x.track).series_timeline(pair.x.track)?;
    let samples = timeline.stretches().iter().map(|s| s.end_item.get().saturating_sub(s.first_item.get())).sum();
    if samples > SAMPLES_MAX.get() {
        return Err(XyFailure::Long(Count::new(samples)));
    }
    let channel = |c: SeriesChannel| XyChannel { track: c.track, channel: c.channel };
    let tracks = XyTracks { x: channel(pair.x), y: channel(pair.y), heading: None };
    let path = shifted(read_path(store, pair.run, &tracks, clock)?, shift)?;
    let name = format!("{} against {}", label_of(&described, pair.x), label_of(&described, pair.y));
    Ok(XyLayer { name, path: Arc::new(path) })
}

/// The label of channel `c` in `described` ([sw_jobs::xy::channel_label]).
fn label_of(described: &Described, c: SeriesChannel) -> String {
    sw_jobs::xy::channel_label(described, c).unwrap_or_else(|| format!("track {:016x}", c.track.0))
}

/// `path` with `shift` added to each tick, its pieces kept.
fn shifted(path: XyPath, shift: Ticks) -> Result<XyPath, XyError> {
    if shift.0 == 0 {
        return Ok(path);
    }
    let mut b = XyPathBuilder::new(false);
    let mut starts = path.pieces().iter().peekable();
    for (i, &tick) in path.ticks().iter().enumerate() {
        if starts.next_if(|s| **s == i).is_some() {
            b.cut();
        }
        let (Some([x, y]), Some(tick)) = (path.point(i), Tick(tick).checked_add(shift)) else {
            continue;
        };
        b.push(tick, x, y, None).map_err(XyError::Path)?;
    }
    Ok(b.finish())
}

/// The XY view widget: the pair it is bound to, drawn against each other.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct XyWidget {
    /// Settings: the pair, as the layout saves it.
    bound: Option<PairBound>,
    /// Transient: the session, taken from the context in [Widget::init].
    #[serde(skip)]
    commands: Option<Commands>,
    /// Transient: the view, opened again when the session's store changes.
    #[serde(skip)]
    shown: Option<Shown>,
    /// Transient: the count of the session's stores it was opened on ([Commands::stores]).
    #[serde(skip)]
    stores: u64,
}

/// A view of its pair.
struct Shown {
    view: XyView,
    /// When it last read the path, in egui's seconds; `None` before the first read.
    read_at: Option<f64>,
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

    /// Why the path could not be read, if it could not.
    pub fn error(&self) -> Option<String> {
        self.shown.as_ref()?.failed.as_ref().map(ToString::to_string)
    }
}

impl Shown {
    /// Reads the path of `pair` when it never did, or again every [GROWTH_CHECK] while its run records.
    fn read(&mut self, ctx: &egui::Context, captures: &Captures, pair: TrackPair) {
        let now = ctx.input(|i| i.time);
        let live = recording(captures, pair.run);
        let due = match self.read_at {
            None => true,
            Some(at) => live && now - at >= Duration::from_millis(GROWTH_CHECK.get()).as_secs_f64(),
        };
        if due {
            self.read_at = Some(now);
            match read_pair(captures, pair) {
                Ok(layer) => {
                    self.view.set_path(Some(layer));
                    self.failed = None;
                }
                Err(e) => self.failed = Some(e),
            }
        }
        if live {
            ctx.request_repaint_after(Duration::from_millis(GROWTH_CHECK.get()));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The path could not be read: {failed}"));
        }
        let theme = if ui.visuals().dark_mode { Theme::DARK } else { Theme::LIGHT };
        let rect = ui.available_rect_before_wrap();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        self.response = Some(self.view.show(&mut child, rect, &theme, None));
        ui.advance_cursor_after_rect(rect);
    }
}

/// Whether `run` of the store of `captures` is still being written: a run that ended is read from its file.
fn recording(captures: &Captures, run: RunId) -> bool {
    captures.store().snapshot().is_ok_and(|snap| snap.runs.contains_key(&run))
}

#[typetag::serde]
impl Widget for XyWidget {
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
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

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
        let Some(bound) = self.bound else {
            let text = "This XY view names no pair: open it from a series lane's menu, Analyse ▸ XY with.";
            ve_theme::props::notice(ui, Tone::Crit, text);
            return;
        };
        let Some(commands) = &self.commands else {
            ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this XY view no command API.");
            return;
        };
        // A project opened, saved under a new name or closed puts the tapes in another store.
        if self.stores != commands.stores() {
            self.shown = None;
        }
        let captures = commands.captures();
        let shown = self.shown.get_or_insert_with(|| {
            self.stores = commands.stores();
            let view = XyView::new(&linked::view_context(ui.ctx(), captures.clock().key()));
            Shown { view, read_at: None, failed: None, response: None }
        });
        shown.read(ui.ctx(), &captures, bound.pair());
        shown.ui(ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            led: self.error().map(|error| (Status::Crit, error)),
            about: "Two series of one run drawn against each other, a point per sample. A click on the path puts the cursor at that sample's time; the timeline's cursor shows on the path.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
