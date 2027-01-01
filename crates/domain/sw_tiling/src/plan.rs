//! What a call makes of a desk, and whether the person is asked first: when it closes, covers, shrinks or takes to
//! another window a tile the caller does not see, or arranges another project.

use crate::{Desk, DeskKey, Enlarged, Run, Tiling, Viewer};
use sw_api_types::{ActorId, SessionId, TileNumber, WidgetRefOwned, WidgetSourceOwned};
use sw_layouts::tiles::{Goes, Tiles};
use sw_layouts_api::{LayoutError, TILE_STEPS_MAX, TileStepOwned, TilesError, WidgetPlace};
use ww_api::prelude::*;
use ww_si::Percent;

/// The command that arranges the tiles.
pub const ARRANGING: &str = "layouts.tiles.arrange";

/// The command that takes an agent's arrangement back.
pub const UNDOING: &str = "layouts.tiles.undo";

/// The command that opens a widget, at any tile.
pub const OPENING: &str = "layouts.open_widget";

/// The command that closes a widget and its tile.
pub const CLOSING: &str = "layouts.close_widget";

/// The commands that tell or change all tiles at once: the layout as a text.
pub const WHOLE: [&str; 4] = ["layouts.text.get", "layouts.text.set", "layouts.text.undo", "layouts.text.back"];

/// The arguments of [ARRANGING], laid out as wire_weaver lays out a method's: a struct of them in order.
#[derive_shrink_wrap(owned)]
#[derive(Debug)]
struct ArrangeArgsOwned {
    steps: MaxLen<Vec<TileStepOwned>, TILE_STEPS_MAX>,
}

/// The arguments of [CLOSING].
#[derive_shrink_wrap(owned)]
#[derive(Debug)]
struct CloseArgsOwned {
    widget: WidgetRefOwned,
}

/// The arguments of [OPENING].
#[derive_shrink_wrap(owned)]
#[derive(Debug)]
struct OpenArgsOwned {
    kind: MaxLen<String, { sw_api_types::WIDGET_KIND_MAX }>,
    source: Option<WidgetSourceOwned>,
    place: Option<WidgetPlace>,
    at: Option<TileNumber>,
    share: Option<Percent<u8>>,
}

/// Who calls.
#[derive(Debug, Clone, Copy)]
pub struct Who {
    /// What it sees of the tiles.
    pub viewer: Viewer,
    /// Its number.
    pub actor: ActorId,
    /// The project its call is for.
    pub session: SessionId,
}

impl Who {
    /// Whether it is an agent or a script.
    pub fn is_agent(&self) -> bool {
        matches!(self.viewer, Viewer::Agent { .. })
    }

    /// Whether it sees what `tile` shows; not for one its window has not told.
    fn sees(&self, tiling: &Tiling, tile: TileNumber) -> bool {
        self.viewer == Viewer::Allowed || tiling.tile(tile).is_some_and(|here| self.viewer.sees(&here.seen))
    }
}

/// What a caller wants of the tiles.
#[derive(Debug, Clone, Copy)]
pub enum Wish<'a> {
    /// To do these steps.
    Steps(&'a [TileStepOwned]),
    /// To have the last run of an agent taken back.
    Undo,
}

/// What a call makes of a desk.
#[derive(Debug)]
pub struct Plan {
    /// The desk.
    pub desk: DeskKey,
    /// Its tiles now.
    pub before: Tiles,
    /// Its tiles then.
    pub after: Tiles,
    /// What it was before a tile was enlarged, once it is as `after`.
    pub enlarged: Option<Tiles>,
}

impl Plan {
    /// What `wish` of `who` makes of the tiles.
    ///
    /// # Errors
    ///
    /// Why it cannot be done.
    pub fn of(tiling: &Tiling, who: &Who, wish: Wish<'_>) -> Result<Self, TilesError> {
        match wish {
            Wish::Steps(steps) => Self::arranged(tiling, who, steps),
            Wish::Undo => Self::undone(tiling, who),
        }
    }

    fn arranged(tiling: &Tiling, who: &Who, steps: &[TileStepOwned]) -> Result<Self, TilesError> {
        let desk = desk_of(tiling, who, steps)?;
        let mut enlarged = tiling.enlarged(&desk.key).map(|enlarged| enlarged.before.clone());
        let mut after = desk.tiles.clone();
        after.arrange(steps, &mut enlarged)?;
        Ok(Self {
            desk: desk.key.clone(),
            before: desk.tiles.clone(),
            after,
            enlarged,
        })
    }

