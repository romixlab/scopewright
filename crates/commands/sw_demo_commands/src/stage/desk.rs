//! The tiles of the start page's stage: where each is, as the script arranged them. The window draws them as they are here.

use super::STAGE_TILES_MAX;
use crate::host::DemoHost;
use std::sync::{Arc, Mutex, Weak};
use sw_actors::Connection;
use sw_api_types::{SessionId, TileNumber, WidgetRefOwned};
use sw_layout_commands::places::Anchor;
use sw_layout_commands::tiling;
use sw_layouts::tiles::{Goes, Node, TileWindow, Tiles, WindowNumber};
use sw_layouts_api::{TileStepOwned, TilesError, WidgetPlace};
use sw_session_host::lock::locked;
use sw_tiling::{Desk, DeskKey, HandsOn, Order, Teller, TileHere, TileSeen, Tiler, TilesTold};
use wire_weaver::call::BoxFuture;

/// The tile of the timeline, there from the start.
const TIMELINE: TileNumber = TileNumber(1);
/// The page the tiles are on.
const PAGE: &str = "start";
/// Who tells the tiles: the stage has one window.
const STAGE: Teller = Teller(1);

/// The tiles of the stage.
pub struct StageDesk<H> {
    process: Weak<H>,
    session: SessionId,
    held: Mutex<Held>,
}

struct Held {
    tiles: Tiles,
    /// The widget in each tile but the timeline's.
    widgets: Vec<(TileNumber, WidgetRefOwned)>,
    /// The number of the tile made last.
    last: u32,
}

impl<H: DemoHost> StageDesk<H> {
    /// The stage of `process` with its timeline alone.
    pub(super) fn new(process: &Arc<H>) -> Arc<Self> {
        let window = TileWindow {
            root: Some(Node::one(TIMELINE)),
            ..TileWindow::empty(WindowNumber::MAIN)
        };
        let held = Held {
            tiles: Tiles { windows: vec![window] },
            widgets: Vec::new(),
            last: TIMELINE.0,
        };
        Arc::new(Self {
            process: Arc::downgrade(process),
            session: process.session_id_of(Connection::LOCAL),
            held: Mutex::new(held),
        })
    }

    /// The splits and tabs with the tiles in them.
    #[must_use]
    pub fn root(&self) -> Option<Node> {
        locked(&self.held).tiles.windows.first()?.root.clone()
    }

    /// The widget in `tile`; `None` for the timeline.
    #[must_use]
    pub fn widget(&self, tile: TileNumber) -> Option<WidgetRefOwned> {
        let held = locked(&self.held);
        held.widgets.iter().find(|(number, _)| *number == tile).map(|(_, widget)| widget.clone())
    }

    /// Brings `tile` to the front of its tabs.
    pub fn bring_to_front(&self, tile: TileNumber) {
        locked(&self.held).front(tile);
        if let Some(process) = self.process.upgrade() {
            self.tell(&*process);
        }
    }

    /// The app of its session, while that is open.
    pub(super) fn process(&self) -> Option<Arc<H>> {
        self.process.upgrade()
    }

    /// Whether it has as many tiles as it may.
    pub(super) fn is_full(&self) -> bool {
        // the timeline is a tile too
        locked(&self.held).widgets.len() + 1 >= STAGE_TILES_MAX
    }

    /// Takes in the widgets that opened and closed since, and tells the session its tiles.
    pub(super) fn follow(&self) {
        let Some(process) = self.process.upgrade() else { return };
        let open = sw_layout_commands::layouts::open_widgets(&*process);
        // the tiles go with the widgets below
        locked(process.tiling()).take_closed();
        let reveals = locked(process.places()).take_reveals();
        {
            let mut held = locked(&self.held);
            let gone: Vec<_> = held.widgets.iter().filter(|(_, widget)| !open.contains(widget)).map(|(tile, _)| *tile).collect();
            for tile in gone {
                held.tiles.close(tile);
                held.widgets.retain(|(number, _)| *number != tile);
            }
            for widget in open {
                if held.widgets.iter().all(|(_, known)| *known != widget) {
                    let goes = asked_place(&*process, &widget);
                    held.open(widget, goes);
                }
            }
            for reveal in reveals {
                let shown = held.widgets.iter().find(|(_, known)| *known == reveal.widget).map(|(tile, _)| *tile);
                if let Some(tile) = shown {
                    held.front(tile);
                }
            }
        }
        self.tell(&*process);
    }

    /// Tells the session the tiles as they are.
    fn tell(&self, process: &H) {
        let told = locked(&self.held).told(self.session);
        tiling::tell(process, STAGE, Some(told));
    }
}

/// Where the one who opened `widget` asked for it, as a place among the stage's tiles; `None` where nobody did.
fn asked_place(process: &impl DemoHost, widget: &WidgetRefOwned) -> Option<Goes> {
    let placement = locked(process.places()).take_placement(widget)?;
    Some(Goes {
        place: placement.place,
        at: match placement.at {
            Some(Anchor::Tile(at)) => at,
            Some(Anchor::Agent(_)) | None => TIMELINE,
        },
        share: placement.share,
    })
}

impl Held {
    /// Puts `widget` into a tile of its own where `goes` says, in a tab of the timeline's place without it.
    fn open(&mut self, widget: WidgetRefOwned, goes: Option<Goes>) {
        self.last = self.last.saturating_add(1);
        let tile = TileNumber(self.last);
        let tab = Goes { place: WidgetPlace::Tab, at: TIMELINE, share: None };
        // the tile it was to go to may have closed since
        let is_placed = goes.is_some_and(|goes| self.tiles.move_to(tile, &goes).is_ok());
        if is_placed || self.tiles.move_to(tile, &tab).is_ok() {
            self.widgets.push((tile, widget));
        }
    }

    fn front(&mut self, tile: TileNumber) {
        let mut tiles = self.tiles.clone();
        if tiles.arrange(&[TileStepOwned::Front(tile)], &mut None).is_ok() {
            self.tiles = tiles;
        }
    }

    fn told(&self, session: SessionId) -> TilesTold {
        let here = |tile: TileNumber| {
            let widget = self.widgets.iter().find(|(number, _)| *number == tile).map(|(_, widget)| widget.clone());
            TileHere {
                seen: TileSeen {
                    tile,
                    project: Some(session),
                    title: widget.as_ref().map_or_else(|| "timeline".to_owned(), |widget| widget.kind.to_string()),
                    terminal: None,
                    is_shown: true,
                },
                widget,
                size: None,
            }
        };
        TilesTold {
            tiles: self.tiles.all().into_iter().map(here).collect(),
            desks: vec![Desk {
                key: DeskKey { session, page: PAGE.to_owned() },
                is_shown: true,
                tiles: self.tiles.clone(),
                hands: HandsOn::default(),
            }],
        }
    }
}

impl<H: DemoHost> Tiler for StageDesk<H> {
    fn arrange(&self, order: Order) -> BoxFuture<'static, Result<(), TilesError>> {
        let Some(process) = self.process.upgrade() else {
            return Box::pin(core::future::ready(Err(TilesError::Late)));
        };
        locked(&self.held).tiles = order.tiles;
        self.tell(&*process);
        Box::pin(core::future::ready(Ok(())))
    }
}
