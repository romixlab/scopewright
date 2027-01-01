//! Scripts that wait for an item of a recording (SCR-15): what an entry waits for, the entry of a lane's menu that puts one,
//! the sign on the head of the lane it is of, and the form for both ([form]).

mod form;

pub(crate) use form::{Around, Form, Went};

use crate::armed;
use crate::left::{Ask, Left, Shared, lock};
use crate::look::{Look, Told};
use crate::menu::{self, find, of_one};
use crate::stretch;
use egui::{RichText, ScrollArea, Ui, WidgetInfo};
use eventfull_timeline::widget::LaneAction;
use serde_json::{Map, Value, json};
use std::fmt::Write as _;
use sw_api_types::{EntryRef, TrackId};
use sw_capture::eventfull_store::LaneTrack;
use sw_script_api::{EntryPasses, EntryRuns, ScriptEntryInfoOwned, ScriptEntryStateOwned};
use sw_script_track::ACTS_PER_MINUTE;
use ve_theme::{Tip, Tokens};
use ww_si::Count;
use ww_si::units::Item;

/// The entry of a lane's menu that opens the form.
pub const ON_ITEM: &str = "When an item matches…";
/// The button of the form that puts the entry on the timeline.
pub const WAIT_FOR_IT: &str = "Wait for it";
/// What the lane's menu reports for it.
pub(crate) const ON_ITEM_ID: &str = "script.on_item";
/// Why the lane of a project that is compared has no such entry.
const COMPARED: &str = "It is of another project, which is only compared here";
/// Why a lane that no recording fills has none.
const NOT_RECORDED: &str = "Nothing records this lane. Choose the lane of a source or of a decoder";
/// What the settings of an entry call the track, the condition and the limit.
const TRACK: &str = "track";
const FILTER: &str = "filter";
const PER_MINUTE: &str = "per_minute";
/// The width of the sign on a head, in points: it holds the longest [sign_word], so nothing on the head moves.
const SIGN_PX: f32 = 62.0;
/// The room between the sign's text and its edge, in points.
const SIGN_PAD: egui::Vec2 = egui::vec2(2.0, 0.0);
/// The tallest the sign's menu grows before it scrolls, in points.
const MENU_PX: f32 = 320.0;

/// What an entry waits for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Waits {
    pub(crate) track: TrackId,
    /// As a lane takes it.
    pub(crate) filter: String,
    /// At most so many matches a minute start the script; `None` for the first of a recording alone.
    pub(crate) per_minute: Option<Count<Item, u64>>,
    /// What else the settings hold, for the script.
    rest: Map<String, Value>,
}

impl Waits {
    /// What `entry` waits for; `None` for one that waits for no item.
    pub(crate) fn of(entry: &ScriptEntryInfoOwned) -> Option<Self> {
        if entry.when.runs != EntryRuns::OnItem {
            return None;
        }
        let Self { rest: mut settings, .. } = Self::new(TrackId(0)).with_rest(entry);
        let track = settings.remove(TRACK)?.as_u64()?;
        let filter = settings.remove(FILTER)?.as_str()?.to_owned();
        let per_minute = settings.remove(PER_MINUTE).and_then(|value| value.as_u64()).map_or(ACTS_PER_MINUTE, Count::new);
        Some(Self {
            track: TrackId(track),
            filter,
            per_minute: (entry.when.passes != EntryPasses::Once).then_some(per_minute),
            rest: settings,
        })
    }

    pub(crate) fn new(track: TrackId) -> Self {
        Self { track, filter: String::new(), per_minute: None, rest: Map::new() }
    }

    /// With what the settings of `entry` hold, which stays in them: its script may read it.
    pub(crate) fn with_rest(mut self, entry: &ScriptEntryInfoOwned) -> Self {
        if let Ok(Value::Object(settings)) = serde_json::from_str(entry.settings.as_str()) {
            self.rest = settings;
        }
        self
    }