    fn undone(tiling: &Tiling, who: &Who) -> Result<Self, TilesError> {
        // the person takes back the last run wherever it was: its notice may stand over another project
        let is_theirs = |run: &&Run| !who.is_agent() || run.desk.session == who.session;
        let shown = tiling.runs.iter().filter(is_theirs).filter_map(|run| Some((run, tiling.desk(&run.desk)?)));
        let (run, desk) = shown.max_by_key(|(run, _)| run.last).ok_or(TilesError::Nothing)?;
        // an agent takes back its own; the person whatever an agent did, also when the tiles changed since
        if who.is_agent() && (run.actor != who.actor || !desk.tiles.is_like(&run.after)) {
            return Err(TilesError::Nothing);
        }
        let (before, enlarged) = &run.before;
        Ok(Self {
            desk: run.desk.clone(),
            before: desk.tiles.clone(),
            after: desk.tiles.put_back(before.clone()),
            enlarged: enlarged.as_ref().map(|enlarged| enlarged.before.clone()),
        })
    }

    /// Whether the person is asked before `who` does it.
    pub fn asks(&self, tiling: &Tiling, who: &Who) -> bool {
        let mut hidden = self.before.all().into_iter().filter(|tile| !who.sees(tiling, *tile));
        who.is_agent() && (self.desk.session != who.session || hidden.any(|tile| self.before.harm(&self.after, tile).is_some()))
    }

    /// Why it has to wait: the person has the tiles in hand, or a window has not told one yet.
    pub fn waits(&self, tiling: &Tiling) -> Option<TilesError> {
        let hands = tiling.desk(&self.desk).map(|desk| desk.hands).unwrap_or_default();
        if hands.is_dragging {
            return Some(TilesError::Dragging);
        }
        // a window that opens may take the keys from what the person types in, wherever that is
        let opens = self.after.windows.len() > self.before.windows.len();
        let is_typing = tiling.desks().any(|desk| desk.hands.typing.is_some());
        if hands.typing.is_some_and(|tile| self.before.moves(&self.after, tile)) || (opens && is_typing) {
            return Some(TilesError::Typing);
        }
        let is_told = self.before.all().into_iter().all(|tile| tiling.tile(tile).is_some());
        (!is_told).then_some(TilesError::Late)
    }

    /// What is kept of the enlarged tile once the desk is as `now`.
    pub(crate) fn left(&self, now: &Tiles) -> Option<Enlarged> {
        let before = self.enlarged.clone()?;
        Some(Enlarged { before, left: now.clone() })
    }
}

/// The desk of the tiles `steps` name; without any, the one of the caller's project that has an enlarged tile.
fn desk_of<'a>(tiling: &'a Tiling, who: &Who, steps: &[TileStepOwned]) -> Result<&'a Desk, TilesError> {
    let named: Vec<TileNumber> = steps.iter().flat_map(tiles_of).collect();
    let Some(first) = named.first() else {
        let mut own = tiling.desks().filter(|desk| desk.key.session == who.session);
        return own.find(|desk| tiling.enlarged(&desk.key).is_some()).ok_or(TilesError::Nothing);
    };
    let holding = |tile: TileNumber| {
        let mut desks = tiling.desks();
        desks.find(|desk| desk.tiles.all().contains(&tile)).ok_or(TilesError::UnknownTile)
    };
    let desk = holding(*first)?;
    for tile in named {
        if holding(tile)?.key != desk.key {
            return Err(TilesError::Apart);
        }
    }
    Ok(desk)
}

/// The tiles `step` names.
fn tiles_of(step: &TileStepOwned) -> Vec<TileNumber> {
    match step {
        TileStepOwned::Move { tile, at, .. } => vec![*tile, *at],
        TileStepOwned::Shares { shares } => shares.iter().map(|share| share.tile).collect(),
        TileStepOwned::Front(tile) | TileStepOwned::Enlarge(tile) | TileStepOwned::PopOut(tile) => vec![*tile],
        TileStepOwned::PutBack | TileStepOwned::Unknown(_) => Vec::new(),
    }
}

