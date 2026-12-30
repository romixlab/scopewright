//! The part of a comment's card in the timeline: what the comment is about, and the tile it was drawn on, which comes to
//! the front or opens again (TL-364).

use super::{Ask, Card, Stand};
use egui::{Context, Id, Ui};
use std::sync::Arc;
use sw_api::sw_items::area_note::{AreaNoteOwned, AreaSourceOwned};
use sw_api_types::{EntryRef, RoleOwned, SeriesChannel, SourceRefOwned, TrackPair, TrackRef, WidgetSourceOwned, cut_text};
use sw_commands::Commands;
use sw_panels::{Api, Failed, Started};
use ve_theme::Tone;
use ve_theme::props::notice;

/// Why a tile of a kind the layout does not open stays closed.
const NO_KIND: &str = "This app opens no such tile from a comment";

/// The tiles of the app, as the card of a comment asks of them.
pub trait Tiles: Send + Sync {
    /// Whether a tile that shows what `note` names is open, in any window.
    fn is_open(&self, note: &AreaNoteOwned) -> bool;

    /// The kind `layouts.open_widget` opens it by; `None` for one it does not open.
    fn kind(&self, note: &AreaNoteOwned) -> Option<&'static str>;

    /// Brings it to the front.
    fn front(&self, note: &AreaNoteOwned);
}

/// Where the tiles of the app are kept in a window's memory.
fn tiles_id() -> Id {
    Id::unique("sw_areas_ui.comment.tiles")
}

/// The cards in the window of `ctx` ask `tiles` from now on.
pub fn use_tiles(ctx: &Context, tiles: Arc<dyn Tiles>) {
    ctx.data_mut(|data| data.insert_temp(tiles_id(), tiles));
}

/// The part of the thread open in a timeline that says what its comment is about.
pub struct Cards {
    commands: Commands,
    api: Api,
    card: Option<Card>,
    opening: Started<()>,
    /// Why the tile did not open again.
    refused: Option<String>,
}

impl Cards {
    /// The part over the project in front of `commands`, whose calls `api` runs.
    pub fn new(commands: Commands, api: Api) -> Self {
        Self {
            commands,
            api,
            card: None,
            opening: Started::with_max(1),
            refused: None,
        }
    }

    /// Draws what the thread of `comment` is about; nothing for one on no area.
    pub fn show(&mut self, ui: &mut Ui, comment: EntryRef) {
        if self.card.as_ref().is_none_or(|card| card.comment() != comment) {
            self.card = Some(Card::new((&self.commands, &self.api), self.commands.focused(), comment));
            self.refused = None;
        }
        for opened in self.opening.poll() {
            self.refused = opened.err().map(|failure| failure.to_string());
        }
        let Some(card) = &mut self.card else { return };
        let tiles = ui.data(|data| data.get_temp::<Arc<dyn Tiles>>(tiles_id()));
        let stand = |note: &AreaNoteOwned| match &tiles {
            Some(tiles) if tiles.is_open(note) => Stand::Open,
            Some(tiles) if tiles.kind(note).is_some() => Stand::Closed,
            _ => Stand::Lost(NO_KIND.to_owned()),
        };
        let asked = card.show(ui, stand);
        let (Some(ask), Some(note), Some(tiles)) = (asked, card.note(), tiles) else {
            return self.say_refused(ui);
        };
        match ask {
            Ask::Front => tiles.front(note),
            Ask::Reopen => {
                let Some(kind) = tiles.kind(note) else { return };
                let source = note.source.as_ref().and_then(source_of);
                let open = move |api: sw_api::Caller| async move {
                    let opened = api.layouts().open_widget(&api.cx(), cut_text(kind), source, None, None, None).await;
                    opened.map(|_| ()).map_err(Failed::from)
                };
                let api = &self.api;
                self.refused = self
                    .opening
                    .start(|| sw_panels::spawn(api, "layouts.open_widget", open))
                    .err()
                    .map(|full| full.to_string());
            }
        }
        self.say_refused(ui);
    }

    fn say_refused(&self, ui: &mut Ui) {
        if let Some(why) = &self.refused {
            notice(ui, Tone::Crit, format!("The tile did not open: {why}"));
        }
    }
}

/// `source` as a layout names it; `None` for one of a later version. Of a series it is the first channel: a comment does
/// not keep which.
pub fn source_of(source: &AreaSourceOwned) -> Option<WidgetSourceOwned> {
    Some(match source {
        AreaSourceOwned::Device { role, path } => WidgetSourceOwned::Device(SourceRefOwned {
            role: RoleOwned(cut_text(role.as_str())),
            path: cut_text(path.as_str()),
        }),
        AreaSourceOwned::Track { run, track } => WidgetSourceOwned::Track(TrackRef { run: *run, track: *track }),
        AreaSourceOwned::Pair { run, x, y } => {
            let channel = |track| SeriesChannel { run: *run, track, channel: 0 };
            WidgetSourceOwned::Pair(TrackPair { x: channel(*x), y: channel(*y) })
        }
        AreaSourceOwned::Unknown(_) => return None,
    })
}