    /// The settings of an entry that waits so.
    pub(crate) fn settings(&self) -> String {
        let mut settings = self.rest.clone();
        settings.insert(TRACK.to_owned(), json!(self.track.0));
        settings.insert(FILTER.to_owned(), json!(self.filter));
        if let Some(per_minute) = self.per_minute {
            settings.insert(PER_MINUTE.to_owned(), json!(per_minute.get()));
        }
        Value::Object(settings).to_string()
    }

    pub(crate) const fn passes(&self) -> EntryPasses {
        match self.per_minute {
            Some(_) => EntryPasses::Each,
            None => EntryPasses::Once,
        }
    }

    /// How often it starts its script, for a sentence.
    pub(crate) fn how_often(&self) -> String {
        match self.per_minute {
            Some(per_minute) => format!("at most {} times a minute", per_minute.get()),
            None => "once in a recording".to_owned(),
        }
    }
}

/// The entries of `entries` that wait for an item, each with the track it is of.
pub(crate) fn waiting(entries: &[ScriptEntryInfoOwned]) -> Vec<(TrackId, EntryRef)> {
    entries.iter().filter_map(|entry| Some((Waits::of(entry)?.track, entry.entry))).collect()
}

/// The entry of the menu of `lane` that opens the form.
pub(crate) fn offered(left: &Left, lane: LaneTrack) -> LaneAction {
    let is_recorded = left.recorded.iter().any(|(track, _)| *track == lane.track);
    let off = match left.no_scripts {
        Some(why) => Some(why),
        None if lane.project.is_some() => Some(COMPARED),
        None => (!is_recorded).then_some(NOT_RECORDED),
    };
    LaneAction {
        id: ON_ITEM_ID.to_owned(),
        label: ON_ITEM.to_owned(),
        hover: "Marks an item of this lane, tells you, stops the recording or runs a script, as soon as one matches a condition while \
                you record"
            .to_owned(),
        off: off.map(str::to_owned),
        ..LaneAction::default()
    }
}

/// The signs on the heads of the lanes whose items a script waits for.
#[derive(Clone, Default)]
pub struct OnHeads(Shared);

impl OnHeads {
    pub(crate) const fn new(shared: Shared) -> Self {
        Self(shared)
    }