/// Whether [asks] decides on the call at `path`, which asks again when it runs (`sw_commands`).
pub fn is_checked(path: &str) -> bool {
    [ARRANGING, UNDOING, OPENING, CLOSING].contains(&path) || WHOLE.contains(&path)
}

/// Whether the call at `path`, one that [is_checked], asks the person whatever the policy allows; `args` are the bytes of
/// its arguments. One that cannot be told asks; one that cannot be done does not, and is refused as it runs.
pub fn asks(tiling: &Tiling, who: &Who, (path, args): (&str, &[u8])) -> bool {
    if !who.is_agent() {
        return false;
    }
    let is_planned = |wish: Wish<'_>| Plan::of(tiling, who, wish).is_ok_and(|plan| plan.asks(tiling, who));
    match path {
        _ if WHOLE.contains(&path) => whole_asks(tiling, who),
        ARRANGING => ArrangeArgsOwned::from_ww_bytes_owned(args).map_or(true, |args| is_planned(Wish::Steps(&args.steps))),
        UNDOING => is_planned(Wish::Undo),
        CLOSING => CloseArgsOwned::from_ww_bytes_owned(args).map_or(true, |args| closing_asks(tiling, who, &args.widget)),
        OPENING => OpenArgsOwned::from_ww_bytes_owned(args).map_or(true, |args| {
            let Some(at) = args.at else { return false };
            let goes = Goes {
                place: args.place.unwrap_or(WidgetPlace::Beside),
                at,
                share: args.share,
            };
            opening_asks(tiling, who, &goes)
        }),
        _ => false,
    }
}

/// Whether the person is asked before `who` reads or changes all tiles at once: one it does not see is open.
pub fn whole_asks(tiling: &Tiling, who: &Who) -> bool {
    who.is_agent() && tiling.tiles().any(|here| !who.viewer.sees(&here.seen))
}

/// The projects whose tiles show `widget`; none for one that no window told of.
pub fn projects_showing(tiling: &Tiling, widget: &WidgetRefOwned) -> Vec<SessionId> {
    let showing = tiling.tiles().filter(|here| here.widget.as_ref() == Some(widget));
    showing.filter_map(|here| here.seen.project).collect()
}

/// Whether the person is asked before `who` closes `widget`: a tile it does not see shows it. One that only other projects
/// show is not asked about: the close is refused as it runs.
pub fn closing_asks(tiling: &Tiling, who: &Who, widget: &WidgetRefOwned) -> bool {
    let projects = projects_showing(tiling, widget);
    let is_elsewhere = !projects.is_empty() && !projects.contains(&who.session);
    let mut showing = tiling.tiles().filter(|here| here.widget.as_ref() == Some(widget));
    who.is_agent() && !is_elsewhere && showing.any(|here| !who.viewer.sees(&here.seen))
}

/// The desk with a new tile where `goes` says, in the caller's project.
fn opened(tiling: &Tiling, who: &Who, goes: &Goes) -> Result<(Tiles, Tiles), TilesError> {
    /// No window numbers a tile so.
    const NEW: TileNumber = TileNumber(u32::MAX);
    let mut own = tiling.desks().filter(|desk| desk.key.session == who.session);
    let desk = own.find(|desk| desk.tiles.all().contains(&goes.at)).ok_or(TilesError::UnknownTile)?;
    let mut after = desk.tiles.clone();
    after.move_to(NEW, goes)?;
    Ok((desk.tiles.clone(), after))
}

/// Whether the person is asked before `who` opens a widget where `goes` says: it covers a tile the caller does not see.
pub fn opening_asks(tiling: &Tiling, who: &Who, goes: &Goes) -> bool {
    let harms = |(before, after): (Tiles, Tiles)| before.harm(&after, goes.at).is_some();
    who.is_agent() && !who.sees(tiling, goes.at) && opened(tiling, who, goes).is_ok_and(harms)
}

/// Refuses to open a widget where `goes` says when no tile there takes one.
///
/// # Errors
///
/// What is wrong with that place.
pub fn anchored(tiling: &Tiling, who: &Who, goes: &Goes) -> Result<(), LayoutError> {
    match opened(tiling, who, goes) {
        Ok(_) => Ok(()),
        Err(TilesError::TakesNoOther) => Err(LayoutError::TakesNoOther),
        Err(_) => Err(LayoutError::UnknownTile),
    }
}
