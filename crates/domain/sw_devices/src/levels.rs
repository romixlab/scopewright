//! The levels of a device that a program has to watch (DEV-38): what the device's API declares for each, and who has it
//! now. A program holds such a level through the protocol, or arms it through the trait `ww_arming::Arming`; a device
//! uses one of the two ways, and both read the same here.
//!
//! Nothing here can arm, ping or disarm a level, and the id of an arming is in nothing the device tells.

use crate::lifecycle::{End, LastWords, Lifecycle, Went, capital, level_name, time_text};
use core::fmt::Write as _;
use sw_tree::Path;
use sw_tree::typed::Device;
use wire_weaver::call::Error;
use ww_arming::{ArmState, EndRecord, Ended};
use ww_lifecycle::{Event, HoldTime, OpenHoldOwned, PathId};
use ww_self::{ApiBundleOwned, HoldDecl, SafeDeclOwned, SafeEvent};

/// The property of `ww_arming::Arming` with who has the level, which a device may leave out.
pub(crate) const ARM_STATE: &str = "state";
/// Most levels of an API that are looked at.
pub const PROTECTED_MAX: usize = 64;
/// Most armed levels whose state is followed, each element of an array counted.
pub const ARMED_MAX: usize = 64;

/// A level that a program can hold or arm, as the device's API declares it.
#[derive(Debug, Clone, PartialEq)]
pub struct ProtectedLevel {
    /// Its path by name, for every element of an array at once: `axis[]`. Empty for the whole device.
    pub(crate) pattern: String,
    /// The same path by ids, without indices.
    ids: Path,
    /// How a program takes it.
    pub way: Way,
    /// The device moves nothing on it without a program.
    pub is_required: bool,
    /// How long the device waits for a sign of life of the program, when it asks for no other time.
    pub time: HoldTime,
    /// The longest time a program may ask for.
    pub time_max: HoldTime,
    /// What the device writes once nobody has the level.
    pub safe: Vec<SafeOutput>,
}

/// How a program takes a level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Way {
    /// It holds the level, through requests of the protocol.
    Hold,
    /// It arms the level through `ww_arming::Arming`, mounted in it.
    Arming {
        /// The path of the trait by ids, without indices.
        mount: Path,
        /// The same path by name: `axis[].arming`.
        named: String,
        /// The firmware serves the trait's `state`, so the device tells who has the level.
        tells: bool,
    },
}

/// The safe values of one output.
#[derive(Debug, Clone, PartialEq)]
pub struct SafeOutput {
    /// Its name inside the level: `enabled`.
    pub name: String,
    declared: SafeDeclOwned,
}

impl SafeOutput {
    /// The output `named` of the level `level`, both by their path.
    pub(crate) fn new(level: &str, named: &str, declared: SafeDeclOwned) -> Self {
        let inside = named.strip_prefix(level).unwrap_or(named);
        Self {
            name: inside.strip_prefix('.').unwrap_or(inside).to_owned(),
            declared,
        }
    }

    /// Its values with their events, as the API writes them: `false` where each event writes the same, or
    /// `0 when the program is lost, 10 when the program is done`.
    pub fn values(&self) -> String {
        let at = |event| self.declared.at(event);
        let (lost, closed, down) = (at(SafeEvent::Lost), at(SafeEvent::Closed), at(SafeEvent::GoingDown));
        let mut said: Vec<String> = Vec::new();
        match lost {
            Some(value) if closed == lost && down == lost => said.push(value.to_owned()),
            _ => {
                let events = [
                    (lost, "when the program is lost"),
                    (closed, "when the program is done"),
                    (down, "before the device restarts"),
                ];
                said.extend(events.iter().filter_map(|(value, when)| Some(format!("{} {when}", (*value)?))));
            }
        }
        match at(SafeEvent::Start) {
            // one value for every event
            start @ Some(_) if start == lost && said.len() == 1 => {}
            Some(value) => said.push(format!("{value} when the device starts")),
            None => said.push("nothing is written when the device starts".to_owned()),
        }
        said.join(", ")
    }
}

