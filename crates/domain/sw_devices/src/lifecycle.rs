//! What a device did to protect itself, who has its levels armed, and what a person chose for them (DEV-38): the state
//! behind the device's card, and its words.

use crate::levels::{ARM_STATE, ARMED_MAX, armed_mounts};
use crate::protection::{lifecycle_path, protected_levels};
use core::fmt;
use std::collections::BTreeMap;
use sw_tree::Path;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::{CallError, Error};
use wire_weaver::ww_api::prelude::UNib32;
use ww_arming::ArmState;
use ww_arming::Steps;
use ww_lifecycle::{
    ChoiceError, Event, HoldTime, LastActionOwned, LevelChoiceOwned, LevelChoicesOwned, OpenHoldOwned, Outcome, PathId, ValueCount,
    WithoutHost,
};
use ww_self::{ApiBundleOwned, ApiItemKindOwned};
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// The property with the last action.
pub const LAST_ACTION: &str = "last_action";
/// The property with the holds open now, which a device may leave out.
pub const OPEN_HOLDS: &str = "open_holds";
/// The property with what counts for each level, which a device may leave out.
pub const LEVELS: &str = "levels";
/// The method that chooses both parts for a level at once.
const SET_LEVEL: &str = "set_level";
/// The methods that choose one part each, which older firmware lacks.
const SET_TIME: &str = "set_time";
const STOP_WITHOUT_HOST: &str = "stop_without_host";
const KEEP_GOING_WITHOUT_HOST: &str = "keep_going_without_host";
/// The method that forgets every choice.
const RESET_LEVELS: &str = "reset_levels";

/// Each change of the properties at most this often.
const CHANGES_EVERY: Millis<u32> = Millis::new(100);

/// What a device says of its levels that a program can hold or arm; each part is empty until its first value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lifecycle {
    /// What it did last.
    pub last: Option<LastActionOwned>,
    /// How many last actions came, so one that reads as the one before is still new.
    pub actions: Count<Item, u32>,
    /// Who has which level now: a held one, and an armed one too where the device tells of its levels in one place.
    pub holds: Option<Vec<OpenHoldOwned>>,
    /// What counts for each level.
    pub choices: Option<LevelChoicesOwned>,
    /// Who has each level that is armed through `ww_arming::Arming`, by the name of its `state`, at most [ARMED_MAX].
    pub armed: BTreeMap<String, ArmState>,
    /// How many values came of each property that tells an age, by its name: of the open holds and of each `state`. One that
    /// reads as the one before is still new, and its age counts from there.
    pub came: BTreeMap<String, Count<Item, u32>>,
}

/// How long ago the last value of each property came, by its name: what the device tells of an age counts on from there.
pub type Ages = BTreeMap<String, Millis<u64>>;

/// The age `ago` a device told, `since` that came.
pub(crate) fn aged(ago: HoldTime, since: Millis<u64>) -> Millis<u64> {
    since.saturating_add(Millis::new(u64::from(ago.get().0)))
}

impl Model for Lifecycle {
    async fn plan(device: &Device) -> Result<Plan, Error> {
        let mut plan = Plan::new();
        if lifecycle_path(device.bundle()).as_deref() == Some(device.path()) {
            plan = plan.follow(device.path(), &[LAST_ACTION, OPEN_HOLDS, LEVELS], CHANGES_EVERY);
        }
        for mount in armed_mounts(device, &protected_levels(device.bundle())).await? {
            plan = plan.follow(&mount, &[ARM_STATE], CHANGES_EVERY);
        }
        Ok(plan)
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        let is_known = |lifecycle: &Self| lifecycle.armed.contains_key(&value.name) || lifecycle.armed.len() < ARMED_MAX;
        let name = value.name.rsplit('.').next().unwrap_or_default();
        match name {
            LAST_ACTION => {
                self.last = Some(value.read()?);
                self.actions = Count::new(self.actions.get().wrapping_add(1));
            }
            OPEN_HOLDS => {
                self.holds = Some(value.read()?);
                self.counts(&value.name);
            }
            LEVELS => self.choices = Some(value.read()?),
            ARM_STATE if is_known(self) => {
                self.armed.insert(value.name.clone(), value.read()?);
                self.counts(&value.name);
            }
            _ => {}
        }
        Ok(())
    }
}

