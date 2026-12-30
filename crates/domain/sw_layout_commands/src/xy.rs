//! `layouts.set_xy_tube`, `set_xy_grid`, `set_xy_screen` and `set_xy_selection` (TL-262): how the open XY views of a pair
//! draw it. A view keeps its look itself, so that its project saves it; a command leaves what it wants with each view of the pair, which takes it
//! before its next frame.

use crate::Commands;
use crate::process::Process;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::TrackPair;
use sw_layouts_api::{LayoutError, XyGrid, XyModulation, XyScreen, XyTube};
use sw_session_api::ChangeKind;
use sw_session_host::calls::invalid;
use sw_session_host::lock::locked;
use wire_weaver::call::CallError;
use ww_si::Percent;

/// A grid or a glass at its whole strength.
const FULL: u8 = 100;

/// What the commands since the last look want of an XY view; `None` for what stays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XyWanted {
    /// What it draws its path as.
    pub tube: Option<XyTube>,
    /// The grid under the path and its strength, at most 100 %.
    pub grid: Option<(XyGrid, Percent<u8>)>,
    /// The ground under the path and the strength of its glass, at most 100 %.
    pub screen: Option<(XyScreen, Percent<u8>)>,
    /// Whether the timeline's selection is outlined on the path.
    pub selection: Option<bool>,
}

impl XyWanted {
    /// Wants what `later` does, and what it leaves as it is.
    fn add(&mut self, later: Self) {
        self.tube = later.tube.or(self.tube);
        self.grid = later.grid.or(self.grid);
        self.screen = later.screen.or(self.screen);
        self.selection = later.selection.or(self.selection);
    }
}

/// An open XY view as the commands reach it: the view holds it for as long as it is open ([Commands::xy_view]).
#[derive(Debug)]
pub struct XyViewLink {
    pair: TrackPair,
    wanted: Mutex<XyWanted>,
}

impl XyViewLink {
    /// What the commands since the last call want of the view.
    pub fn take(&self) -> XyWanted {
        std::mem::take(&mut *locked(&self.wanted))
    }
}

/// The open XY views of the process.
#[derive(Default)]
pub(crate) struct XyViews {
    open: Vec<Weak<XyViewLink>>,
    /// What is wanted of the views the layout holds and the window has not opened yet.
    early: Vec<(TrackPair, XyWanted)>,
}

impl Commands {
    /// Makes a view of `pair` known to the commands for as long as it holds the link.
    pub fn xy_view(&self, pair: TrackPair) -> Arc<XyViewLink> {
        let mut views = locked(&self.process.xy_views);
        let early = views.early.iter().position(|(of, _)| *of == pair).map(|at| views.early.remove(at).1);
        let link = Arc::new(XyViewLink { pair, wanted: Mutex::new(early.unwrap_or_default()) });
        views.open.retain(|view| view.strong_count() > 0);
        views.open.push(Arc::downgrade(&link));
        link
    }
}

/// Draws the views of `pair` as `tube` does.
pub(crate) fn set_tube(process: &Process, pair: TrackPair, tube: XyTube) -> Result<(), CallError<LayoutError>> {
    if matches!(tube, XyTube::Unknown(_)) {
        return Err(invalid(1, "a tube of a later version"));
    }
    want(process, pair, XyWanted { tube: Some(tube), ..XyWanted::default() })
}

/// Draws `grid` under the path of the views of `pair`, `strength` strong.
pub(crate) fn set_grid(process: &Process, pair: TrackPair, grid: XyGrid, strength: Percent<u8>) -> Result<(), CallError<LayoutError>> {
    if matches!(grid, XyGrid::Unknown(_) | XyGrid::Constellation { modulation: XyModulation::Unknown(_) }) {
        return Err(invalid(1, "a grid of a later version"));
    }
    if strength.get() > FULL {
        return Err(invalid(2, "a grid is at most 100 % strong"));
    }
    let grid = Some((grid, strength));
    want(process, pair, XyWanted { grid, ..XyWanted::default() })
}

/// Draws the views of `pair` on `screen`, its glass `glass` strong.
pub(crate) fn set_screen(process: &Process, pair: TrackPair, screen: XyScreen, glass: Percent<u8>) -> Result<(), CallError<LayoutError>> {
    if matches!(screen, XyScreen::Unknown(_)) {
        return Err(invalid(1, "a screen of a later version"));
    }
    if glass.get() > FULL {
        return Err(invalid(2, "glass is at most 100 % strong"));
    }
    let screen = Some((screen, glass));
    want(process, pair, XyWanted { screen, ..XyWanted::default() })
}

/// Shows the selection's outline on the views of `pair`, or hides it.
pub(crate) fn set_selection(process: &Process, pair: TrackPair, shown: bool) -> Result<(), CallError<LayoutError>> {
    let selection = Some(shown);
    want(process, pair, XyWanted { selection, ..XyWanted::default() })
}

/// Leaves `wanted` with every open view of `pair`, or for the one the layout holds until the window opens it.
fn want(process: &Process, pair: TrackPair, wanted: XyWanted) -> Result<(), CallError<LayoutError>> {
    // Read first: the layout's lock ends before the views' is taken.
    let held = crate::layouts::xy_pairs(process);
    let mut views = locked(&process.xy_views);
    let open = views.open.iter().filter_map(Weak::upgrade).filter(|view| view.pair == pair);
    let open: Vec<_> = open.collect();
    views.early.retain(|(of, _)| held.contains(of));
    if open.is_empty() {
        if !held.contains(&pair) {
            return Err(CallError::Api(LayoutError::UnknownWidget));
        }
        match views.early.iter_mut().find(|(of, _)| *of == pair) {
            Some((_, early)) => early.add(wanted),
            None => views.early.push((pair, wanted)),
        }
    }
    drop(views);
    for view in open {
        locked(&view.wanted).add(wanted);
    }
    process.note(ChangeKind::Layout);
    Ok(())
}
