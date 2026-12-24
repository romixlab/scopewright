//! What every part of the panel draws from, and what the panel remembers of the person's view.

use crate::model::{Ask, Key, Shown};
use crate::parts::Parts;
use crate::verdict::Heard;
use crate::wide::Wide;
use std::collections::{BTreeMap, BTreeSet};
use sw_api::sw_session_api::SourceInfoOwned;
use sw_settings::RecordSettings;

/// Why Set up is off while its input records.
const RECORDS: &str = "The input records now: stop it first. A change counts from the next recording on";

/// What the panel remembers between two frames, beside what it read.
#[derive(Debug, Default)]
pub(crate) struct View {
    /// The inputs ticked for the common Record button; kept while their device is away.
    pub(crate) ticked: BTreeSet<Key>,
    /// The input the wide view shows large, and the one a way in opened.
    pub(crate) selected: Option<Key>,
    /// The roles of the devices folded in the list.
    pub(crate) folded: BTreeSet<String>,
    /// The inputs whose Set up is open.
    pub(crate) set_up: BTreeSet<Key>,
    /// The inputs whose Technical details are open.
    pub(crate) details: BTreeSet<Key>,
    /// The inputs the person takes from the program that uses them.
    pub(crate) take_over: BTreeSet<Key>,
    /// What was heard of each input since the panel follows it.
    pub(crate) heard: BTreeMap<Key, Heard>,
    /// What the wide view keeps beside the selection.
    pub(crate) wide: Wide,
    /// The name typed in the frame, sent apart from what the frame asks: leaving the field and a click are one frame.
    pub(crate) renamed: Option<Ask>,
}

/// One frame of the panel, as every part draws from it.
pub(crate) struct Drawn<'a> {
    /// What the session told last.
    pub(crate) shown: &'a Shown,
    /// What the person ticked, folded and opened.
    pub(crate) view: &'a mut View,
    /// What each kind of input adds.
    pub(crate) parts: &'a mut Parts,
    /// The settings of the loudness zone and of the peak's hold.
    pub(crate) settings: RecordSettings,
    /// Whether a command of the panel is on its way: Record waits for it.
    pub(crate) busy: bool,
    /// Whether a Stop is on its way: the next one waits for it. No other command holds a Stop up.
    pub(crate) stopping: bool,
}

impl Drawn<'_> {
    /// Why nothing of the set-up of `source` changes now.
    pub(crate) fn off(&self, source: &SourceInfoOwned) -> Option<&'static str> {
        self.shown.records(&source.source).then_some(RECORDS)
    }
}