impl Lifecycle {
    /// Notes that a value of the property `name` came.
    fn counts(&mut self, name: &str) {
        let came = self.came.entry(name.to_owned()).or_default();
        *came = Count::new(came.get().wrapping_add(1));
    }
}

/// One change of what a person chose for a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelChange {
    /// How long the device waits for a ping; `None` for the device's own time.
    Time(Option<HoldTime>),
    /// What the level does once its program is lost.
    WithoutHost(WithoutHost),
}

/// Whether the lifecycle level at `level` of `model`, by its ids, has a method for each part of a choice. A device with
/// older firmware takes both parts at once.
pub fn chooses_apart(model: &ApiBundleOwned, level: &[u32]) -> bool {
    let chain = model.item_chain(level).unwrap_or_default();
    let Some((item, _)) = chain.last() else { return false };
    let ApiItemKindOwned::Trait { omitted, .. } = &item.kind else {
        return false;
    };
    let Ok(items) = item.get_as_level(model).map(|level| &level.items) else {
        return false;
    };
    let omitted = omitted.as_deref().unwrap_or_default();
    let has = |name: &str| items.iter().any(|item| item.ident == name && !omitted.contains(&item.id));
    [SET_TIME, STOP_WITHOUT_HOST, KEEP_GOING_WITHOUT_HOST].into_iter().all(has)
}

/// Makes `change` to the level `level` of the device whose [Lifecycle] stands at `device`'s path. A device that takes both
/// parts of a choice at once gets the other one as it is now: an agent or another program may have changed it.
///
/// # Errors
///
/// [CallError::Api] with the device's reason when it refuses, the other variants when a call failed on its way.
pub async fn choose(device: &Device, level: &[PathId], change: LevelChange) -> Result<(), CallError<ChoiceError>> {
    let ids = Path::parse(device.path(), device.bundle()).map(|path| path.wire());
    if ids.is_ok_and(|ids| chooses_apart(device.bundle(), &ids)) {
        return choose_apart(device, level.to_vec(), change).await;
    }
    let now: LevelChoicesOwned = device.read(&item(device, LEVELS)).await?;
    let of = now
        .levels
        .iter()
        .find(|choice| choice.level == level)
        .ok_or(CallError::Api(ChoiceError::NoSuchLevel))?;
    let (time, without_host) = match change {
        LevelChange::Time(time) => (time, of.without_host),
        LevelChange::WithoutHost(without_host) => (of.time, without_host),
    };
    device
        .ask::<_, (), ChoiceError>(&item(device, SET_LEVEL), &(level.to_vec(), time, without_host))
        .await
}

/// Makes `change` alone, through the method for it.
async fn choose_apart(device: &Device, level: Vec<PathId>, change: LevelChange) -> Result<(), CallError<ChoiceError>> {
    let name = match change {
        LevelChange::Time(time) => return device.ask::<_, (), ChoiceError>(&item(device, SET_TIME), &(level, time)).await,
        LevelChange::WithoutHost(WithoutHost::KeepGoing) => KEEP_GOING_WITHOUT_HOST,
        LevelChange::WithoutHost(_) => STOP_WITHOUT_HOST,
    };
    device.ask::<_, (), ChoiceError>(&item(device, name), &level).await
}

/// Forgets what was chosen for every level of the device whose [Lifecycle] stands at `device`'s path.
///
/// # Errors
///
/// The refusal of the gate or of the device.
pub async fn forget_choices(device: &Device) -> Result<(), Error> {
    device.call::<_, ()>(&item(device, RESET_LEVELS), &()).await
}

/// The full name of the item `name` beside the lifecycle level of `device`.
fn item(device: &Device, name: &str) -> String {
    lifecycle_item(device.path(), name)
}

/// The full name of the item `name` of the lifecycle level at `path`: `lifecycle.levels`.
pub fn lifecycle_item(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}.{name}")
    }
}

/// The level of the ids `level` by name in `model`: `supply[0]`. The ids themselves where the model has none; "the
/// whole device" for no id.
pub fn level_name(model: &ApiBundleOwned, level: &[PathId]) -> String {
    let ids: Vec<u32> = level.iter().map(|id| id.get().0).collect();
    if ids.is_empty() {
        return "the whole device".to_owned();
    }
    let Some(chain) = model.item_chain(&ids) else {
        return format!("level {ids:?}");
    };
    let names = chain.iter().map(|(item, index)| match index {
        Some(index) => format!("{}[{index}]", item.ident),
        None => item.ident.clone(),
    });
    names.collect::<Vec<_>>().join(".")
}

