//! What each tile tells of itself to an area drawn over it: its title, its kind and what it shows (AI-37).
//!
//! The app tells for every tile as a window's frame ends, so no kind of tile can be forgotten: one not in `KINDS`
//! counts as a terminal, and its own title stays out. The event table and the timeline tell more from inside their
//! tiles; [told] makes one answer of both.

use egui::{Context, Id, Rect, Ui, UiBuilder};
use serde_json::Value;
use sw_api::sw_api_types::ww_si::Count;
use sw_api::sw_api_types::ww_si::units::Item;
use sw_api::sw_api_types::{
    AREA_WIDGETS_MAX, ContextCellsOwned, ContextFieldOwned, ContextRowOwned, Holds, ProposedTime, RoleOwned, RunId, SeriesChannel,
    SourceRefOwned, TileNumber, TimeFrom, TrackId, TrackPair, TrackRef, WidgetContextOwned, WidgetSourceOwned, cut_list, cut_text,
    role_is_valid,
};
use sw_api::sw_items::area_note::AreaNoteOwned;
use sw_timeline_ui::Shows;
use ve_app::prelude::Widget;
use ve_picture::{Answer, Answers, Outline, Place, Question, Region, Told};
use ww_api::prelude::MaxLen;

use crate::scene::Tile;

/// The kinds of tile the app knows, by the name each is saved by: what it is called and what it holds. A tile that shows
/// what a device or a program sends as text is a terminal, whatever it is headed.
const KINDS: [(&str, &str, Holds); 33] = [
    ("TimelinePanel", "timeline", Holds::Recorded),
    ("EventTableWidget", "event table", Holds::Recorded),
    ("HistogramWidget", "histogram", Holds::Recorded),
    ("PacketsWidget", "packets", Holds::Recorded),
    // what it shows of a camera is hidden from an agent by `pictures::cameras`, whatever is recorded
    ("CameraWidget", "camera", Holds::Recorded),
    ("RobotWidget", "robot", Holds::Recorded),
    ("OrientationWidget", "orientation", Holds::Recorded),
    ("SpectrumWidget", "spectrum", Holds::Recorded),
    ("ChartWidget", "chart", Holds::Recorded),
    ("XyWidget", "XY view", Holds::Recorded),
    ("DemoXyWidget", "XY view", Holds::Recorded),
    ("AgentWidget", "agent", Holds::Terminal),
    ("UartWidget", "UART terminal", Holds::Terminal),
    ("TerminalWidget", "terminal", Holds::Terminal),
    // the person's own text, and what a run printed
    ("ScriptWidget", "script", Holds::Terminal),
    // the calls of agents, with their arguments
    ("AgentsWidget", "agents", Holds::Terminal),
    // it shows the dongles' consoles
    ("FarmWidget", "farm", Holds::Terminal),
    ("DeviceApiWidget", "device API", Holds::Recorded),
    ("I2cWidget", "I2C commander", Holds::Recorded),
    ("CanWidget", "CAN bus", Holds::Recorded),
    ("SpiWidget", "SPI bus", Holds::Recorded),
    ("LogicWidget", "logic analyzer", Holds::Recorded),
    ("DevicesWidget", "devices", Holds::Recorded),
    ("DecodersWidget", "decoders", Holds::Recorded),
    ("TrafficWidget", "live traffic", Holds::Recorded),
    ("DataWidget", "data page", Holds::Recorded),
    ("EntryWidget", "data entry", Holds::Recorded),
    ("StepWidget", "data step", Holds::Recorded),
    ("RecipeWidget", "data recipe", Holds::Recorded),
    ("SeriesWidget", "data series", Holds::Recorded),
    ("StagePanel", "start page", Holds::Recorded),
    ("PanelFileWidget", "panel file", Holds::Recorded),
    // an agent reads the same by `layouts.text.get`
    ("LayoutTextWidget", "layout as text", Holds::Recorded),
];

/// The name every panel of a device is saved by; its title tells them apart.
const DEVICE_PANEL: &str = "RoleWidget";