    /// Whether no head has one.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        lock(&self.0).waiting.is_empty()
    }

    /// Adds the sign of `lane` to `ui`, the row of its head: whether its scripts are armed and how often they fired. A click opens
    /// the menu of each, with its switch.
    pub fn show(&self, lane: LaneTrack, ui: &mut Ui) {
        if lane.project.is_some() {
            return;
        }
        let (entries, told) = {
            let left = lock(&self.0);
            let Some(list) = left.list.clone() else { return };
            let of_lane = left.waiting.iter().filter(|(track, _)| *track == lane.track);
            let entries: Vec<_> = of_lane.filter_map(|(_, entry)| find(&list.entries, *entry).cloned()).collect();
            let told = Told {
                switch: list.switch,
                checks: None,
                is_agreed: left.is_agreed,
                records: left.records,
            };
            (entries, told)
        };
        if !entries.is_empty() {
            self.sign(ui, &entries, told);
        }
    }

    fn sign(&self, ui: &mut Ui, entries: &[ScriptEntryInfoOwned], told: Told<'_>) {
        let (word, look) = sign_word(entries, told);
        let text = RichText::new(format!("{} {word}", look.icon())).small();
        let tokens = Tokens::of_ui(ui);
        let colors = &tokens.colors;
        let text = match look {
            Look::Warns => text.color(colors.warn),
            Look::Fails => text.color(colors.crit),
            Look::Live => text.color(colors.good),
            _ => text,
        };
        let kept = std::mem::replace(&mut ui.spacing_mut().button_padding, SIGN_PAD);
        let size = egui::vec2(SIGN_PX, ui.available_height().min(ui.spacing().interact_size.y));
        let button = egui::Button::new(text).truncate().min_size(size);
        let (sign, menu) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
            ui.spacing_mut().button_padding = kept;
            self.menu(ui, entries)
        });
        ui.spacing_mut().button_padding = kept;
        let label = format!("Waits for an item: {word}");
        sign.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, label.as_str()));
        Tip::new("Waits for an item").text(tip(entries, told)).show(sign);
        if let Some(asked) = menu.and_then(|menu| menu.inner) {
            lock(&self.0).ask = Some(asked);
            ui.ctx().request_repaint();
        }
    }

    /// The menu of each of `entries`; what the person chose.
    fn menu(&self, ui: &mut Ui, entries: &[ScriptEntryInfoOwned]) -> Option<Ask> {
        let (no_scripts, report) = {
            let left = lock(&self.0);
            (left.no_scripts, left.report.clone())
        };
        let no_run = |entry: &ScriptEntryInfoOwned| no_scripts.or_else(|| stretch::no_run(entry, report.as_deref()));
        let asked = ScrollArea::vertical().max_height(MENU_PX).show(ui, |ui| {
            let mut asked = None;
            for (nth, entry) in entries.iter().enumerate() {
                if nth > 0 {
                    ui.separator();
                }
                ui.push_id(entry.entry, |ui| {
                    ui.strong(title(entry));
                    asked = asked.take().or(condition(ui, entry)).or(of_one(ui, entry, &no_run as menu::NoRun<'_>));
                });
            }
            asked
        });
        if asked.inner.is_some() {
            ui.close();
        }
        asked.inner
    }
}

/// The entry that opens the form of `entry`.
fn condition(ui: &mut Ui, entry: &ScriptEntryInfoOwned) -> Option<Ask> {
    let label = "Change the condition…";
    let change = Tip::new(label)
        .text("Opens the form with what it waits for and what it does")
        .show(ui.button(label));
    change.clicked().then_some(Ask::Wait(entry.entry))
}

/// What `entry` is called on a head: its script and its condition.
fn title(entry: &ScriptEntryInfoOwned) -> String {
    let name = crate::flags::name(entry);
    Waits::of(entry).map_or_else(|| name.to_string(), |waits| format!("{name}, {}", waits.filter))
}

/// How the scripts of a head stand in a word or two, which fit there, and how that looks: the one that needs a person first.
fn sign_word(entries: &[ScriptEntryInfoOwned], told: Told<'_>) -> (String, Look) {
    let looks: Vec<Look> = entries.iter().filter_map(|entry| armed::word(entry, told)).map(|(_, look)| look).collect();
    if looks.contains(&Look::Fails) {
        return ("failed".to_owned(), Look::Fails);
    }
    if entries.iter().any(|entry| armed::waits_for_yes(entry, told)) {
        return ("your yes?".to_owned(), Look::Warns);
    }
    let (mut is_armed, mut fired) = (false, 0_u64); // spirit-level: allow(C0036) a sum for a text
    for entry in entries {
        if let ScriptEntryStateOwned::Watching { is_on, fired: times, .. } = &entry.state {
            is_armed |= *is_on;
            fired += u64::from(times.get());
        }
    }
    let look = match (is_armed, looks.contains(&Look::Warns)) {
        (_, true) => Look::Warns,
        (true, false) => Look::Live,
        (false, false) => Look::Quiet,
    };
    let is_off = |entry: &ScriptEntryInfoOwned| armed::word(entry, told).is_some_and(|(word, _)| word == "off");
    let word = match (is_armed, fired) {
        (true, 0) => "armed".to_owned(),
        (true, fired) => format!("fired {fired}\u{d7}"),
        (false, _) if entries.iter().all(is_off) => "off".to_owned(),
        (false, _) => "next time".to_owned(),
    };
    (word, look)
}

/// What the tooltip of a sign says: each entry with its condition, how it stands and why.
fn tip(entries: &[ScriptEntryInfoOwned], told: Told<'_>) -> String {
    let mut text = String::new();
    for entry in entries {
        let (word, _) = told.word(entry);
        let how_often = Waits::of(entry).as_ref().map(Waits::how_often).unwrap_or_default();
        // writing to a text does not fail
        writeln!(text, "{}, {how_often}: {word}.", title(entry)).ok();
        if let Some(why) = told.why(entry) {
            writeln!(text, "{why}.").ok();
        }
    }
    text.push_str("A click opens the menu, with the switch of each.");
    text
}

#[cfg(test)]
mod tests {
    use super::{Waits, sign_word, waiting};
    use crate::flags::tests::{at, entry};
    use crate::look::{Look, Told};
    use sw_api_types::TrackId;
    use sw_script_api::{EntriesSwitch, EntryPasses, EntryPlace, EntryRuns, ScriptEntryInfoOwned, ScriptEntryStateOwned};
    use ww_api::prelude::MaxLen;
    use ww_si::{Count, Millis};

    const AGREED: Told<'static> = Told {
        switch: EntriesSwitch::On,
        checks: None,
        is_agreed: Some(true),
        records: true,
    };

    fn waiter(settings: &str, passes: EntryPasses) -> ScriptEntryInfoOwned {
        let mut entry = entry(EntryPlace::Moment(at(0)));
        (entry.when.runs, entry.when.passes) = (EntryRuns::OnItem, passes);
        entry.settings = MaxLen::new(settings.to_owned()).expect("short");
        entry
    }

    fn watching(is_on: bool, fired: u32) -> ScriptEntryInfoOwned {
        let mut entry = waiter(r#"{"track": 7, "filter": "error"}"#, EntryPasses::Once);
        entry.state = ScriptEntryStateOwned::Watching {
            is_on,
            fired: Count::new(fired),
            left_out: Count::new(0),
            behind: Millis::new(0),
            missed: Count::new(0),
            trouble: None,
        };
        entry
    }

    #[test]
    fn the_settings_go_through_the_form_and_keep_what_is_the_scripts() {
        let entry = waiter(r#"{"track": 7, "filter": "id == 3", "per_minute": 4, "level": "1 V"}"#, EntryPasses::Each);
        let waits = Waits::of(&entry).expect("it waits");
        assert_eq!((waits.track, waits.filter.as_str()), (TrackId(7), "id == 3"));
        assert_eq!(waits.how_often(), "at most 4 times a minute");
        let again = Waits::of(&waiter(&waits.settings(), waits.passes())).expect("it waits");
        assert_eq!(again, waits);
        assert!(waits.settings().contains("1 V"), "{}", waits.settings());
    }

    #[test]
    fn an_entry_that_waits_for_no_item_is_of_no_lane() {
        let mut other = waiter(r#"{"track": 7, "filter": "error"}"#, EntryPasses::Once);
        assert_eq!(waiting(&[other.clone()]), [(TrackId(7), other.entry)]);
        other.when.runs = EntryRuns::WhileRecording;
        assert!(waiting(&[other, waiter("", EntryPasses::Once)]).is_empty());
    }

    #[test]
    fn a_head_says_armed_and_how_often_all_of_its_lane_fired() {
        assert_eq!(sign_word(&[watching(true, 0)], AGREED), ("armed".to_owned(), Look::Live));
        assert_eq!(sign_word(&[watching(true, 2), watching(true, 1)], AGREED).0, "fired 3\u{d7}");
        assert_eq!(sign_word(&[watching(false, 2)], AGREED), ("next time".to_owned(), Look::Quiet));
        let mut off = watching(false, 0);
        off.is_on = false;
        assert_eq!(sign_word(&[off], AGREED).0, "off");
        let unseen = Told { is_agreed: Some(false), ..AGREED };
        assert_eq!(sign_word(&[watching(false, 0)], unseen), ("your yes?".to_owned(), Look::Warns));
    }
}