/// The last action in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastWords {
    /// `supply[0] went to its safe state 3 min ago: Scopewright was lost.`
    pub text: String,
    /// Something in it did not go as declared.
    pub is_trouble: bool,
}

/// `last` in words, `since` it was received, its level named by `model`.
pub fn last_words(last: &LastActionOwned, since: Millis<u64>, model: &ApiBundleOwned) -> LastWords {
    let LastActionOwned::Action { event, level, who, ago, outcome, failed } = last else {
        let text = match last {
            LastActionOwned::NothingSinceStart => "It did nothing by itself since it started.",
            _ => "It did something this app is too old to name.",
        };
        return LastWords { text: text.to_owned(), is_trouble: false };
    };
    let end = End {
        went: Went::of(outcome),
        why: Some(*event),
        who: who.clone(),
        steps: match outcome {
            Outcome::StepFailed => Steps::Failed,
            Outcome::StepLate => Steps::Late,
            _ => Steps::Fine,
        },
        failed: *failed,
    };
    end.words(&capital(&level_name(model, level)), Some(aged(*ago, since)))
}

/// How the arming of a level ended, or its hold on older firmware.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    /// What the outputs of the level did.
    pub went: Went,
    /// Why; `None` for a reason of firmware newer than this app that says nothing more.
    pub why: Option<Event>,
    /// The program that had the level; empty when none had, or it gave no name.
    pub who: String,
    /// What came of the steps before the safe values, such as a ramp down.
    pub steps: Steps,
    /// How many safe values the device could not write.
    pub failed: ValueCount,
}

/// What the outputs of a level did when nobody had it any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Went {
    /// They are on the way to their safe values.
    Acting,
    /// They have their safe values, but for those that failed.
    Safe,
    /// They stayed as they were.
    Kept,
    /// This app is too old to name it.
    Unknown,
}

impl Went {
    fn of(outcome: &Outcome) -> Self {
        match outcome {
            Outcome::Acting => Self::Acting,
            Outcome::Done | Outcome::StepFailed | Outcome::StepLate => Self::Safe,
            Outcome::Kept => Self::Kept,
            _ => Self::Unknown,
        }
    }

    fn words(self) -> &'static str {
        match self {
            Self::Acting => "is on its way to its safe state",
            Self::Safe => "went to its safe state",
            Self::Kept => "kept its outputs as they were",
            Self::Unknown => "did something this app is too old to name",
        }
    }
}

impl End {
    /// The end of `subject`, `age` ago where the device tells it.
    pub(crate) fn words(&self, subject: &str, age: Option<Millis<u64>>) -> LastWords {
        let begun = if self.went == Went::Acting { ", begun" } else { "" };
        let when = age.map(|age| format!("{begun} {}", ago_words(age))).unwrap_or_default();
        let why = self.why.map(|why| format!(": {}", event_words(&why, &self.who))).unwrap_or_default();
        let (steps, failed) = (steps_words(self.steps), self.failed.get().0);
        let text = format!("{subject} {}{when}{why}.{steps}{}", self.went.words(), unwritten_words(failed));
        LastWords { text, is_trouble: failed > 0 || self.steps != Steps::Fine }
    }
}

/// What went wrong with the steps before the safe values, if anything did.
fn steps_words(steps: Steps) -> &'static str {
    match steps {
        Steps::Fine => "",
        Steps::Failed => " A step on the way failed.",
        Steps::Late => " Its steps took longer than they may.",
        _ => " Its steps ended in a way this app is too old to name.",
    }
}

/// Why a level acted, `who` having had it.
fn event_words(event: &Event, who: &str) -> String {
    let who = if who.is_empty() { "the program that had it" } else { who };
    match event {
        Event::Closed => format!("{who} disarmed it"),
        Event::Lost => format!("{who} was lost"),
        Event::TimeOver => format!("{who} gave no ping in time"),
        Event::Stopped => format!("a person disarmed it, not {who}"),
        Event::Left => format!("{who} left it so"),
        Event::GoingDown => "the device was going down".to_owned(),
        Event::Start => "the device started".to_owned(),
        _ => "for a reason this app is too old to name".to_owned(),
    }
}