/// The panels of a device by title: what each is called and what it holds.
const PANELS: [(&str, &str, Holds); 10] = [
    ("GPIO", "GPIO panel", Holds::Recorded),
    ("Settings", "settings panel", Holds::Recorded),
    ("Power", "power panel", Holds::Recorded),
    ("Pins", "pins panel", Holds::Recorded),
    ("USB PD", "USB PD panel", Holds::Recorded),
    ("Meter", "meter panel", Holds::Recorded),
    ("Inputs", "inputs panel", Holds::Recorded),
    ("Device", "device panel", Holds::Recorded),
    ("Firmware", "firmware panel", Holds::Recorded),
    // the lines a device logs
    ("Log", "device log", Holds::Terminal),
];

/// How far a part may reach out of its tile and still be of it, in points: a rounding.
const OUT: f32 = 1.0;

/// A tile on the screen, to tell of.
pub(crate) struct Of<'a> {
    /// Where it is.
    pub(crate) place: &'a Place,
    /// The name its kind is saved by.
    pub(crate) kind: &'a str,
    /// What it is headed.
    pub(crate) title: &'a str,
    /// The title of its kind.
    pub(crate) base_title: &'a str,
}

/// What the answer of a tile carries beside its texts.
struct OfTile {
    place: Place,
    source: Option<WidgetSourceOwned>,
}

/// What the widgets under an area told.
#[derive(Debug, Clone, PartialEq)]
pub struct Under {
    /// Each tile once, the front one first, then what is in none.
    pub widgets: Vec<WidgetContextOwned>,
    /// How many more there are.
    pub left_out: Count<Item, u32>,
    /// The time they give: that of a timeline, else that of a table's rows.
    pub time: Option<ProposedTime>,
}

impl Default for Under {
    /// Nothing told.
    fn default() -> Self {
        Self { widgets: Vec::new(), left_out: Count::new(0), time: None }
    }
}

/// Tells of `tile` in the window `ctx` draws. `saved` gives what a layout keeps of it, which names its source: it is
/// asked only when an area over the tile is.
pub(crate) fn tell(ctx: &Context, tile: &Of<'_>, saved: impl Fn() -> Option<Value>) {
    let place = *tile.place;
    if place.window != ctx.viewport_id() || !place.rect.is_positive() {
        return;
    }
    let known = known(tile.kind, tile.base_title);
    let (kind, holds) = known.unwrap_or((tile.base_title, Holds::Terminal));
    // what an unknown tile writes over itself may be anything
    let title = if known.is_some() { tile.title } else { tile.base_title };
    // the tile's own `Ui` is gone: an empty one in its place stands for it, and takes no pointer
    let builder = UiBuilder::new().layer_id(place.layer).max_rect(place.rect);
    let ui = Ui::new(ctx.clone(), Id::unique(("sw.context", place.root)), builder);
    ve_picture::tell(&ui, place.rect, drawn_as(holds), |_area| {
        let source = saved().as_ref().and_then(source_of);
        Some(Told::new(kind, title).with_value(OfTile { place, source }))
    });
}

/// What the tile saved as `kind`, whose kind is titled `base_title`, is called and holds; `None` for one the app does
/// not know.
fn known(kind: &str, base_title: &str) -> Option<(&'static str, Holds)> {
    let (all, name) = if kind == DEVICE_PANEL {
        (&PANELS[..], base_title)
    } else {
        (&KINDS[..], kind)
    };
    all.iter().find(|(known, ..)| *known == name).map(|(_, called, holds)| (*called, *holds))
}

/// Whether the app knows the kind of `widget`, for a test of every kind it opens.
#[cfg(feature = "test-support")]
pub fn is_known(widget: &dyn Widget) -> bool {
    known(widget.typetag_name(), widget.base_title()).is_some()
}

/// The kind `layouts.open_widget` knows the tile by that is called `called`; `None` for one it does not open.
pub(crate) fn kind_of(called: &str) -> Option<&'static str> {
    let is_called = |kind: &&sw_panels::WidgetKind| {
        let blank = (kind.spawn)(None);
        known(blank.typetag_name(), blank.base_title()).is_some_and(|(name, _)| name == called)
    };
    sw_panels::widget_kinds().find(is_called).map(|kind| kind.kind)
}

