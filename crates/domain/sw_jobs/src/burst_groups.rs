//! `session.analyses.start` of groups of bursts: every burst of a bursts lane with its decay, its ring and its group, as
//! an events lane of its own, written as a job (TL-388).
//!
//! The job is one of the analyses (module `analysis`), as a filter track's is ([crate::filter]). Its lane's menu says
//! what the bursts are compared by, how many groups there are and how the decay is fitted; a change measures them again.

use crate::analysis::{self, Entry, Kind};
use crate::follow::FollowKind;
use crate::offer::{ANALYSE, Offer, choice, remove};
use crate::work::{Host, Reply};
use std::str::FromStr;
use std::sync::Arc;
use sw_analyses_api::{
    BURST_GROUPS_MAX, BurstGroupsInfo, BurstGroupsSettings, BurstSizes, BurstsAlike, GroupCount, GroupLeast, GroupReach, ResultLane,
};
use sw_api_types::{ActorId, RunId, TimeRange, TrackId, TrackRef};
use sw_capture::TickSpan;
use sw_capture::eventfull_store::Store;
use sw_producers::burst_groups::{BurstGroups, By, PRODUCER, Producer, Settings, Sizes, is_bursts};
use sw_session_api::JobId;
use ww_si::{Count, Fixed};

/// The id of Analyse ▸ Groups of bursts.
pub const BURST_GROUPS: &str = "analyse.burst_groups";
/// What the ids of a lane's own entries start with.
pub const PREFIX: &str = "burst_groups.";
/// The id of Compute on a lane of grouped bursts: the parts of the runs that wait (TL-244).
pub const COMPUTE: &str = "burst_groups.compute";
/// The id of Remove on a lane of grouped bursts.
pub const REMOVE: &str = "burst_groups.remove";
/// Why the analysis is off on a lane of other events.
pub(crate) const BURSTS_ONLY: &str = "Only bursts found in a series have a decay: choose Bursts on the series first, and open this menu on \
                                      the lane it makes.";

/// The name of the job's task.
pub const TASK: &str = "sw-burst-groups";

/// The numbers of groups the menu offers beside the proposed one.
const GROUPS: [u8; 7] = [1, 2, 3, 4, 5, 6, 8];
/// The fewest bursts of a group the menu offers beside the proposed number.
const LEASTS: [u16; 5] = [2, 3, 5, 10, 20];
/// The greatest distances the menu offers, in percent.
const REACHES: [u16; 5] = [200, 350, 500, 1_000, 10_000];

/// The analysis of the groups of bursts.
pub(crate) static KIND: Kind<BurstGroupsSettings> = Kind {
    path: "session.analyses.start",
    phase: "measuring bursts",
    task: TASK,
    producer: PRODUCER,
    max: BURST_GROUPS_MAX,
    results: |work| &work.burst_groups,
    found: analysis::found::<BurstGroups>,
    save: |settings| settings.burst_groups.save,
    added: |settings| settings.burst_groups.added,
    reads: |store, input| is_bursts(store, (input.run, input.track)),
    live: false,
};

/// Measures and groups the bursts of `input`'s track with `settings` on lane `lane` of it, as jobs of `actor`, a part per
/// run on it (TL-244): the parts it lacks with its own settings, else every part anew. No lane: a new one beside those the
/// track has (TL-249), over `span` alone where one is given (TL-255). The job of `input`'s part.
pub fn start<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, lane, span): (TrackRef, Option<ResultLane>, Option<TimeRange>),
    settings: BurstGroupsSettings,
) -> Reply<JobId> {
    analysis::lane::start(&KIND, session, (input, (lane, span), settings), crate::follow::part::<Producer, H>)
}

/// The session's lanes of grouped bursts, of its store now.
pub fn list<H: Host>(session: &H) -> Vec<BurstGroupsInfo> {
    analysis::list(&KIND, session, info)
}