/// How many safe values were not written, if any.
fn unwritten_words(failed: u32) -> String {
    match failed {
        0 => String::new(),
        1 => " 1 safe value could not be written.".to_owned(),
        many => format!(" {many} safe values could not be written."),
    }
}

/// `text` with a capital first letter where it is words, not the name of a level.
pub(crate) fn capital(text: &str) -> String {
    text.strip_prefix("the ").map_or_else(|| text.to_owned(), |rest| format!("The {rest}"))
}

/// How long ago `age` is: "12 s ago", "5 min ago", "3 h ago", "2 days ago".
pub fn ago_words(age: Millis<u64>) -> String {
    // spirit-level: allow(exact-units-in-bodies) the digits of an age, each unit cut to whole ones
    let secs = age.get() / 1_000;
    match secs {
        0 => "just now".to_owned(),
        1..60 => format!("{secs} s ago"),
        60..3_600 => format!("{} min ago", secs / 60),
        3_600..172_800 => format!("{} h ago", secs / 3_600),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// `time` as a person writes it: "500 ms", "2 s", "1.5 s".
pub fn time_text(time: HoldTime) -> String {
    let ms = time.get().0;
    // spirit-level: allow(exact-units-in-bodies) the digits of the time: whole seconds and the exact rest, nothing rounded
    let (secs, rest) = (ms / 1_000, ms % 1_000);
    match (secs, rest) {
        (0, _) => format!("{ms} ms"),
        (_, 0) => format!("{secs} s"),
        _ => format!("{secs}.{} s", format!("{rest:03}").trim_end_matches('0')),
    }
}

/// Why a typed ping time is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimeTextError {
    /// No unit follows the number.
    NoUnit(String),
    /// It is no number of milliseconds.
    NotATime(String),
}

impl fmt::Display for TimeTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoUnit(text) => write!(f, "\"{text}\" has no unit: type 500 ms or 2 s"),
            Self::NotATime(text) => write!(f, "\"{text}\" is no time: type 500 ms or 2 s, to the millisecond"),
        }
    }
}

impl core::error::Error for TimeTextError {}

/// The ping time a person typed as `text`: "500 ms", "1.5 s". The device alone says whether it takes it.
///
/// # Errors
///
/// [TimeTextError] when it is no number of whole milliseconds with its unit.
pub fn time_from(text: &str) -> Result<HoldTime, TimeTextError> {
    let text = text.trim();
    let not_a_time = || TimeTextError::NotATime(text.to_owned());
    let ms = if let Some(ms) = text.strip_suffix("ms") {
        whole(ms.trim()).ok_or_else(not_a_time)?
    } else if let Some(secs) = text.strip_suffix('s') {
        millis_of(secs.trim()).ok_or_else(not_a_time)?
    } else if text.parse::<f64>().is_ok() {
        return Err(TimeTextError::NoUnit(text.to_owned()));
    } else {
        return Err(not_a_time());
    };
    Ok(HoldTime::new(UNib32(ms)))
}

/// The milliseconds of the decimal number of seconds `secs`, exactly.
fn millis_of(secs: &str) -> Option<u32> {
    let (secs, part) = secs.split_once('.').unwrap_or((secs, "0"));
    if part.is_empty() || part.len() > 3 {
        return None;
    }
    whole(secs)?.checked_mul(1_000)?.checked_add(whole(&format!("{part:0<3}"))?)
}

/// The number `digits` writes in digits alone; none with a sign, and none too large.
fn whole(digits: &str) -> Option<u32> {
    let is_number = digits.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| digits.parse().ok()).flatten()
}