impl ProtectedLevel {
    pub(crate) fn new(pattern: &str, ids: Path, hold: HoldDecl) -> Self {
        Self {
            pattern: pattern.to_owned(),
            ids,
            way: Way::Hold,
            is_required: hold.required,
            time: hold.time,
            time_max: hold.longest(),
            safe: Vec::new(),
        }
    }

    /// Its name: `motor`, `axis[]` for every element of an array.
    pub fn name(&self) -> &str {
        if self.pattern.is_empty() {
            "the whole device"
        } else {
            &self.pattern
        }
    }

    /// Whether a program has to have it, and how long the device waits, in a few words: `needs a program, 500 ms`.
    pub fn rule(&self) -> String {
        let needs = if self.is_required {
            "needs a program"
        } else {
            "works without a program too"
        };
        format!("{needs}, {}", time_text(self.time))
    }

    /// [Self::rule] in full sentences.
    pub fn about(&self) -> String {
        let mut about = if self.is_required {
            "The device moves nothing here until a program takes this level. ".to_owned()
        } else {
            "This level works without a program too. Once a program takes it, the device watches the program. ".to_owned()
        };
        let time = time_text(self.time);
        // writing into a String cannot fail
        write!(about, "Without a sign of life of the program for {time} the outputs go to their safe values").ok();
        if self.time_max.get().0 > self.time.get().0 {
            write!(about, "; a program may ask for up to {}", time_text(self.time_max)).ok();
        }
        about
    }
}

/// Who has a level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holder {
    /// No program.
    Nobody,
    /// The program of this name, which may be empty.
    Program(String),
    /// The device does not tell: its firmware leaves that out.
    NotTold,
    /// Nothing came yet.
    NotRead,
    /// It could not be read, with the reason.
    Failed(String),
    /// The device says something this app is too old to name.
    TooNew,
}

/// Why who has a level could not be read.
#[derive(Debug, Clone, Default)]
pub struct NotRead<'a> {
    /// The properties that cannot be had, each with the reason.
    pub missing: Vec<(&'a str, &'a str)>,
    /// Why the device could not be followed at all.
    pub failed: Option<&'a str>,
}

/// One level now: the same answer for a level that is held and for one that is armed.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelNow<'a> {
    /// Its name: `axis[1]`; `axis[]` where its elements are not known.
    pub name: String,
    /// Who has it.
    pub holder: Holder,
    /// How long the device waits for a sign of life, where it tells what this program asked for.
    pub time: Option<HoldTime>,
    /// How the last hold or arming ended, where the device tells it for this level.
    pub end: Option<End>,
    /// What the device's API declares for it.
    pub level: Option<&'a ProtectedLevel>,
}

impl LevelNow<'_> {
    /// Who has it, and how that ended last: `motor is held by ramp test, 2 s`.
    pub fn words(&self) -> LastWords {
        let name = &self.name;
        let text = match &self.holder {
            Holder::Program(who) => {
                let who = if who.is_empty() { "a program without a name" } else { who };
                let time = self.time.map(|time| format!(", {}", time_text(time))).unwrap_or_default();
                format!("{} is held by {who}{time}", capital(name))
            }
            Holder::NotTold => format!("The device does not tell who holds {name}."),
            Holder::NotRead => format!("Who holds {name} is not read yet."),
            Holder::Failed(why) => format!("Who holds {name} is not known: {why}"),
            Holder::TooNew => format!("Who holds {name} is not known: this app is too old for what the device says."),
            Holder::Nobody => return self.nobody(),
        };
        LastWords { text, is_trouble: false }
    }

    /// The words of a level that no program has.
    fn nobody(&self) -> LastWords {
        let mut text = format!("No program holds {}.", self.name);
        // after a start that went as declared there is nothing to tell
        let told = self.end.as_ref().filter(|end| !end.is_plain_start());
        let end = told.map(|end| end.words("It", None, ""));
        if let Some(end) = &end {
            text.push(' ');
            text.push_str(&end.text);
        }
        LastWords { text, is_trouble: end.is_some_and(|end| end.is_trouble) }
    }
}