/// What `session.analyses.list` says of `entry`.
fn info(entry: &Entry<BurstGroupsSettings>) -> BurstGroupsInfo {
    BurstGroupsInfo {
        input: entry.input,
        lane: entry.lane,
        settings: entry.settings,
        job: entry.job,
        bursts: Count::new(entry.written),
        span: entry.span,
        output: entry.output,
    }
}

/// Drops lane `lane` of grouped bursts of `input`'s track, every part: their jobs are cancelled and their runs hidden.
pub fn drop_one<H: Host>(session: &H, (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    analysis::drop_one(&KIND, session, (input, lane))
}

/// Drops the lanes of grouped bursts of the tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host>(session: &H, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// A run of `track` in `store` that holds bursts found in a series; `None` for a track of something else.
pub fn bursts_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    let inputs = analysis::runs_over(store, track).into_iter().map(|run| TrackRef { run, track });
    { inputs }.find(|input| (KIND.reads)(store, *input))
}

/// The entry Analyse ▸ Groups of bursts of a bursts lane.
pub fn analyse_entry() -> Offer {
    Offer {
        id: BURST_GROUPS.to_owned(),
        label: "Groups of bursts".to_owned(),
        hover: "Measures each burst in the background: its decay time, its ring frequency and how well the fit holds. It puts \
                bursts that are alike into groups, on a lane under this one, coloured by group. What they are compared by is in \
                that lane's menu."
            .to_owned(),
        off: None,
        menu: vec![ANALYSE.to_owned()],
        checked: None,
    }
}

/// What a switch of Compare by turns on and off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compared {
    Length,
    Peak,
    Energy,
    Decay,
    Frequency,
    Spacing,
    Shape,
}

impl Compared {
    const ALL: [Self; 7] = [
        Self::Length,
        Self::Peak,
        Self::Energy,
        Self::Decay,
        Self::Frequency,
        Self::Spacing,
        Self::Shape,
    ];

    /// The end of its entry's id, what the entry says, and on hover.
    const fn words(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Length => ("length", "Length", "Compares how long the bursts last, by their ratio."),
            Self::Peak => ("peak", "Peak", "Compares their peaks, by their ratio."),
            Self::Energy => ("energy", "Energy", "Compares their energies, by their ratio."),
            Self::Decay => (
                "decay",
                "Decay time",
                "Compares their decay times, by their ratio. A burst that does not decay is in no group then.",
            ),
            Self::Frequency => (
                "frequency",
                "Ring frequency",
                "Compares the frequencies they ring at, by their ratio. A burst that does not ring is in no group then.",
            ),
            Self::Spacing => ("spacing", "Spacing", "Compares the time since the burst before, by its ratio."),
            Self::Shape => (
                "shape",
                "Shape",
                "Compares the heights in eight equal parts of each burst, whatever its length and its peak.",
            ),
        }
    }
}

/// Whether `settings` compare the bursts by `what`.
const fn compares(settings: &BurstGroupsSettings, what: Compared) -> bool {
    let sizes = settings.sizes;
    let is_on = match what {
        Compared::Length => sizes.length,
        Compared::Peak => sizes.peak,
        Compared::Energy => sizes.energy,
        Compared::Decay => sizes.decay,
        Compared::Frequency => sizes.frequency,
        Compared::Spacing => sizes.spacing,
        Compared::Shape => return matches!(settings.by, BurstsAlike::Shape | BurstsAlike::Both),
    };
    is_on && !matches!(settings.by, BurstsAlike::Shape)
}

/// `settings` with `what` compared where it was not, and not where it was.
fn switched(settings: BurstGroupsSettings, what: Compared) -> BurstGroupsSettings {
    let is_on = |other: Compared| compares(&settings, other) != (other == what);
    let sizes = BurstSizes {
        length: is_on(Compared::Length),
        peak: is_on(Compared::Peak),
        energy: is_on(Compared::Energy),
        decay: is_on(Compared::Decay),
        frequency: is_on(Compared::Frequency),
        spacing: is_on(Compared::Spacing),
    };
    let has_size = Compared::ALL.into_iter().any(|other| other != Compared::Shape && is_on(other));
    let by = match (is_on(Compared::Shape), has_size) {
        (true, true) => BurstsAlike::Both,
        (true, false) => BurstsAlike::Shape,
        (false, _) => BurstsAlike::Sizes,
    };
    BurstGroupsSettings { by, sizes, ..settings }
}

