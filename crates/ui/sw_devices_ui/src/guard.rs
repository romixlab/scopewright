//! What a device does without the app, on its card (DEV-38): whether its outputs go to safe values by themselves, what
//! it did last, who has its levels armed, and the ping time and the choice of each level.
//!
//! A choice is a call of the device's own methods through the gate, as an agent's is. The device decides: its
//! refusal shows at the control and under the levels.

use crate::model::Shown;
use egui::Ui;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api::sw_api_types::RoleOwned;
use sw_device_panels::{DevicePanel, PanelApi, Place};
use sw_devices::{
    ARMED_MAX, Ages, Holder, LEVELS, LastWords, LevelChange, LevelNow, Lifecycle, NotRead, ProtectedLevel, Protection, Way, choose,
    forget_choices, last_words, level_name, lifecycle_item, time_from, time_in_force, time_text,
};
use sw_panels::{Failed, window_time};
use sw_tree::live::Link;
use sw_tree::typed::Device;
use ve_device::{Choice, PanelButton, State, TextEntry};
use ve_theme::props::notice;
use ve_theme::{Tip, Tone, UiExt as _};
use ww_lifecycle::{LastActionOwned, LevelChoiceOwned, PathId, StoreState, WithoutHost};
use ww_self::ApiBundleOwned;
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// The request that chooses for one level, whichever.
const CHOOSE: &str = "lifecycle.set_level";
/// The request that forgets every choice.
const FORGET: &str = "lifecycle.reset_levels";
/// Most levels with a choice, and most with a program, shown on a card; the rest is under a fold.
const SHOWN_MAX: usize = 4;
/// The width of a ping time's field.
const TIME_WIDTH_POINTS: f32 = 72.0;
/// The width of a level's name.
const NAME_WIDTH_POINTS: f32 = 110.0;
/// Most items named in the tooltip of an output without a safe value.
const NAMED_MAX: usize = 12;

/// How the age of the last action is kept true: each second while it is given in seconds, then twice a minute.
const AGES_FAST: Millis<u32> = Millis::new(1_000);
const AGES_SLOW: Millis<u32> = Millis::new(30_000);
const FAST_UNTIL: Millis<u64> = Millis::new(60_000);

/// What the API of an open device says, for its card.
#[derive(Debug, Clone)]
pub(crate) struct Says {
    pub(crate) protection: Protection,
    /// Where it tells what it did; `None` for a device that does not.
    pub(crate) lifecycle: Option<String>,
    /// The levels a program can arm, or hold on older firmware.
    pub(crate) levels: Vec<ProtectedLevel>,
    pub(crate) role: RoleOwned,
    pub(crate) model: Arc<ApiBundleOwned>,
}

impl Says {
    /// What the API `model` of the device connected as `role` says.
    pub(crate) fn of(role: &RoleOwned, model: Arc<ApiBundleOwned>) -> Self {
        Self {
            protection: sw_devices::protection(&model),
            lifecycle: sw_devices::lifecycle_path(&model),
            levels: sw_devices::protected_levels(&model),
            role: role.clone(),
            model,
        }
    }

    /// The path its card follows: that of its lifecycle level, or the whole device for one that has levels to arm and
    /// tells nothing more. `None` for a device with nothing to follow.
    fn followed(&self) -> Option<&str> {
        let armed = || self.levels.iter().any(|level| matches!(level.way, Way::Arming { .. })).then_some("");
        self.lifecycle.as_deref().or_else(armed)
    }
}

/// The mark of a card: whether the outputs of the device go to safe values by themselves. A device that needs nothing
/// has none.
pub(crate) fn mark(ui: &mut Ui, protection: &Protection) {
    let (word, about) = match protection {
        Protection::NotNeeded => return,
        Protection::Declared => (
            "can protect itself",
            "Its firmware says what each output does when the program that armed it is gone. A program arms it to have that, \
             or because the firmware requires it"
                .to_owned(),
        ),
        Protection::Partly(open) => ("partly protected", unsaid("Its firmware does not say what these do when the program is gone", open)),
        Protection::Nothing(open) => (
            "no protection declared",
            unsaid("Its outputs stay as they are when the program is gone: its firmware declares nothing for", open),
        ),
        Protection::TooOld => (
            "protection unknown",
            "Its firmware is too old to say what its outputs do when the program is gone. Newer firmware may say it".to_owned(),
        ),
    };
    ui.badge(word, Tone::Neutral, about);
}