impl End {
    /// The end `end` of the arming of the program `by`.
    fn of_arming(by: &str, end: &EndRecord) -> Self {
        let why = event_of(end.why);
        let went = match (end.kept, why, end.done) {
            (true, ..) => Went::Kept,
            (false, None, _) => Went::Unknown,
            (false, Some(_), false) => Went::Acting,
            (false, Some(_), true) => Went::Safe,
        };
        Self { went, why, who: by.to_owned(), failed: end.failed }
    }

    /// Whether the device started and wrote every value it was to write then.
    fn is_plain_start(&self) -> bool {
        self.why == Some(Event::Start) && self.went == Went::Safe && self.failed.get().0 == 0
    }
}

impl Lifecycle {
    /// Who has which of `levels`: every open hold, and every level that is armed through `ww_arming::Arming`, held or
    /// not. `not_read` says what could not be read.
    pub fn levels_now<'a>(&self, levels: &'a [ProtectedLevel], model: &ApiBundleOwned, not_read: &NotRead<'_>) -> Vec<LevelNow<'a>> {
        let holds = self.holds.iter().flatten().map(|hold| open_hold(hold, levels, model));
        let armed = levels.iter().flat_map(|level| self.armed_now(level, model, not_read));
        holds.chain(armed).collect()
    }

    /// The elements of `level`, or the level itself, where it is armed through the trait; none for one that is held.
    fn armed_now<'a>(&self, level: &'a ProtectedLevel, model: &ApiBundleOwned, not_read: &NotRead<'_>) -> Vec<LevelNow<'a>> {
        let Way::Arming { mount, tells, .. } = &level.way else {
            return Vec::new();
        };
        if !tells {
            return vec![unknown(level, Holder::NotTold)];
        }
        let states = self.armed.iter().filter_map(|(name, state)| {
            let (holder, time, end) = told(state);
            element(name, mount, model).map(|at| (at, holder, time, end))
        });
        let missing = not_read.missing.iter().filter(|(name, _)| !self.armed.contains_key(*name));
        let missing = missing.filter_map(|(name, why)| {
            let at = element(name, mount, model)?;
            Some((at, Holder::Failed((*why).to_owned()), None, None))
        });
        let mut found: Vec<_> = states.chain(missing).collect();
        if found.is_empty() {
            let holder = not_read.failed.map_or(Holder::NotRead, |why| Holder::Failed(why.to_owned()));
            return vec![unknown(level, holder)];
        }
        found.sort_by_key(|(at, ..)| at.wire());
        let named = found.into_iter().map(|(at, holder, time, end)| {
            let name = at.named(model).ok().filter(|name| !name.is_empty());
            let name = name.unwrap_or_else(|| level.name().to_owned());
            LevelNow { name, holder, time, end, level: Some(level) }
        });
        named.collect()
    }
}

/// `level`, of which `holder` is all there is to say.
fn unknown(level: &ProtectedLevel, holder: Holder) -> LevelNow<'_> {
    LevelNow {
        name: level.name().to_owned(),
        holder,
        time: None,
        end: None,
        level: Some(level),
    }
}

/// The open hold `hold` as its level now.
fn open_hold<'a>(hold: &OpenHoldOwned, levels: &'a [ProtectedLevel], model: &ApiBundleOwned) -> LevelNow<'a> {
    let ids = item_ids(&hold.level, model);
    LevelNow {
        name: level_name(model, &hold.level),
        holder: Holder::Program(hold.who.clone()),
        time: Some(hold.time),
        end: None,
        level: levels.iter().find(|level| level.way == Way::Hold && ids.as_ref() == Some(&level.ids.ids())),
    }
}

/// The ids of the items on the path `level`, without its indices; `None` where `model` has no such level.
fn item_ids(level: &[PathId], model: &ApiBundleOwned) -> Option<Vec<u32>> {
    let path: Vec<u32> = level.iter().map(|id| id.get().0).collect();
    if path.is_empty() {
        return Some(path);
    }
    Some(model.item_chain(&path)?.iter().map(|(item, _)| item.id.0).collect())
}