/// Whether the tile saved as `kind`, titled `title` and `base_title` as its kind, is the one `note` names: of the same
/// kind on the same source, or by its title where the note names no source. The note of a terminal has no title, for a
/// program writes it: any open one of the kind without a source is it.
pub(crate) fn is_noted(note: &AreaNoteOwned, (kind, title, base_title): (&str, &str, &str), saved: impl Fn() -> Option<Value>) -> bool {
    let Some((_, holds)) = known(kind, base_title).filter(|(called, _)| *called == note.kind.as_str()) else {
        return false;
    };
    let shown = || saved().as_ref().and_then(source_of);
    let Some(source) = &note.source else {
        return match holds {
            Holds::Terminal => shown().is_none(),
            Holds::Plain | Holds::Recorded | Holds::Unknown(_) => title == note.title.as_str(),
        };
    };
    let shown = shown();
    match (sw_areas_ui::comment::source_of(source), shown) {
        (Some(WidgetSourceOwned::Pair(noted)), Some(WidgetSourceOwned::Pair(shown))) => {
            // a note does not keep the channels
            let tracks = |pair: &TrackPair| [&pair.x, &pair.y].map(|side| (side.run, side.track));
            tracks(&noted) == tracks(&shown)
        }
        (noted, shown) => noted.is_some() && noted == shown,
    }
}

/// Whether `widget` is the tile `note` names.
pub fn is_noted_by(note: &AreaNoteOwned, widget: &dyn Widget) -> bool {
    let title = widget.widget_text();
    is_noted(note, (widget.typetag_name(), title.text(), widget.base_title()), || {
        serde_json::to_value(widget).ok()
    })
}

/// `holds` as a picture blanks by it; what is not known is private.
fn drawn_as(holds: Holds) -> ve_picture::Holds {
    match holds {
        Holds::Plain => ve_picture::Holds::Plain,
        Holds::Recorded => ve_picture::Holds::Recorded,
        Holds::Terminal | Holds::Unknown(_) => ve_picture::Holds::Terminal,
    }
}

/// The more private of what `all` hold.
fn holds(all: impl IntoIterator<Item = ve_picture::Holds>) -> Holds {
    all.into_iter().fold(Holds::Plain, |most, one| match (most, one) {
        (Holds::Terminal, _) | (_, ve_picture::Holds::Terminal) => Holds::Terminal,
        (Holds::Recorded, _) | (_, ve_picture::Holds::Recorded) => Holds::Recorded,
        _ => Holds::Plain,
    })
}

/// The track, the pair or the device that `saved`, a tile as a layout keeps it, is bound to.
fn source_of(saved: &Value) -> Option<WidgetSourceOwned> {
    if let Some(bound) = saved.get("bound") {
        return match (bound.get("x"), bound.get("y")) {
            (Some(x), Some(y)) => Some(WidgetSourceOwned::Pair(TrackPair { x: channel_of(x)?, y: channel_of(y)? })),
            _ => track_of(bound).map(WidgetSourceOwned::Track),
        };
    }
    // a panel of a device keeps both in a part of their own
    let at = saved.get("place").unwrap_or(saved);
    let text = |name| at.get(name).and_then(Value::as_str);
    let role = text("role").filter(|role| role_is_valid(role))?;
    let path = ["path", "port", "bus"].into_iter().find_map(text).unwrap_or_default();
    Some(WidgetSourceOwned::Device(SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).ok()?),
        path: MaxLen::new(path.to_owned()).ok()?,
    }))
}

fn track_of(saved: &Value) -> Option<TrackRef> {
    let bytes = saved.get("record")?.as_array()?.iter();
    let record: Vec<u8> = bytes.map(|byte| byte.as_u64().and_then(|byte| u8::try_from(byte).ok())).collect::<Option<_>>()?;
    Some(TrackRef {
        run: RunId {
            record: record.try_into().ok()?,
            nonce: saved.get("nonce")?.as_u64()?,
        },
        track: TrackId(saved.get("track")?.as_u64()?),
    })
}

fn channel_of(saved: &Value) -> Option<SeriesChannel> {
    let TrackRef { run, track } = track_of(saved)?;
    let channel = u16::try_from(saved.get("channel")?.as_u64()?).ok()?;
    Some(SeriesChannel { run, track, channel })
}