/// `about`, then the items `open` of which nothing is said.
fn unsaid(about: &str, open: &[String]) -> String {
    let named = open.iter().take(NAMED_MAX).map(String::as_str).collect::<Vec<_>>().join(", ");
    let rest = open.len().saturating_sub(NAMED_MAX);
    // spirit-level: allow(ui-more-count) a tooltip, which cannot fold; it says where every one is listed
    let rest = if rest > 0 {
        format!(" and {rest} more, all in its API view")
    } else {
        String::new()
    };
    format!("{about}: {named}{rest}")
}

/// The parts of the cards that follow a device, by the hub's key.
#[derive(Default)]
pub(crate) struct Guards(BTreeMap<String, Guard>);

impl Guards {
    /// One part for each device of `shown` that tells what it does or has a level to arm, and none for any other. `make`
    /// gives the command API of a new one, on a caller of its own that asks the person; `None` while there is none.
    pub(crate) fn follow(&mut self, shown: &Shown, make: &dyn Fn() -> Option<PanelApi>) {
        self.0.retain(|key, guard| shown.says.get(key).is_some_and(|says| guard.is_of(says)));
        for (key, says) in &shown.says {
            let Some(path) = says.followed().filter(|_| !self.0.contains_key(key)) else {
                continue;
            };
            let Some(api) = make() else { continue };
            let place = Place { role: says.role.0.as_str().to_owned(), path: path.to_owned() };
            self.0.insert(key.clone(), Guard::new(api, place));
        }
    }

    /// The part of the device under `key`, whose API says `says`; nothing for one that tells nothing.
    pub(crate) fn ui(&mut self, ui: &mut Ui, key: &str, says: &Says) {
        if let Some(guard) = self.0.get_mut(key) {
            guard.ui(ui, says);
        }
    }
}

/// A control of a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The field of the ping time.
    Time,
    /// The button that goes back to the device's own time.
    OwnTime,
    /// The choice of what the level does without a program.
    WithoutHost,
}

/// What the person asked for, and at which control.
enum Ask {
    Change(Vec<PathId>, Part, LevelChange),
    /// A typed ping time that is none: nothing is sent.
    NoTime(Vec<PathId>, String),
    Forget,
}

/// One device's part.
struct Guard {
    place: Place,
    device: DevicePanel<Lifecycle>,
    /// Which of the last actions that came is shown, and when it came, on the window's clock: its age counts from there.
    seen: Option<(Count<Item, u32>, Millis<u64>)>,
    /// The same of each other property that tells an age, by its name.
    came: BTreeMap<String, (Count<Item, u32>, Millis<u64>)>,
    /// The level and the control of the last choice sent: its answer shows there, and at no other control.
    asked: Option<(Vec<PathId>, Part)>,
}

impl Guard {
    fn new(api: PanelApi, place: Place) -> Self {
        Self {
            device: DevicePanel::new(api, place.clone()),
            place,
            seen: None,
            came: BTreeMap::new(),
            asked: None,
        }
    }

    fn is_of(&self, says: &Says) -> bool {
        self.place.role == says.role.0.as_str() && says.followed() == Some(self.place.path.as_str())
    }

    fn ui(&mut self, ui: &mut Ui, says: &Says) {
        self.device.poll(ui.ctx());
        let mut asks = Vec::new();
        if says.lifecycle.is_some() {
            self.last_action(ui, &says.model);
        }
        self.holders(ui, says);
        if says.lifecycle.is_some() {
            self.levels(ui, &says.model, &mut asks);
        }
        for ask in asks {
            self.send(ask);
        }
        match self.device.last() {
            Some(Err(why)) => drop(notice(ui, Tone::Warn, why.as_str())),
            Some(Ok(done)) => drop(ui.muted_label(done.as_str())),
            None => {}
        }
        self.device.question(ui);
    }

    /// What the device did last, how long ago and why.
    fn last_action(&mut self, ui: &mut Ui, model: &ApiBundleOwned) {
        let now = window_time(ui.ctx());
        let last = match (&self.device.model().last, self.device.link()) {
            (Some(last), _) => last,
            (None, Link::Failed(why)) => {
                let why = format!("What it did last is not known: {why}");
                return drop(ui.muted_label(why));
            }
            // it comes with the next frames, or the firmware does not tell it
            (None, _) => return,
        };
        // two actions may read the same, so it is their number that tells a new one
        let number = self.device.model().actions;
        let came = self.seen.filter(|(seen, _)| *seen == number).map_or(now, |(_, came)| came);
        self.seen = Some((number, came));
        let since = now.saturating_sub(came);
        let LastWords { text, is_trouble } = last_words(last, since, model);
        let shown = ui
            .horizontal_wrapped(|ui| {
                if is_trouble {
                    ui.badge("look at it", Tone::Warn, "Not every output is known to be in its safe state");
                }
                ui.label(text)
            })
            .inner;
        Tip::new("Last action")
            .text("What the device did by itself last, also while this app was not running. The device counts the time")
            .show(shown);
        if matches!(last, LastActionOwned::Action { .. }) {
            keeps_age(ui, since);
        }
    }