/// The level whose arming at `mount` has the `state` named `name`; `None` for a property of another mount.
fn element(name: &str, mount: &Path, model: &ApiBundleOwned) -> Option<Path> {
    let at = Path::parse(name, model).ok()?.parent()?;
    if at.ids() == mount.ids() { at.parent() } else { None }
}

/// The event that `why` is; `None` for one of firmware newer than this app.
const fn event_of(why: Ended) -> Option<Event> {
    match why {
        Ended::Closed => Some(Event::Closed),
        Ended::TimeOver => Some(Event::TimeOver),
        Ended::Lost => Some(Event::Lost),
        Ended::Stopped => Some(Event::Stopped),
        Ended::Left => Some(Event::Left),
        Ended::GoingDown => Some(Event::GoingDown),
        Ended::Start => Some(Event::Start),
        _ => None,
    }
}

/// What `state` says: who has the level, how long the device waits for a ping, and how the last arming ended.
fn told(state: &ArmState) -> (Holder, Option<HoldTime>, Option<End>) {
    match state {
        ArmState::Free => (Holder::Nobody, None, None),
        ArmState::Armed { by, time, ago: _ } => (Holder::Program(by.as_str().to_owned()), Some(*time), None),
        ArmState::Ended { by, ago: _, end } => (Holder::Nobody, None, Some(End::of_arming(by.as_str(), end))),
        _ => (Holder::TooNew, None, None),
    }
}

/// The mounts of `ww_arming::Arming` in `levels` whose `state` the device serves, one for each element of an array, at
/// most [ARMED_MAX]: `motor.arming`, `axis[0].arming`.
///
/// # Errors
///
/// When the device does not tell the indices of an array.
pub(crate) async fn armed_mounts(device: &Device, levels: &[ProtectedLevel]) -> Result<Vec<String>, Error> {
    let mut mounts = Vec::new();
    for level in levels {
        if let Way::Arming { named, tells: true, .. } = &level.way {
            mounts.extend(elements(device, named).await?);
        }
        if mounts.len() >= ARMED_MAX {
            break;
        }
    }
    mounts.truncate(ARMED_MAX);
    Ok(mounts)
}