/// Asks the widgets under `outline`, just drawn in the window of `ctx`, what they hold, for [told] in the frames after;
/// `None` while too many are asked.
pub fn ask(ctx: &Context, outline: &Outline) -> Option<Question> {
    ve_picture::ask_about(ctx, outline.window, Region::from(outline)).ok()
}

/// What the widgets told of the area of `question`, their tiles numbered as in `tiles`; `None` until the window has
/// drawn. One that draws no more told nothing.
pub fn told(ctx: &Context, question: Question, tiles: &[Tile]) -> Option<Under> {
    let number = |place: &Place| {
        let is_it = |tile: &&Tile| tile.place.is_some_and(|at| (at.window, at.root) == (place.window, place.root));
        tiles.iter().find(is_it).map(|tile| tile.seen.tile)
    };
    let answers = ve_picture::told(ctx, question)?.unwrap_or_default();
    Some(under(&answers, &number))
}

/// `answers` as an area keeps them; `number` gives the number of the tile at a place.
fn under(answers: &Answers, number: &dyn Fn(&Place) -> Option<TileNumber>) -> Under {
    // they came as they were drawn, the front one last
    let (tiles, mut parts): (Vec<&Answer>, Vec<&Answer>) = answers.list.iter().rev().partition(|answer| of_tile(answer).is_some());
    let times: Vec<ProposedTime> = parts.iter().filter_map(|part| part.told.value::<Shows>()?.time).collect();
    let is_drawn = |time: &&ProposedTime| time.from == TimeFrom::Drawing;
    let time = times.iter().find(is_drawn).or(times.first()).copied();
    let mut widgets = Vec::new();
    for tile in tiles {
        let own = parts.iter().position(|part| is_part(part, tile)).map(|at| parts.remove(at));
        widgets.push(context(tile, own, number));
    }
    widgets.extend(parts.into_iter().map(|part| context(part, None, number)));
    let left_out = widgets.len().saturating_sub(AREA_WIDGETS_MAX).saturating_add(answers.left_out);
    widgets.truncate(AREA_WIDGETS_MAX);
    Under { widgets, left_out: counted(left_out), time }
}

fn of_tile(answer: &Answer) -> Option<&OfTile> {
    answer.told.value()
}

/// Whether `part` is what the widget in `tile` told of itself.
fn is_part(part: &Answer, tile: &Answer) -> bool {
    let room: Rect = tile.rect.expand(OUT);
    part.told.kind() == tile.told.kind() && room.contains_rect(part.rect)
}

/// What `answer` says, with what `part`, from inside its tile, adds.
fn context(answer: &Answer, part: Option<&Answer>, number: &dyn Fn(&Place) -> Option<TileNumber>) -> WidgetContextOwned {
    let tile = of_tile(answer);
    let more = part.unwrap_or(answer);
    let shown = || more.told.value::<Shows>()?.source.clone();
    let fields = more
        .told
        .fields()
        .iter()
        .map(|(name, value)| ContextFieldOwned { name: cut_text(name), value: cut_text(value) });
    WidgetContextOwned {
        tile: tile.and_then(|tile| number(&tile.place)),
        kind: cut_text(answer.told.kind()),
        title: cut_text(answer.told.title()),
        source: tile.and_then(|tile| tile.source.clone()).or_else(shown),
        holds: holds([answer.holds, more.holds]),
        line: cut_text(more.told.line()),
        fields: cut_list(fields),
        cells: more.told.cells().map(cells),
    }
}

fn cells(told: &ve_picture::Cells) -> ContextCellsOwned {
    let row = |row: &Vec<String>| ContextRowOwned { cells: cut_list(row.iter().map(|cell| cut_text(cell))) };
    ContextCellsOwned {
        columns: cut_list(told.columns().iter().map(|name| cut_text(name))),
        rows: cut_list(told.rows().iter().map(row)),
        rows_left_out: counted(told.rows_left_out()),
    }
}

/// How many were `left_out`, as the wire has it.
fn counted(left_out: usize) -> Count<Item, u32> {
    Count::new(u32::try_from(left_out).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests;