    /// How long ago each value that tells an age came.
    fn ages(&mut self, now: Millis<u64>) -> Ages {
        let numbers = &self.device.model().came;
        // after a new connection the numbers start again, and so do the ages
        self.came.retain(|name, seen| numbers.get(name) == Some(&seen.0));
        for (name, number) in numbers {
            self.came.entry(name.clone()).or_insert((*number, now));
        }
        self.came.iter().map(|(name, (_, came))| (name.clone(), now.saturating_sub(*came))).collect()
    }

    /// Who has which level armed, or holds it; nothing on a firmware that has neither.
    fn holders(&mut self, ui: &mut Ui, says: &Says) {
        let ages = self.ages(window_time(ui.ctx()));
        let live = self.device.model();
        if live.holds.as_ref().is_some_and(Vec::is_empty) {
            let shown = ui.muted_label("No program has an output armed.");
            Tip::new("Armed levels")
                .text("A program that drives an output can arm it: when the program is gone, the output goes to its safe state")
                .show(shown);
        }
        let failed = if let Link::Failed(why) = self.device.link() {
            Some(why.as_str())
        } else {
            None
        };
        let not_read = NotRead { missing: self.device.all_missing().collect(), failed };
        let now = live.levels_now(&says.levels, &says.model, &not_read, &ages);
        if let Some(since) = ages.values().min_by_key(|since| since.get()).filter(|_| now.iter().any(|now| now.ago.is_some())) {
            keeps_age(ui, *since);
        }
        let (first, rest) = now.split_at(now.len().min(SHOWN_MAX));
        let list = |ui: &mut Ui, levels: &[LevelNow<'_>]| levels.iter().for_each(|now| holder(ui, &self.place.role, now));
        list(ui, first);
        if !rest.is_empty() {
            // spirit-level: allow(ui-more-count) the header of a fold that opens to every level
            let header = format!("{} more levels and who has them armed", rest.len());
            ve_basics::fold_rest(ui, ("guard-holds", &self.place.role), header, |ui| list(ui, rest));
        }
        if live.armed.len() >= ARMED_MAX {
            let shown = ui.muted_label(format!("Only the first {ARMED_MAX} levels are shown."));
            Tip::new("Levels")
                .text("This app follows no more levels of one device. Its API view has every one")
                .show(shown);
        }
    }

    /// The ping time and the choice of each level.
    fn levels(&self, ui: &mut Ui, model: &ApiBundleOwned, asks: &mut Vec<Ask>) {
        let Some(choices) = &self.device.model().choices else {
            return self.no_choices(ui);
        };
        if choices.levels.is_empty() {
            return;
        }
        let is_forgetting = self.device.is_waiting(FORGET).then_some("The choices of every level are being reset");
        let hold = is_forgetting.or(match choices.stored {
            StoreState::Loaded => None,
            StoreState::NotLoaded => Some("The firmware has not read its stored choices yet"),
            _ => Some("The device cannot read its stored choices: reset them first. Every level stops until then"),
        });
        let (first, rest) = choices.levels.split_at(choices.levels.len().min(SHOWN_MAX));
        for choice in first {
            self.level(ui, (choice, &level_name(model, &choice.level)), hold, asks);
        }
        if !rest.is_empty() {
            // spirit-level: allow(ui-more-count) the header of a fold that opens to every level
            let header = format!("{} more levels", rest.len());
            ve_basics::fold_rest(ui, ("guard-levels", &self.place.role), header, |ui| {
                for choice in rest {
                    self.level(ui, (choice, &level_name(model, &choice.level)), hold, asks);
                }
            });
        }
        let is_plain = choices.stored == StoreState::Loaded && choices.levels.iter().all(is_as_declared);
        let nothing = is_plain.then(|| "Every level is as the firmware declares it".to_owned());
        let about = "Forgets what was chosen for every level: each has the device's own ping time and stops without a program";
        let button = PanelButton::new("Reset the levels", about).state(self.device.held(FORGET, nothing));
        if ui.add(button).clicked() {
            asks.push(Ask::Forget);
        }
    }

    /// Says that this firmware lets nobody choose, once that is known.
    fn no_choices(&self, ui: &mut Ui) {
        if let Some(why) = self.device.missing(&lifecycle_item(&self.place.path, LEVELS)) {
            let shown = ui.muted_label("Its ping times are fixed.");
            Tip::new("Ping times").text(format!("They are those of its firmware: {why}")).show(shown);
        }
    }

    /// The ping time of one level and what it does without a program; `hold` says why neither can be set.
    fn level(&self, ui: &mut Ui, (choice, name): (&LevelChoiceOwned, &str), hold: Option<&str>, asks: &mut Vec<Ask>) {
        let state = |part| sw_device_panels::held_back(self.state_at(&choice.level, part), hold.map(str::to_owned));
        ui.push_id(name, |ui| {
            ve_device::row_with(ui, name, NAME_WIDTH_POINTS, |ui| {
                asks.extend(self.time(ui, (choice, name), state));
                asks.extend(without_host(ui, (choice, name), state(Part::WithoutHost)));
            });
        });
    }

    /// The ping time of one level: its field, and the way back to the device's own.
    fn time(&self, ui: &mut Ui, (choice, name): (&LevelChoiceOwned, &str), state: impl Fn(Part) -> State) -> Option<Ask> {
        let (own, max) = (time_text(choice.time_default), time_text(choice.time_max));
        let label = format!("Ping time of {name}");
        let least = choice.time_min.map(|min| format!("at least {} and ", time_text(min))).unwrap_or_default();
        let about = format!(
            "How long the device waits for a ping of the program that has it armed, from the next arming on: {least}at most {max}. \
             Type 500 ms or 2 s; empty for the device's own time, {own}"
        );
        let now = time_text(time_in_force(choice));
        let entry = TextEntry::new(&label, &about, &now).width(TIME_WIDTH_POINTS).state(state(Part::Time));
        let typed = entry.show(ui).wanted;
        let is_own = choice.time.is_none().then(|| format!("It has the device's own time, {own}"));
        let own_label = format!("Own time {own}");
        let back = PanelButton::new(&own_label, "Goes back to the ping time of the device's firmware");
        if ui.add(back.state(sw_device_panels::held_back(state(Part::OwnTime), is_own))).clicked() {
            return Some(Ask::Change(choice.level.clone(), Part::OwnTime, LevelChange::Time(None)));
        }
        let typed = typed?;
        if typed.trim().is_empty() {
            return Some(Ask::Change(choice.level.clone(), Part::Time, LevelChange::Time(None)));
        }
        Some(match time_from(&typed) {
            Ok(time) => Ask::Change(choice.level.clone(), Part::Time, LevelChange::Time(Some(time))),
            Err(why) => Ask::NoTime(choice.level.clone(), why.to_string()),
        })
    }

    /// The state of the control `part` of `level`: the answer to a choice shows at the control it was made with.
    fn state_at(&self, level: &[PathId], part: Part) -> State {
        let is_asked = self.asked.as_ref().is_some_and(|(at, asked)| at == level && *asked == part);
        if is_asked {
            self.device.state_of(CHOOSE)
        } else if self.device.is_waiting(CHOOSE) {
            State::not_now("Another choice is on its way to the device")
        } else {
            self.device.state()
        }
    }

    fn send(&mut self, ask: Ask) {
        if self.device.is_waiting(CHOOSE) || self.device.is_waiting(FORGET) {
            return;
        }
        match ask {
            Ask::Change(level, part, change) => {
                self.asked = Some((level.clone(), part));
                self.device.send(CHOOSE, |device| chosen(device, level, change));
            }
            Ask::NoTime(level, why) => {
                self.asked = Some((level, Part::Time));
                self.device.refuse(CHOOSE, &why);
            }
            Ask::Forget => {
                self.asked = None;
                self.device.send(FORGET, forgotten);
            }
        }
    }
}

/// Draws again before an age shown is no longer true, `since` it came.
fn keeps_age(ui: &Ui, since: Millis<u64>) {
    let every = if since < FAST_UNTIL { AGES_FAST } else { AGES_SLOW };
    ui.ctx().request_repaint_after(every.into());
}

/// Whether nobody chose anything for the level of `choice`.
fn is_as_declared(choice: &LevelChoiceOwned) -> bool {
    choice.time.is_none() && choice.without_host == WithoutHost::Stop
}

/// Who has one level of the device `role`, and under a level to arm what the device declares for it.
fn holder(ui: &mut Ui, role: &str, now: &LevelNow<'_>) {
    let LastWords { text, is_trouble } = now.words();
    let shown = ui
        .horizontal_wrapped(|ui| {
            if is_trouble {
                ui.badge("look at it", Tone::Warn, "Not every output is known to be in its safe state");
            }
            if matches!(now.holder, Holder::Program(_)) {
                ui.label(text)
            } else {
                ui.muted_label(text)
            }
        })
        .inner;
    Tip::new("Armed").text(holder_about(now)).show(shown);
    if let Some(level) = now.level.filter(|level| level.way != Way::Hold) {
        declared(ui, role, (level, &now.name));
    }
}

/// What the line of [holder] means.
fn holder_about(now: &LevelNow<'_>) -> String {
    match (&now.holder, now.time) {
        (Holder::Program(_), Some(time)) => {
            let time = time_text(time);
            format!("The program pings the device. Without a ping for {time}, the device acts as chosen below")
        }
        (Holder::Program(_), None) => "This program has the level. When its pings stop, the device writes the safe \
                                       values. The device does not tell the time this program asked for"
            .to_owned(),
        (Holder::Nobody, _) => "No program has taken this level. The line says how the last one ended, if one had it".to_owned(),
        (Holder::NotTold, _) => "The firmware leaves this out, so a program may have the level now. It still protects them as declared \
                                 below"
            .to_owned(),
        (Holder::NotRead, _) => "It comes with the next answer of the device".to_owned(),
        (Holder::Failed(_), _) => "A program may have the level now".to_owned(),
        (Holder::TooNew, _) => "A program may have the level now. A newer Scopewright may know what the device says".to_owned(),
    }
}

/// What the device declares for `level`, the element `name` of it: whether it needs a program, the time, and the safe
/// values under a fold.
fn declared(ui: &mut Ui, role: &str, (level, name): (&ProtectedLevel, &str)) {
    let header = format!("{name} {}", level.rule());
    let (header, _) = ve_basics::fold_rest(ui, ("guard-safe", role, name), header, |ui| {
        if level.safe.is_empty() {
            let shown = ui.muted_label("No safe value is declared.");
            Tip::new("Safe values").text("The outputs stay as they are when the program is gone").show(shown);
        }
        for output in &level.safe {
            let shown = ui.label(format!("{}: {}", output.name, output.values()));
            Tip::new("Safe value")
                .text("What the device writes to this output by itself, and when. It is written as in the API of the device")
                .show(shown);
        }
    });
    Tip::new("Protection").text(format!("{}. Click for the safe values", level.about())).show(header);
}

/// What a level does once the program that had it is gone.
fn without_host(ui: &mut Ui, (choice, name): (&LevelChoiceOwned, &str), state: State) -> Option<Ask> {
    let picked = match choice.without_host {
        WithoutHost::Stop => Some(0),
        WithoutHost::KeepGoing => Some(1),
        _ => None,
    };
    let label = format!("Without a program, {name}");
    let about = "What the level does once the program that has it armed is gone. It counts at once, for a level armed now too";
    let buttons = Choice::new(&label, about, picked).state(state).item("stop", "It goes to its safe state");
    let keep = "It keeps its outputs as they are, with no program in charge. The app asks before it sends this";
    let buttons = if choice.keep_going_allowed {
        buttons.item("keep going", keep)
    } else {
        buttons.item_off("keep going", "The author of the firmware does not allow this level to keep going")
    };
    let wanted = buttons.show(ui).wanted?;
    let without_host = if wanted == 1 { WithoutHost::KeepGoing } else { WithoutHost::Stop };
    Some(Ask::Change(choice.level.clone(), Part::WithoutHost, LevelChange::WithoutHost(without_host)))
}

async fn chosen(device: Device, level: Vec<PathId>, change: LevelChange) -> Result<String, Failed> {
    choose(&device, &level, change).await?;
    let done = match change {
        LevelChange::Time(Some(time)) => format!("The ping time is {} from the next arming on.", time_text(time)),
        LevelChange::Time(None) => "The ping time is the device's own from the next arming on.".to_owned(),
        LevelChange::WithoutHost(WithoutHost::KeepGoing) => "The level keeps going without a program.".to_owned(),
        LevelChange::WithoutHost(_) => "The level stops without a program.".to_owned(),
    };
    Ok(done)
}

async fn forgotten(device: Device) -> Result<String, Failed> {
    forget_choices(&device).await?;
    Ok("Every level is as the firmware declares it.".to_owned())
}