/// What `settings` compare the bursts by, in words: `length, peak and shape`.
pub(crate) fn compared_words(settings: &BurstGroupsSettings) -> String {
    let names: Vec<String> = Compared::ALL
        .into_iter()
        .filter(|what| compares(settings, *what))
        .map(|what| what.words().1.to_lowercase())
        .collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

/// A distance of `percent` in times the usual one: `3.5`.
pub(crate) fn reach_words(percent: u16) -> String {
    (f64::from(percent) / 100.0).to_string()
}

/// The entries of the lane `found` of grouped bursts: what they are compared by, the groups, the fit, and Remove. They are
/// being measured where `running`.
pub fn settings_entries(found: &BurstGroupsInfo, running: bool) -> Vec<Offer> {
    let now = found.settings;
    let again = if running {
        "They are being measured: a change starts again."
    } else {
        "A change measures them again."
    };
    let choices = compare_choices(now)
        .into_iter()
        .chain(group_choices(now))
        .chain(reach_choices(now))
        .chain(decay_choices(now));
    let refused = |id: &str| changed(now, id).and_then(|next| next.refused()).map(str::to_owned);
    let mut entries: Vec<Offer> = choices
        .map(|entry| Offer {
            off: refused(&entry.id),
            hover: format!("{} {again}", entry.hover),
            ..entry
        })
        .collect();
    entries.push(remove(
        REMOVE,
        (
            "Remove groups",
            "Stops measuring and takes this lane off the timeline. The bursts stay; Analyse › Groups of bursts on their lane \
             measures them again.",
        ),
    ));
    entries
}

fn compare_choices(now: BurstGroupsSettings) -> Vec<Offer> {
    let entry = |what: Compared| {
        let (id, label, hover) = what.words();
        let holds = compares(&now, what);
        choice(format!("{PREFIX}by.{id}"), label.to_owned(), hover.to_owned(), ("Compare by", holds))
    };
    Compared::ALL.into_iter().map(entry).collect()
}

fn group_choices(now: BurstGroupsSettings) -> Vec<Offer> {
    let proposed = choice(
        format!("{PREFIX}groups.proposed"),
        "As many as lie apart".to_owned(),
        "Makes as many groups as lie clearly apart.".to_owned(),
        ("Groups", now.groups.is_none()),
    );
    let groups = crate::bursts::offered(&GROUPS, now.groups.map(|groups| groups.get())).into_iter().map(|groups| {
        choice(
            format!("{PREFIX}groups.{groups}"),
            groups.to_string(),
            "Makes this many groups, or fewer where the bursts do not make as many.".to_owned(),
            ("Groups", now.groups.is_some_and(|now| now.get() == groups)),
        )
    });
    let usual = choice(
        format!("{PREFIX}least.proposed"),
        "3, or 1 in 50".to_owned(),
        "A group has 3 bursts at least, or one in 50 of them where that is more.".to_owned(),
        ("Smallest group", now.least.is_none()),
    );
    let leasts = crate::bursts::offered(&LEASTS, now.least.map(|least| least.get())).into_iter().map(|least| {
        choice(
            format!("{PREFIX}least.{least}"),
            format!("{least} bursts"),
            format!("Fewer than {least} bursts that are alike make no group."),
            ("Smallest group", now.least.is_some_and(|now| now.get() == least)),
        )
    });
    [proposed].into_iter().chain(groups).chain([usual]).chain(leasts).collect()
}

fn reach_choices(now: BurstGroupsSettings) -> Vec<Offer> {
    let reaches = crate::bursts::offered(&REACHES, Some(now.reach.get())).into_iter().map(|reach| {
        let words = reach_words(reach);
        choice(
            format!("{PREFIX}reach.{reach}"),
            format!("{words} times"),
            format!("A burst farther from every group than {words} times the usual distance there is in none."),
            ("Farthest in a group", now.reach.get() == reach),
        )
    });
    reaches.collect()
}

fn decay_choices(now: BurstGroupsSettings) -> Vec<Offer> {
    let one = choice(
        format!("{PREFIX}decay.one"),
        "One exponential".to_owned(),
        "Fits one exponential to the envelope of each burst after its peak.".to_owned(),
        ("Decay", !now.second),
    );
    let two = choice(
        format!("{PREFIX}decay.two"),
        "Two where it has them".to_owned(),
        "Fits a second exponential too. It stays only where the envelope clearly has it.".to_owned(),
        ("Decay", now.second),
    );
    vec![one, two]
}

/// The settings a lane with `settings` has after entry `id` of it is chosen; `None` for the id of another entry.
pub fn changed(settings: BurstGroupsSettings, id: &str) -> Option<BurstGroupsSettings> {
    let (kind, value) = id.strip_prefix(PREFIX)?.split_once('.')?;
    match kind {
        "by" => {
            let what = Compared::ALL.into_iter().find(|what| what.words().0 == value);
            what.map(|what| switched(settings, what))
        }
        "groups" => {
            let groups = or_proposed(value, |groups| GroupCount::try_new(groups).ok());
            groups.map(|Asked(groups)| BurstGroupsSettings { groups, ..settings })
        }
        "least" => {
            let least = or_proposed(value, |least| GroupLeast::try_new(least).ok());
            least.map(|Asked(least)| BurstGroupsSettings { least, ..settings })
        }
        "reach" => {
            let reach = value.parse().ok().and_then(|reach| GroupReach::try_new(reach).ok());
            reach.map(|reach| BurstGroupsSettings { reach, ..settings })
        }
        "decay" => Some(BurstGroupsSettings { second: value == "two", ..settings }),
        _ => None,
    }
}

/// A number the person asked for; `None` where the proposed one is taken.
struct Asked<T>(Option<T>);

/// What the end `value` of an entry's id asks for, its number read by `of`; `None` where that takes no such number.
fn or_proposed<N: FromStr, T>(value: &str, of: impl FnOnce(N) -> Option<T>) -> Option<Asked<T>> {
    if value == "proposed" {
        return Some(Asked(None));
    }
    let number = value.parse().ok().and_then(of)?;
    Some(Asked(Some(number)))
}

impl FollowKind for Producer {
    const SETTINGS_REFUSED: &'static str = "nothing is compared, or the span is out of range";

    type Wire = BurstGroupsSettings;

    fn kind() -> &'static Kind<BurstGroupsSettings> {
        &KIND
    }

    fn refused_settings(settings: &BurstGroupsSettings) -> Option<&'static str> {
        settings.refused()
    }

    /// The settings name sizes of a burst, no field of its item.
    fn field(_settings: &BurstGroupsSettings) -> Option<&str> {
        None
    }

    fn with_field(settings: BurstGroupsSettings, _path: String) -> BurstGroupsSettings {
        settings
    }

    fn producer_settings(settings: &BurstGroupsSettings, lane: ResultLane, span: Option<TickSpan>) -> Settings {
        let BurstSizes { length, peak, energy, decay, frequency, spacing } = settings.sizes;
        Settings {
            second: settings.second,
            by: match settings.by {
                BurstsAlike::Sizes => By::Sizes,
                BurstsAlike::Shape => By::Shape,
                BurstsAlike::Both => By::Both,
                BurstsAlike::Unknown(other) => By::Unknown(other),
            },
            sizes: Sizes { length, peak, energy, decay, frequency, spacing },
            groups: settings.groups,
            least: settings.least,
            reach: Fixed::new(settings.reach.get()),
            span,
            instance: lane.0,
        }
    }

    /// The span it reads is the lane's, apart from its settings.
    fn wire_settings(settings: Settings) -> Option<(ResultLane, BurstGroupsSettings)> {
        let Sizes { length, peak, energy, decay, frequency, spacing } = settings.sizes;
        let wire = BurstGroupsSettings {
            second: settings.second,
            by: match settings.by {
                By::Sizes => BurstsAlike::Sizes,
                By::Shape => BurstsAlike::Shape,
                By::Both => BurstsAlike::Both,
                By::Unknown(_) => return None,
            },
            sizes: BurstSizes { length, peak, energy, decay, frequency, spacing },
            groups: settings.groups,
            least: settings.least,
            reach: GroupReach::try_new(settings.reach.get()).ok()?,
        };
        wire.refused().is_none().then_some((ResultLane(settings.instance), wire))
    }

    fn span(settings: &Settings) -> Option<TickSpan> {
        settings.span
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: BurstGroupsSettings = BurstGroupsSettings::DEFAULT;

    fn info_of(settings: BurstGroupsSettings) -> BurstGroupsInfo {
        let track = TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(1) };
        BurstGroupsInfo {
            input: track,
            lane: ResultLane(0),
            settings,
            job: None,
            bursts: Count::new(0),
            span: None,
            output: track,
        }
    }

    #[test]
    fn a_switch_turns_what_is_compared_on_and_off_again() {
        let with_shape = changed(NOW, "burst_groups.by.shape").expect("an entry");
        assert_eq!(with_shape.by, BurstsAlike::Both);
        assert_eq!(compared_words(&with_shape), "length, peak, energy and shape");
        assert_eq!(changed(with_shape, "burst_groups.by.shape"), Some(NOW));
        let with_decay = changed(NOW, "burst_groups.by.decay").expect("an entry");
        assert!(with_decay.sizes.decay && with_decay.sizes.length, "{with_decay:?}");
    }

    #[test]
    fn a_size_turned_on_beside_the_shape_is_the_only_one() {
        let shape = BurstGroupsSettings { by: BurstsAlike::Shape, ..NOW };
        assert_eq!(compared_words(&shape), "shape", "the sizes do not count");
        let both = changed(shape, "burst_groups.by.peak").expect("an entry");
        assert_eq!((both.by, compared_words(&both).as_str()), (BurstsAlike::Both, "peak and shape"));
    }

    #[test]
    fn the_last_thing_compared_cannot_be_turned_off() {
        let none = BurstSizes { length: false, energy: false, ..NOW.sizes };
        let entries = settings_entries(&info_of(BurstGroupsSettings { sizes: none, ..NOW }), false);
        let of = |id: &str| entries.iter().find(|entry| entry.id == id).expect("it is offered");
        assert!(of("burst_groups.by.peak").off.is_some(), "the peak alone is compared");
        assert_eq!(of("burst_groups.by.length").off, None);
        assert_eq!(of("burst_groups.by.peak").checked, Some(true));
    }

    #[test]
    fn every_entry_but_the_last_changes_the_settings_to_what_it_says() {
        let entries = settings_entries(&info_of(NOW), false);
        let (last, choices) = entries.split_last().expect("entries");
        assert_eq!(last.id, REMOVE);
        for entry in choices {
            let next = changed(NOW, &entry.id).unwrap_or_else(|| panic!("{} changes nothing", entry.id));
            let is_switch = entry.id.contains(".by.");
            assert_eq!(next == NOW, entry.checked == Some(true) && !is_switch, "{}", entry.id);
        }
    }

    #[test]
    fn the_reach_is_in_percent_and_said_in_times() {
        let far = changed(NOW, "burst_groups.reach.1000").expect("an entry");
        assert_eq!((NOW.reach.get(), far.reach.get()), (350, 1_000));
        assert_eq!((reach_words(350).as_str(), reach_words(1_000).as_str()), ("3.5", "10"));
    }

    #[test]
    fn the_settings_of_a_run_are_those_of_its_lane() {
        let settings = BurstGroupsSettings {
            second: true,
            by: BurstsAlike::Both,
            groups: GroupCount::try_new(4).ok(),
            least: GroupLeast::try_new(7).ok(),
            ..NOW
        };
        let made = Producer::producer_settings(&settings, ResultLane(2), None);
        assert_eq!(Producer::wire_settings(made), Some((ResultLane(2), settings)));
    }
}
