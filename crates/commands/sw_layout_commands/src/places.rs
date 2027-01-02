//! Where a widget opened by a command goes among the tiles, and which one comes to the front (AI-28).
//!
//! The layout says which widgets are open; the app's shell says where. So a place is asked for once: the app takes it
//! with the widget ([Places::take_placement]), and it is never saved here.

use crate::LayoutHost;
use crate::layouts::wire::widget_ref;
use std::collections::VecDeque;
use sw_agent::TileId;
use sw_api_types::{DataPlaceOwned, SessionId, TileNumber, WidgetRefOwned, WidgetSourceOwned};
use sw_layouts::Current;
use sw_layouts_api::{LAYOUT_WIDGETS_MAX, WidgetPlace};
use sw_recording::RecordedSession as _;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::Error;
use ww_si::Percent;

/// Most widgets waiting to come to the front; the oldest is forgotten past it.
pub const REVEALS_MAX: usize = 16;

/// Where a widget opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// The side it opens on.
    pub place: WidgetPlace,
    /// The tile it opens at; `None` for all tiles together.
    pub at: Option<Anchor>,
    /// The project it is opened for: at the caller's own tile, which is of none, it still goes on that one's desk.
    pub session: SessionId,
    /// The share of that one's room it takes; the usual one when `None`.
    pub share: Option<Percent<u8>>,
}

/// A tile another opens at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// That of the program that runs in this one: the caller's own.
    Agent(TileId),
    /// The one of this number.
    Tile(TileNumber),
}

/// A widget to bring to the front.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reveal {
    /// The widget.
    pub widget: WidgetRefOwned,
    /// The project of the caller, whose window shows it.
    pub session: SessionId,
}

/// What the app has not taken yet.
#[derive(Default)]
pub struct Places {
    /// The widgets opened at a place, at most [LAYOUT_WIDGETS_MAX].
    opened: VecDeque<(WidgetRefOwned, Placement)>,
    /// The widgets to bring to the front, at most [REVEALS_MAX].
    reveals: VecDeque<Reveal>,
    /// The projects whose timeline comes to the front, each once.
    timelines: Vec<SessionId>,
    /// The project each open widget was opened for, at most [LAYOUT_WIDGETS_MAX]. A source of data kept in a project names a
    /// path, and every project has its own (DATA-1).
    homes: VecDeque<(WidgetRefOwned, SessionId)>,
}

/// Notes that `widget`, just opened in the layout `current`, is for the project `session`.
pub(crate) fn settle<H: LayoutHost>(process: &H, current: &Current, widget: &WidgetRefOwned, session: SessionId) {
    let mut places = locked(process.places());
    places.homes.retain(|(settled, _)| settled != widget);
    if places.homes.len() >= LAYOUT_WIDGETS_MAX {
        // a layout loaded meanwhile took widgets away; what is open leaves room for this one
        let open: Vec<WidgetRefOwned> = current.layout().widgets.iter().filter_map(widget_ref).collect();
        places.homes.retain(|(settled, _)| open.contains(settled));
    }
    places.homes.push_back((widget.clone(), session));
}

/// The project `widget` was opened for; `None` for one a loaded layout brought.
pub(crate) fn opened_for<H: LayoutHost>(process: &H, widget: &WidgetRefOwned) -> Option<SessionId> {
    let places = locked(process.places());
    places.homes.iter().find(|(settled, _)| settled == widget).map(|(_, session)| *session)
}

/// The project whose data `widget` shows; `None` for one on anything else, and for one a loaded layout brought.
pub fn home_of<H: LayoutHost>(process: &H, widget: &WidgetRefOwned) -> Option<SessionId> {
    let is_of_project = matches!(&widget.source, Some(WidgetSourceOwned::Data(data)) if data.place == DataPlaceOwned::Project);
    is_of_project.then(|| opened_for(process, widget)).flatten()
}

/// Forgets the project of `widget`, which closed.
pub(crate) fn unsettle<H: LayoutHost>(process: &H, widget: &WidgetRefOwned) {
    locked(process.places()).homes.retain(|(settled, _)| settled != widget);
}

/// What a caller asked for its widget: the side, the tile and the share, where it named them.
pub type Asked = (Option<WidgetPlace>, Option<TileNumber>, Option<Percent<u8>>);

/// Notes where `widget`, just opened by the caller of `cx`, goes: at the place asked for of the tile asked for, else
/// beside the caller's own tile. A caller of no tile that names no place gets a tab, for which nothing is noted.
pub fn place<H: LayoutHost>(process: &H, cx: &CallContext, widget: &WidgetRefOwned, (place, at, share): Asked) -> Result<(), Error> {
    let own = || process.tile_of(connection(cx)).map(Anchor::Agent);
    let at = at.map(Anchor::Tile).or_else(own);
    let Some(place) = place.or_else(|| at.map(|_| WidgetPlace::Beside)) else {
        return Ok(());
    };
    let session = process.session_of(cx)?.id();
    let mut places = locked(process.places());
    if places.opened.len() >= LAYOUT_WIDGETS_MAX {
        places.opened.pop_front();
    }
    places.opened.push_back((widget.clone(), Placement { place, at, session, share }));
    Ok(())
}

/// Asks the app to bring `widget` to the front in the window of the project the caller of `cx` acts on.
pub fn reveal<H: LayoutHost>(process: &H, cx: &CallContext, widget: WidgetRefOwned) -> Result<(), Error> {
    let session = process.session_of(cx)?.id();
    let mut places = locked(process.places());
    if places.reveals.len() >= REVEALS_MAX {
        places.reveals.pop_front();
    }
    places.reveals.push_back(Reveal { widget, session });
    Ok(())
}

/// Asks the app to bring the timeline of `session` to the front.
pub fn reveal_timeline<H: LayoutHost>(process: &H, session: SessionId) {
    let mut places = locked(process.places());
    if !places.timelines.contains(&session) {
        places.timelines.push(session);
    }
}

impl Places {
    /// Takes the projects whose timeline is to come to the front.
    pub fn take_timelines(&mut self) -> Vec<SessionId> {
        core::mem::take(&mut self.timelines)
    }

    /// Takes where `widget` opens; `None` for a tab as always.
    pub fn take_placement(&mut self, widget: &WidgetRefOwned) -> Option<Placement> {
        let at = self.opened.iter().position(|(opened, _)| opened == widget)?;
        self.opened.remove(at).map(|(_, placement)| placement)
    }

    /// Takes the widgets to bring to the front, in the order they were asked for.
    pub fn take_reveals(&mut self) -> Vec<Reveal> {
        self.reveals.drain(..).collect()
    }
}
