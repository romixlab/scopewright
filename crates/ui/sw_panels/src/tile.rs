//! What a tile in an OS window of its own tells the app of itself: the shell of the app's window has no more than a copy
//! of it, and there the app draws only what it finds in the window's context ([tiles_told]). An agent's picture of the
//! tile and an area drawn around it need the place and the title.
//!
//! It stays in the window's own memory: only the app's part in the same window reads it.

use egui::{Context, Id, Ui};
use std::collections::BTreeMap;
use sw_agent::TileId;
use sw_api::sw_api_types::TileNumber;
use ve_picture::Place;
use ve_widget::Widget;
use ve_widget::ve_frame::{TileKey, clicked_header, drawn_root, drawn_tile};

/// Most tiles told in one frame of a window.
const TILES_MAX: usize = 64;

/// What a tile is, beyond any widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Is {
    /// A panel of any kind.
    Panel,
    /// A timeline: it follows the project in front.
    Timeline,
    /// A terminal of an agent, `None` until one started there.
    Agent(Option<TileId>),
}

/// A tile as it was drawn last.
#[derive(Debug, Clone)]
pub struct Told {
    /// What tells it from every other tile of the app.
    pub key: TileKey,
    /// Where its widget is held in memory ([held]).
    pub held: usize,
    /// Where it is.
    pub place: Place,
    /// The name its kind is saved by.
    pub kind: &'static str,
    /// Its title.
    pub title: String,
    /// The title of its kind.
    pub base_title: &'static str,
    /// The key of the project it shows, whichever is in front.
    pub owner: Option<String>,
    /// What it is.
    pub is: Is,
    /// What a layout saves of it, which names its source (AI-37).
    pub saved: Option<serde_json::Value>,
}

/// The tiles told in the running frame; none in a window nobody reads them in.
#[derive(Clone, Default)]
struct Tiles(Vec<Told>);

/// Where `widget` is held in memory, which tells it from the others while it is open, in whichever window.
pub fn held(widget: &dyn Widget) -> usize {
    core::ptr::from_ref(widget).cast::<()>().addr()
}

fn key(ctx: &Context) -> Id {
    Id::unique(("sw_panels::tile", ctx.viewport_id()))
}

/// A frame of `widget` that is no more than its panel, which `part` finds in it: tells the tile, then draws the panel by
/// `draw`, or why it has none.
pub fn show<W: Widget, P>(widget: &mut W, ui: &mut Ui, part: fn(&mut W) -> Option<&mut P>, draw: fn(&mut P, &mut Ui)) {
    tell(ui, widget, Is::Panel);
    crate::show(part(widget), ui, draw);
}

/// Says that `widget` draws itself in `ui` now. Each widget calls it first in its `ui`.
pub fn tell(ui: &Ui, widget: &dyn Widget, is: Is) {
    let ctx = ui.ctx();
    // asked before the data is locked: it asks the context too
    let key = key(ctx);
    let is_read = ctx.data(|data| data.get_temp::<Tiles>(key).is_some());
    if !is_read {
        return;
    }
    // drawn by no shell, it is no tile
    let Some(tile) = drawn_tile(ctx) else { return };
    let told = Told {
        key: tile,
        held: held(widget),
        // of the frame, as everything the tile floats is
        place: Place::of(ui, ui.max_rect(), drawn_root(ctx).unwrap_or(ui.unique_id())),
        kind: widget.typetag_name(),
        title: widget.widget_text().text().to_owned(),
        base_title: widget.base_title(),
        owner: widget.owner().map(|owner| owner.key),
        is,
        saved: serde_json::to_value(widget).ok(),
    };
    ctx.data_mut(|data| {
        let Tiles(tiles) = data.get_temp_mut_or_default(key);
        if tiles.len() < TILES_MAX {
            tiles.push(told);
        }
    });
}

/// Whether the header of the tile being drawn, or its tab, was clicked: for a widget to ask in its `ui`.
pub fn header_clicked(ctx: &Context) -> bool {
    let tile = drawn_tile(ctx);
    tile.is_some() && clicked_header(ctx) == tile
}

/// The tiles told in this frame of the window `ctx` draws. From the first call on they are told there.
pub fn tiles_told(ctx: &Context) -> Vec<Told> {
    let key = key(ctx);
    ctx.data_mut(|data| core::mem::take(&mut data.get_temp_mut_or_default::<Tiles>(key).0))
}

/// The numbers the app gave the tiles of a window.
#[derive(Clone, Default)]
struct Numbers(BTreeMap<TileKey, TileNumber>);

fn numbers_key(ctx: &Context) -> Id {
    Id::unique(("sw_panels::tile::numbers", ctx.viewport_id()))
}

/// Says what the commands call the tiles of the window `ctx` draws, from its next frame on ([number]).
pub fn give_numbers(ctx: &Context, numbers: impl IntoIterator<Item = (TileKey, TileNumber)>) {
    let (key, numbers) = (numbers_key(ctx), Numbers(numbers.into_iter().collect()));
    ctx.data_mut(|data| data.insert_temp(key, numbers));
}

/// What the commands call the tile being drawn, for a widget to ask in its `ui`; `None` in its first frame.
pub fn number(ctx: &Context) -> Option<TileNumber> {
    let (key, tile) = (numbers_key(ctx), drawn_tile(ctx)?);
    ctx.data(|data| data.get_temp::<Numbers>(key))?.0.get(&tile).copied()
}
