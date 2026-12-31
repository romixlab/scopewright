//! What every part of the panel draws from, and what the panel remembers of the person's view.

use crate::delay::Delays;
use crate::lanes::Lanes;
use crate::model::{Ask, Key, Shown};
use crate::parts::Parts;
use crate::verdict::Heard;
use std::collections::{BTreeMap, BTreeSet};
use sw_api::sw_session_api::{InputInfoOwned, InputState, SourceInfoOwned};
use sw_settings::RecordSettings;

/// Why Set up is off while its input records.
const RECORDS: &str = "The input records now: stop it first. A change counts from the next recording on";

/// Why Record waits for the answer of the last command.
pub(crate) const BUSY: &str = "A command of this panel is on its way";
/// Why Stop waits for the answer of the last one.
pub(crate) const STOPS: &str = "A stop is on its way";

/// What the wide view remembers between two frames, beside the selection.
#[derive(Debug, Default)]
pub(crate) struct Wide {
    /// The inputs in the order the wide view listed them last: where the selection goes when its input is gone.
    pub(crate) order: Vec<Key>,
    /// Whether the list is drawn beside the large level now.
    pub(crate) beside: bool,
    /// The input a way in opened, until its row is drawn and scrolled into view.
    pub(crate) bring: Option<Key>,
}

impl Wide {
    /// Whether the list is drawn beside the large level now: a row then leaves its set-up out, which stands there.
    pub(crate) const fn beside(&self) -> bool {
        self.beside
    }

    /// Notes that a way in selected `input`: its row scrolls into view, and it keeps the selection until it is listed,
    /// also when the list held it before.
    pub(crate) fn opened(&mut self, input: Key) {
        self.order.clear();
        self.bring = Some(input);
    }
}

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
    /// The inputs whose Preview is on. Off again once the panel is hidden and once the input's device is disconnected.
    pub(crate) previews: BTreeSet<Key>,
    /// The inputs whose program did not give them up to a recording, while it has them.
    pub(crate) refused: BTreeSet<Key>,
    /// What was heard of each input since the panel follows it.
    pub(crate) heard: BTreeMap<Key, Heard>,
    /// The lanes of the averages, and the live values they are drawn from.
    pub(crate) lanes: Lanes,
    /// What the wide view keeps beside the selection.
    pub(crate) wide: Wide,
    /// The name typed in the frame, sent apart from what the frame asks: leaving the field and a click are one frame.
    pub(crate) renamed: Option<Ask>,
}

impl View {
    /// Whether the panel listens to the input of `info`: to a sound card only while its Preview is on, and while it
    /// records, unless its device was closed meanwhile (REC-13); to an input of a dongle by itself.
    pub(crate) fn hears(&self, shown: &Shown, info: &InputInfoOwned) -> bool {
        if crate::inputs::is_camera(&info.source) {
            // it has no level, and nothing but a click opens it
            return false;
        }
        let records = || shown.records(&info.source) && !shown.is_closed(info.source.role.0.as_str());
        !info.listens_when_asked || self.previews.contains(&Key::of(&info.source)) || records()
    }

    /// Takes the ticks off the inputs that are not on their devices: they cannot be ticked until the device is
    /// connected again.
    pub(crate) fn untick_lacking(&mut self, shown: &Shown) {
        let lacking = shown.lacking();
        self.ticked.retain(|key| !lacking.contains(key));
    }

    /// Takes what the read `shown` tells after `before`: a device that was disconnected in between is not listened to
    /// until its Preview is turned on again, and a program that let go of an input is no longer in the way.
    pub(crate) fn follow(&mut self, before: Option<&Shown>, shown: &Shown) {
        let was_open = |role: &str| before.is_some_and(|before| before.is_open(role));
        self.previews.retain(|key| !(was_open(&key.role) && shown.is_closed(&key.role)));
        let is_held = |key: &Key| shown.inputs.get(key).is_some_and(|info| info.state == InputState::Held);
        self.refused.retain(is_held);
    }
}

/// One frame of the panel, as every part draws from it.
pub(crate) struct Drawn<'a> {
    /// What the session told last.
    pub(crate) shown: &'a Shown,
    /// How far each input is behind.
    pub(crate) delays: &'a Delays,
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

    /// Where `source` stands as the list tells it to this panel: an input only others listen to has no level here.
    pub(crate) fn listed(&self, source: &SourceInfoOwned) -> Option<InputState> {
        let info = self.shown.input(&source.source)?;
        let is_others = info.state == InputState::Listening && !self.view.hears(self.shown, info);
        Some(if is_others { InputState::Closed } else { info.state })
    }
}