/// The names `pattern` stands for: `axis[0].arming` and `axis[1].arming` for `axis[].arming`. At most [ARMED_MAX].
async fn elements(device: &Device, pattern: &str) -> Result<Vec<String>, Error> {
    let mut parts = pattern.split("[]");
    let mut names = vec![parts.next().unwrap_or_default().to_owned()];
    for part in parts {
        let mut inside = Vec::new();
        for array in &names {
            let indices = device.indices(array).await?;
            let room = ARMED_MAX.saturating_sub(inside.len());
            inside.extend(indices.iter().take(room).map(|index| format!("{array}[{index}]{part}")));
        }
        names = inside;
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_fake_device::FakeBench;
    use wire_weaver::by_path::ByPath as _;
    use wire_weaver::shrink_wrap::{ArrayString, UNib32};
    use ww_arming::Steps;
    use ww_lifecycle::ValueCount;

    fn by(who: &str) -> ArrayString<{ ww_arming::NAME_LEN_MAX }> {
        ArrayString::try_from(who).expect("a short name")
    }

    /// `motor` in the state `state`, in words.
    fn words(state: &ArmState) -> LastWords {
        let (holder, time, end) = told(state);
        LevelNow { name: "motor".to_owned(), holder, time, end, level: None }.words()
    }

    /// The level `who` had until `end`, a moment ago.
    fn over(who: &str, end: EndRecord) -> ArmState {
        ArmState::Ended { by: by(who), ago: HoldTime::new(UNib32(0)), end }
    }

    /// An end for `why`, all its values written once it is `done`.
    fn record(why: Ended, done: bool) -> EndRecord {
        EndRecord {
            why,
            done,
            kept: why == Ended::Left,
            steps: Steps::Fine,
            failed: ValueCount::new(UNib32(0)),
        }
    }

    /// The level that `who` has.
    fn armed(who: &str) -> ArmState {
        let (time, ago) = (HoldTime::new(UNib32(2_000)), HoldTime::new(UNib32(0)));
        ArmState::Armed { by: by(who), time, ago }
    }

    /// The words of a level that `who` had until `why`.
    fn ended(who: &str, why: Ended, done: bool) -> LastWords {
        words(&over(who, record(why, done)))
    }

    #[test]
    fn a_state_reads_as_who_has_the_level() {
        assert_eq!(words(&ArmState::Free).text, "No program holds motor.");
        assert_eq!(words(&armed("ramp")).text, "motor is held by ramp, 2 s");
        assert_eq!(words(&armed("")).text, "motor is held by a program without a name, 2 s");
    }

    #[test]
    fn an_end_says_how_far_the_device_is_and_why() {
        assert_eq!(
            ended("ramp", Ended::Lost, false).text,
            "No program holds motor. It is on its way to its safe state: ramp was lost."
        );
        assert_eq!(
            ended("", Ended::GoingDown, true).text,
            "No program holds motor. It went to its safe state: the device was going down."
        );
        assert_eq!(ended("", Ended::Start, true).text, "No program holds motor.", "a start as declared");
        for (why, words) in [
            (Ended::TimeOver, "ramp gave no sign of life in time"),
            (Ended::Stopped, "somebody else ended it for ramp"),
        ] {
            let told = format!("No program holds motor. It went to its safe state: {words}.");
            assert_eq!(ended("ramp", why, true).text, told);
        }
    }

    #[test]
    fn outputs_that_stayed_on_are_never_called_safe() {
        let kept = "No program holds motor. It kept its outputs as they were: ";
        assert_eq!(ended("ramp", Ended::Left, true).text, format!("{kept}ramp left it so."));
        let chosen = EndRecord { kept: true, ..record(Ended::TimeOver, true) };
        assert_eq!(words(&over("ramp", chosen)).text, format!("{kept}ramp gave no sign of life in time."));
    }

    #[test]
    fn a_start_that_wrote_not_every_value_is_trouble() {
        let end = EndRecord { failed: ValueCount::new(UNib32(1)), ..record(Ended::Start, true) };
        let told = words(&over("", end));
        assert!(told.is_trouble);
        assert_eq!(
            told.text,
            "No program holds motor. It went to its safe state: the device started. 1 safe value could not be written."
        );
    }

    #[test]
    fn what_newer_firmware_says_is_not_known() {
        let newer = LevelNow {
            name: "motor".to_owned(),
            holder: Holder::TooNew,
            time: None,
            end: None,
            level: None,
        };
        assert_eq!(newer.words().text, "Who holds motor is not known: this app is too old for what the device says.");
        let end = End {
            went: Went::Unknown,
            why: None,
            who: "ramp".to_owned(),
            failed: ValueCount::new(UNib32(0)),
        };
        assert_eq!(end.words("It", None, "").text, "It did something this app is too old to name.");
    }

    #[test]
    fn a_held_level_gives_the_same_kind_of_answer() {
        let bench = FakeBench::new();
        let model = bench.api().expect("the fake describes itself");
        let levels = crate::protected_levels(&model);
        assert_eq!(levels.iter().map(ProtectedLevel::name).collect::<Vec<_>>(), ["supply[]", "motor"]);
        assert!(levels.iter().all(|level| level.way == Way::Hold), "the bench takes holds");

        let [supply, _] = FakeBench::levels(&model);
        let hold = OpenHoldOwned {
            level: supply,
            who: "ramp".to_owned(),
            time: HoldTime::new(UNib32(2_000)),
            ago: None,
        };
        let state = Lifecycle { holds: Some(vec![hold]), ..Lifecycle::default() };
        let now = state.levels_now(&levels, &model, &NotRead::default());
        assert_eq!(now.len(), 1, "the open hold alone");
        assert_eq!(now[0].words().text, "supply[1] is held by ramp, 2 s");
        assert_eq!(now[0].level.map(ProtectedLevel::name), Some("supply[]"));
    }
}
