//! The search for the largest error (FILE-35): it runs as a command of the API, off the window's thread, and puts the playhead to
//! what it found. To let go of it stops it.

use crate::model::answer;
use sw_api::Caller;
use sw_api::sw_poses_api::Poses as _;
use sw_api::sw_view_api::View as _;
use sw_api_types::CursorId;
use sw_panels::{Api, Failed};
use sw_poses_api::WorstSearchOwned;
use ve_basics::calls::im_promise::Promise;

/// Which joints the largest error is searched of: an angle and a length do not compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Among {
    Turning,
    Sliding,
}

impl Among {
    /// Both, each with its button and what its joints do.
    pub(crate) const ALL: [(Self, &'static str, &'static str); 2] = [
        (Self::Turning, "Largest angle error", "turns"),
        (Self::Sliding, "Largest length error", "slides"),
    ];
}

/// The one search of a view.
#[derive(Default)]
pub(crate) struct Worst {
    /// Whether it found a moment and put the playhead there.
    searching: Option<Promise<bool, Failed>>,
    /// What came of the last one, where it put the playhead nowhere.
    pub(crate) said: Option<String>,
}

impl Worst {
    /// Takes what the search found.
    pub(crate) fn follow(&mut self) {
        match answer(&mut self.searching) {
            Some(Ok(true)) => self.said = None,
            Some(Ok(false)) => self.said = Some("No joint has both values anywhere in the range that was searched.".to_owned()),
            Some(Err(why)) => self.said = Some(format!("The largest error was not found: {why}")),
            None => {}
        }
    }

    pub(crate) const fn is_searching(&self) -> bool {
        self.searching.is_some()
    }

    /// Searches as `search` says and puts the playhead to the largest error `among` those joints.
    pub(crate) fn start(&mut self, api: &Api, (among, search): (Among, WorstSearchOwned)) {
        self.said = None;
        self.searching = Some(sw_panels::spawn(api, "poses.worst", move |caller| jump(caller, among, search)));
    }

    /// Stops the search: the playhead stays where it is.
    pub(crate) fn stop(&mut self) {
        // the call is dropped with its promise, and the search looks for that between two samples
        self.searching = None;
    }
}

async fn jump(caller: Caller, among: Among, search: WorstSearchOwned) -> Result<bool, Failed> {
    let found = caller.poses().worst(&caller.cx(), search).await.map_err(Failed::from)?;
    let moment = match among {
        Among::Turning => found.turning,
        Among::Sliding => found.sliding,
    };
    let Some(moment) = moment else { return Ok(false) };
    let put = caller.view().set_cursor(&caller.cx(), CursorId::Playhead, Some(moment.at)).await;
    put.map_err(Failed::from)?;
    Ok(true)
}
