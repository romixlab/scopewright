//! The row that a view of a robot shows on the timelines while its button is on.

use super::RobotRow;
use crate::model::Model;
use std::sync::Arc;
use sw_commands::Commands;
use sw_panels::Home;
use sw_timeline_ui::GivenLane;

/// The row of one view, and what it was last told of.
pub(crate) struct ShownRow {
    row: RobotRow,
    /// `None` where the timelines have too many such lanes.
    lane: Option<Arc<GivenLane>>,
    /// How often the files and the tracks had changed.
    seen: (u64, u64),
}

/// Why no row can be shown from the window of `home`; `None` where one can.
pub(crate) fn why_not(home: &Home) -> Option<&'static str> {
    home.render_state()
        .is_none()
        .then_some("This window draws without a GPU, which the small pictures need")
}

/// Has the timelines show the robot of `model` in `slot` if it `is_wanted`, and draws anew what changed.
pub(crate) fn follow(slot: &mut Option<Result<ShownRow, String>>, (home, commands): (&Home, &Commands), model: &Model, is_wanted: bool) {
    if !is_wanted {
        *slot = None;
        return;
    }
    // without a robot there is nothing to draw yet, and a window without a GPU says so at its button
    let Some((ctx, state)) = home.ctx().zip(home.render_state()).filter(|_| model.built().is_some()) else {
        return;
    };
    let shown = slot.get_or_insert_with(|| {
        let after = model.rows().iter().find_map(|row| row.lanes.first()).map(|lane| lane.track);
        let row = RobotRow::new((&ctx, state), commands, (model.name(), after)).map_err(|why| why.to_string())?;
        let lane = row.give(&ctx, commands);
        Ok(ShownRow { row, lane, seen: model.changes() })
    });
    let Ok(shown) = shown else { return };
    let (files, tracks) = model.changes();
    if shown.seen.0 != files {
        shown.row.files_changed();
    }
    if shown.seen.1 != tracks {
        shown.row.tracks_changed();
    }
    shown.seen = (files, tracks);
}

impl ShownRow {
    /// Why the timelines do not have it, in words.
    pub(crate) fn failed(slot: Option<&Result<Self, String>>) -> Option<String> {
        match slot? {
            Ok(shown) if shown.lane.is_some() => None,
            Ok(_) => Some("The row is not shown: the timelines have as many lanes of robots as they take".to_owned()),
            Err(why) => Some(format!("The row is not shown: {why}")),
        }
    }
}