/// The ping time in force for `choice`: the person's, or else the device's own.
pub fn time_in_force(choice: &LevelChoiceOwned) -> HoldTime {
    choice.time.unwrap_or(choice.time_default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_fake_device::{FakeBench, action, path_ids};
    use wire_weaver::by_path::ByPath as _;

    fn model() -> std::sync::Arc<ApiBundleOwned> {
        FakeBench::new().api().expect("the fake describes itself")
    }

    /// `last` in words, received 500 ms ago.
    fn words(last: &LastActionOwned) -> LastWords {
        last_words(last, Millis::new(500), &model())
    }

    #[test]
    fn a_level_has_the_name_of_its_path() {
        let model = model();
        let [supply, motor] = FakeBench::levels(&model);
        assert_eq!(level_name(&model, &supply), "supply[1]");
        assert_eq!(level_name(&model, &motor), "motor");
        assert_eq!(level_name(&model, &[]), "the whole device");
        assert_eq!(level_name(&model, &path_ids(&[99, 3])), "level [99, 3]", "of a level the model lacks");
    }

    #[test]
    fn the_last_action_says_what_when_and_why() {
        let [supply, _] = FakeBench::levels(&model());
        assert_eq!(words(&LastActionOwned::NothingSinceStart).text, "It did nothing by itself since it started.");
        let lost = action((Event::Lost, &supply), "Scopewright", Outcome::Done);
        assert_eq!(
            words(&lost),
            LastWords {
                text: "supply[1] went to its safe state 3 min ago: Scopewright was lost.".to_owned(),
                is_trouble: false,
            }
        );
        let kept = action((Event::Lost, &supply), "", Outcome::Kept);
        assert_eq!(
            words(&kept).text,
            "supply[1] kept its outputs as they were 3 min ago: the program that had it was lost."
        );
        let whole = action((Event::GoingDown, &[]), "", Outcome::Done);
        assert_eq!(words(&whole).text, "The whole device went to its safe state 3 min ago: the device was going down.");
    }

    #[test]
    fn what_went_wrong_is_trouble() {
        let [_, motor] = FakeBench::levels(&model());
        let mut late = action((Event::Closed, &motor), "ramp", Outcome::StepLate);
        assert!(words(&late).is_trouble);
        if let LastActionOwned::Action { failed, .. } = &mut late {
            *failed = ww_lifecycle::ValueCount::new(UNib32(2));
        }
        let told = words(&late).text;
        assert!(told.ends_with("Its steps took longer than they may. 2 safe values could not be written."), "{told}");
    }

    #[test]
    fn an_age_has_one_unit() {
        let ago = |secs: u64| ago_words(Millis::new(secs * 1_000));
        let said = [0, 1, 59, 60, 3_599, 3_600, 172_799, 172_800].map(ago);
        assert_eq!(
            said,
            [
                "just now",
                "1 s ago",
                "59 s ago",
                "1 min ago",
                "59 min ago",
                "1 h ago",
                "47 h ago",
                "2 days ago"
            ]
        );
    }

    #[test]
    fn a_hold_time_reads_back_as_it_is_written() {
        for (text, ms) in [("500 ms", 500), ("2 s", 2_000), ("1.5 s", 1_500), ("1.005 s", 1_005)] {
            let time = time_from(text).expect(text);
            assert_eq!(time.get().0, ms, "{text}");
            assert_eq!(time_text(time), text);
        }
        assert_eq!(time_from(" 0.5s ").expect("half a second").get().0, 500);
    }

    #[test]
    fn a_text_that_is_no_hold_time_says_why() {
        assert_eq!(time_from("2"), Err(TimeTextError::NoUnit("2".to_owned())));
        for text in ["", "s", "-1 s", "1.0005 s", "1.5 ms", "4294968 s", "two s", "1e3 ms"] {
            assert_eq!(time_from(text), Err(TimeTextError::NotATime(text.to_owned())), "{text}");
        }
    }

    #[test]
    fn a_value_goes_to_its_part_and_a_missing_group_leaves_its_part_empty() {
        let mut state = Lifecycle::default();
        let value = Value::of("lifecycle.last_action", None, &LastActionOwned::NothingSinceStart).expect("it encodes");
        state.take(&value).expect("it is read");
        assert_eq!(state.last, Some(LastActionOwned::NothingSinceStart));
        assert_eq!((&state.holds, &state.choices), (&None, &None));
        state.take(&value).expect("it is read");
        assert_eq!(state.actions, Count::new(2), "the same again is a new one");
        let holds = Value::of("lifecycle.open_holds", None, &Vec::<OpenHoldOwned>::new()).expect("it encodes");
        state.take(&holds).expect("it is read");
        state.take(&holds).expect("it is read");
        assert_eq!(state.came.get("lifecycle.open_holds"), Some(&Count::new(2)), "its age starts again");
    }
}
