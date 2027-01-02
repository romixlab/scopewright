//! The settings a project may set for everyone who opens it, and the settings as they are with a project's on top.
//!
//! A project comes from anyone, so the list is closed: `KEYS` names every setting with its side, one that is not there is
//! refused, and a test fails for it. What a project sets lies over the defaults and the files, and under the environment
//! and the command line.

use crate::{AnalysisSettings, Settings, tool};
use std::collections::BTreeMap;
use std::fmt;
use vc_settings::{Entry, Layer};

/// Which side of the closed list a setting is on.
#[derive(Clone, Copy)]
enum Side {
    /// A project may set it: takes its value over from the second settings.
    In(fn(&mut Settings, Settings)),
    /// It is the person's or this PC's.
    Out,
}

use Side::{In, Out};

/// `AnalysisSettings` of the kind `$kind`, its part `$part`.
macro_rules! analysis {
    ($kind:ident . $part:ident) => {
        In(|to, from| {
            let (to, from): (&mut AnalysisSettings, AnalysisSettings) = (&mut to.analysis, from.analysis);
            to.$kind.$part = from.$kind.$part;
        })
    };
}

/// Every setting and its side. A new one is out unless a project of a stranger may change it without harm: it opens
/// nothing, sends nothing, asks no less and takes no more of the PC.
const KEYS: &[(&str, Side)] = &[
    ("mcp.socket", Out),
    ("mcp.list_page_max", Out),
    ("mcp.batch_max", Out),
    ("mcp.reply_max", Out),
    ("mcp.greet", Out),
    ("mcp.remote_port", Out),
    ("agents.read_anywhere", Out),
    ("agents.write_anywhere", Out),
    ("agents.data_asks", Out),
    ("scripts.confirm", Out),
    ("scripts.at_end", Out),
    ("bursts.presets", In(|to, from| to.bursts.presets = from.bursts.presets)),
    ("session.new_tape_offer_bytes", Out),
    ("session.import_spill_bytes", Out),
    ("session.spill_bytes", Out),
    ("session.spill_idle", Out),
    ("session.memory_max", Out),
    ("session.memory_full", Out),
    ("session.memory_warn", Out),
    ("session.added_max", Out),
    ("session.open_max", Out),
    ("session.untitled_keep_days", Out),
    ("session.fold_from", Out),
    ("session.threads", Out),
    ("session.adc_read_every_ms", Out),
    ("calls.calls_max", Out),
    ("calls.follows_max", Out),
    ("calls.follow_queue_max", Out),
    ("calls.slow_after", Out),
    ("calls.poll_slow", Out),
    ("calls.tries_max", Out),
    ("calls.retry_wait", Out),
    ("calls.retry_wait_max", Out),
    ("calls.slow_frame", Out),
    ("projects.similar_opens", Out),
    ("analysis.threads", Out),
    ("analysis.spectrogram.save", analysis!(spectrogram.save)),
    ("analysis.spectrogram.added", analysis!(spectrogram.added)),
    ("analysis.bursts.save", analysis!(bursts.save)),
    ("analysis.bursts.added", analysis!(bursts.added)),
    ("analysis.rate.save", analysis!(rate.save)),
    ("analysis.rate.added", analysis!(rate.added)),
    ("analysis.filter.save", analysis!(filter.save)),
    ("analysis.filter.added", analysis!(filter.added)),
    ("analysis.heat_map.save", analysis!(heat_map.save)),
    ("analysis.heat_map.added", analysis!(heat_map.added)),
    ("analysis.packets.save", analysis!(packets.save)),
    ("analysis.packets.added", analysis!(packets.added)),
    ("analysis.burst_groups.save", analysis!(burst_groups.save)),
    ("analysis.burst_groups.added", analysis!(burst_groups.added)),
    ("analysis.operator.save", analysis!(operator.save)),
    ("analysis.operator.added", analysis!(operator.added)),
    ("analysis.script.save", analysis!(script.save)),
    ("analysis.script.added", analysis!(script.added)),
    ("updates.mode", Out),
    ("updates.channel", Out),
    ("updates.check_interval_hours", Out),
    ("updates.keep_releases", Out),
    ("updates.download_max", Out),
    ("updates.start_delay", Out),
    ("updates.connect_timeout", Out),
    ("updates.manifest_timeout", Out),
    ("updates.stall_timeout", Out),
    ("start.page", Out),
    ("start.demo_loop", Out),
    ("start.script_tour", Out),
    (
        "timeline.spectrogram_levels",
        In(|to, from| to.timeline.spectrogram_levels = from.timeline.spectrogram_levels),
    ),
    ("timeline.fold_lanes", In(|to, from| to.timeline.fold_lanes = from.timeline.fold_lanes)),
    ("timeline.folded_height", In(|to, from| to.timeline.folded_height = from.timeline.folded_height)),
    ("timeline.spotlight", Out),
    ("timeline.spotlight_animation", Out),
    ("timeline.torch_width", Out),
    ("timeline.card_update", Out),
    ("timeline.xy_samples_max", Out),
    ("timeline.marker_key", Out),
    ("exports.groups", In(|to, from| merge_groups(&mut to.exports.groups, from.exports.groups))),
    ("exports.answer_max", Out),
    ("exports.path_programs", Out),
    ("record.default_rate", Out),
    ("record.level_from", Out),
    ("record.level_to", Out),
    ("record.level_window", Out),
    ("record.level_hold", Out),
    ("data.ask_above", Out),
    ("data.keep_free", Out),
    ("data.paths_max", Out),
    ("undo.step_over", Out),
    ("live.memory", Out),
    ("video.frame_rate", Out),
    ("video.pointer", Out),
    ("video.sound", Out),
    ("video.card", Out),
    ("share.relay", Out),
    ("share.life", Out),
    ("share.keep", Out),
    ("share.guests_max", Out),
    ("share.asking_max", Out),
    ("share.unproven_max", Out),
    ("share.proof_wait", Out),
    ("share.requests_max", Out),
    ("share.ranges_max", Out),
    ("share.answer_max", Out),
    ("share.upload", Out),
    ("share.name_max", Out),
    ("share.cache_max", Out),
    ("share.show_cursors", Out),
    ("share.send_cursor", Out),
    ("log.fetch_firmware_files", Out),
];

/// Lays the fields of each group of `from` over those of `to`, as a later settings file does.
fn merge_groups(to: &mut BTreeMap<String, serde_json::Value>, from: BTreeMap<String, serde_json::Value>) {
    for (group, fields) in from {
        match (to.get_mut(&group), fields) {
            (Some(serde_json::Value::Object(known)), serde_json::Value::Object(fields)) => known.extend(fields),
            (_, fields) => {
                to.insert(group, fields);
            }
        }
    }
}

/// Why a project may not set a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotForProjects {
    /// This version has no setting of that key.
    Unknown,
    /// The setting is the person's or this PC's.
    Never,
}

impl fmt::Display for NotForProjects {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unknown => "this version has no such setting",
            Self::Never => "a project may not set it: it belongs to the person or the PC",
        })
    }
}

impl std::error::Error for NotForProjects {}

/// Whether a project may set `key`, spelled as in the settings files: `timeline.fold_lanes`.
///
/// ```
/// use sw_settings::project_keys::{NotForProjects, may_set};
///
/// assert_eq!(may_set("timeline.fold_lanes"), Ok(()));
/// assert_eq!(may_set("agents.data_asks"), Err(NotForProjects::Never));
/// assert_eq!(may_set("timeline"), Err(NotForProjects::Unknown));
/// ```
///
/// # Errors
///
/// [NotForProjects] for every other key.
pub fn may_set(key: &str) -> Result<(), NotForProjects> {
    taking_over(key).map(|_| ())
}

fn taking_over(key: &str) -> Result<fn(&mut Settings, Settings), NotForProjects> {
    match KEYS.iter().find(|(known, _)| *known == key) {
        Some((_, In(take_over))) => Ok(*take_over),
        Some((_, Out)) => Err(NotForProjects::Never),
        None => Err(NotForProjects::Unknown),
    }
}

/// The keys a project may set, in the order of the settings.
pub fn all() -> impl Iterator<Item = &'static str> {
    KEYS.iter().filter(|(_, side)| matches!(side, In(_))).map(|(key, _)| *key)
}

/// A setting as a project holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectValue {
    /// Its key: `timeline.fold_lanes`.
    pub key: String,
    /// Its value as TOML: `true`.
    pub value: String,
}

/// The layers over a project's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Later {
    /// The environment.
    Environment,
    /// The command line.
    CommandLine,
}

/// What became of a [ProjectValue].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Became {
    /// It is in use.
    Used,
    /// The environment or the command line sets the key too, and wins.
    Overruled(Later),
    /// No project may set the key.
    NotForProjects(NotForProjects),
    /// The key does not take the value, for this reason.
    Wrong(String),
}

/// The settings without a project, and the keys that layers after a project's set.
#[derive(Debug, Clone, Default)]
pub struct Base {
    settings: Settings,
    later: Vec<(String, Later)>,
}

impl Base {
    /// The `settings` in use, whose `entries` say where each value came from.
    pub fn new(settings: Settings, entries: &[Entry]) -> Self {
        let later = |entry: &Entry| {
            let later = match entry.origin.layer {
                Layer::Env => Later::Environment,
                Layer::Flags => Later::CommandLine,
                Layer::Default | Layer::System | Layer::User | Layer::Project => return None,
            };
            Some((entry.key.clone(), later))
        };
        let later = entries.iter().filter_map(later).collect();
        Self { settings, later }
    }

    /// The settings without a project.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The layer after a project's that sets `key`, or a part of it.
    fn later(&self, key: &str) -> Option<Later> {
        let is_in = |of: &str| of.strip_prefix(key).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
        self.later.iter().find(|(of, _)| is_in(of)).map(|(_, layer)| *layer)
    }

    /// The settings with those a project holds, `values`, on top, and what became of each. One that cannot be used changes
    /// nothing.
    pub fn with(&self, values: &[ProjectValue]) -> (Settings, Vec<Became>) {
        let mut settings = self.settings.clone();
        let became = values.iter().map(|value| self.take(&mut settings, value)).collect();
        (settings, became)
    }

    fn take(&self, settings: &mut Settings, value: &ProjectValue) -> Became {
        let take_over = match taking_over(&value.key) {
            Ok(take_over) => take_over,
            Err(why) => return Became::NotForProjects(why),
        };
        let read = match read(&value.key, &value.value) {
            Ok(read) => read,
            Err(why) => return Became::Wrong(why),
        };
        if let Some(layer) = self.later(&value.key) {
            return Became::Overruled(layer);
        }
        take_over(settings, read);
        Became::Used
    }
}

/// Whether `key` takes `value`, written as TOML.
///
/// # Errors
///
/// Why not, in words.
pub fn check_value(key: &str, value: &str) -> Result<(), String> {
    read(key, value).map(drop)
}

/// The key of the export settings, by group.
pub const EXPORT_GROUPS: &str = "exports.groups";

/// The export settings that `value`, one of [EXPORT_GROUPS], holds: for each group the fields it sets.
///
/// # Errors
///
/// Why the key does not take the value, in words.
pub fn export_groups(value: &str) -> Result<BTreeMap<String, serde_json::Value>, String> {
    read(EXPORT_GROUPS, value).map(|settings| settings.exports.groups)
}

/// `value`, written as TOML, as a field shows it: a text without its quotes, all else as it is.
pub fn shown(value: &str) -> String {
    let one: Option<toml::Table> = format!("value = {value}").parse().ok();
    let text = one.as_ref().and_then(|one| one.get("value")).and_then(toml::Value::as_str);
    text.unwrap_or(value).to_owned()
}

/// What a person typed as the value of `key`, as TOML: a text needs no quotes.
///
/// ```
/// use sw_settings::project_keys::typed;
///
/// assert_eq!(typed("timeline.fold_lanes", "true"), Ok("true".to_owned()));
/// assert_eq!(typed("timeline.spectrogram_levels", "60 dB"), Ok("\"60 dB\"".to_owned()));
/// ```
///
/// # Errors
///
/// Why the key does not take it, in words.
pub fn typed(key: &str, text: &str) -> Result<String, String> {
    let Err(why) = check_value(key, text) else {
        return Ok(text.to_owned());
    };
    // JSON quotes a text as TOML does
    let quoted = serde_json::Value::from(text).to_string();
    match check_value(key, &quoted) {
        Ok(()) => Ok(quoted),
        // what is no TOML at all was meant as a text
        Err(of_text) if format!("value = {text}").parse::<toml::Table>().is_err() => Err(of_text),
        Err(_) => Err(why),
    }
}

/// The settings with the one `value` of `key` over the defaults.
fn read(key: &str, value: &str) -> Result<Settings, String> {
    // a line end in the value could begin another key
    let one: toml::Table = format!("value = {value}").parse().map_err(|e: toml::de::Error| e.message().to_owned())?;
    let mut only = one.into_iter();
    let (Some((_, value)), None) = (only.next(), only.next()) else {
        return Err("the value is more than one".to_owned());
    };
    let tool = tool(env!("CARGO_PKG_VERSION"));
    let loaded = tool.layers().text(Layer::Project, "the project", &format!("{key} = {value}")).resolve();
    if let Some(problem) = loaded.problems.first() {
        return Err(problem.to_string());
    }
    if let Some(unread) = loaded.settings.bursts.unread().next() {
        return Err(unread.to_string());
    }
    Ok(loaded.settings)
}

#[cfg(test)]
mod tests {
    use super::{Base, Became, KEYS, Later, NotForProjects, ProjectValue, all, check_value, may_set};
    use crate::tool;
    use vc_settings::Layer;

    fn value(key: &str, value: &str) -> ProjectValue {
        ProjectValue { key: key.to_owned(), value: value.to_owned() }
    }

    /// The base of the person's `file`, with the environment variables `env`.
    fn base(file: &str, env: &[(&str, &str)]) -> Base {
        let env = |name: &str| env.iter().find(|(of, _)| *of == name).map(|(_, value)| value.into());
        let tool = tool("0.0.0");
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", file).env(env).load().expect("it loads");
        Base::new(loaded.settings, &loaded.entries)
    }

    #[test]
    fn a_text_is_typed_and_shown_without_quotes() {
        for (key, text, value) in [
            ("timeline.spectrogram_levels", "60 dB", "\"60 dB\""),
            ("timeline.spectrogram_levels", "\"60 dB\"", "\"60 dB\""),
            ("timeline.fold_lanes", "false", "false"),
            ("timeline.folded_height", "28", "28"),
        ] {
            assert_eq!(super::typed(key, text).as_deref(), Ok(value), "{key} {text}");
            assert_eq!(super::shown(value), text.trim_matches('"'));
        }
        for (key, text) in [
            ("timeline.spectrogram_levels", "61 dB"),
            ("timeline.folded_height", "90"),
            ("timeline.fold_lanes", ""),
        ] {
            assert!(super::typed(key, text).is_err(), "{key} {text}");
        }
    }

    #[test]
    fn every_setting_says_whether_a_project_may_set_it() {
        let declared: Vec<String> = tool("0.0.0").keys().into_iter().map(|key| key.key).collect();
        let sided: Vec<&str> = KEYS.iter().map(|(key, _)| *key).collect();
        assert_eq!(sided, declared, "each key of the settings stands in KEYS once, in their order");
    }

    #[test]
    fn a_project_sets_looks_and_analyses_and_no_rights() {
        let sections: std::collections::BTreeSet<&str> = all().filter_map(|key| key.split('.').next()).collect();
        assert_eq!(sections.into_iter().collect::<Vec<_>>(), ["analysis", "bursts", "exports", "timeline"]);
        for key in [
            "agents.data_asks",
            "scripts.confirm",
            "start.page",
            "start.demo_loop",
            "start.script_tour",
            "mcp.socket",
            "undo.step_over",
            "live.memory",
            "analysis.threads",
            "data.ask_above",
            "exports.answer_max",
            "exports.path_programs",
            "log.fetch_firmware_files",
        ] {
            assert_eq!(may_set(key), Err(NotForProjects::Never), "{key}");
        }
        for key in ["", "timeline", "timeline.fold_lanes.x", "Timeline.fold_lanes", "timeline.later"] {
            assert_eq!(may_set(key), Err(NotForProjects::Unknown), "{key:?}");
        }
    }

    #[test]
    fn each_key_a_project_may_set_takes_over_its_own_value_alone() {
        let base = Base::default();
        for key in all().filter(|key| key.starts_with("analysis.")) {
            let given = if key.ends_with(".save") { "\"never\"" } else { "\"wait\"" };
            let (settings, became) = base.with(&[value(key, given)]);
            assert_eq!(became, [Became::Used], "{key}");
            let read = super::read(key, given).expect("it reads");
            assert_eq!(settings, read, "{key} alone, over the defaults");
        }
    }

    #[test]
    fn a_project_lies_over_the_persons_file_and_under_the_environment() {
        let values = [value("timeline.fold_lanes", "true"), value("bursts.presets", "[]")];
        let file = "[timeline]\nfold_lanes = false\nspotlight = false\n";
        let (settings, became) = base(file, &[]).with(&values);
        assert_eq!(became, [Became::Used, Became::Used]);
        assert!(settings.timeline.fold_lanes, "the project over the file");
        assert!(!settings.timeline.spotlight, "the file's other values stay");
        assert!(settings.bursts.presets.is_empty());

        let (settings, became) = base(file, &[("SCOPEWRIGHT_TIMELINE_FOLD_LANES", "false")]).with(&values);
        assert_eq!(became, [Became::Overruled(Later::Environment), Became::Used]);
        assert!(!settings.timeline.fold_lanes);
    }

    #[test]
    fn presets_an_older_version_kept_in_a_project_still_read() {
        let kept = "[{ name = \"Relay\", channel = 1, short = \"0.0003 s\", long = \"0.75 s\", \
                    level = { on = \"-52.5 dB\", off = \"-60 dB\" }, gap = \"0.004 s\", longest = \"0.2 s\", fft = 1024 }]";
        let (settings, became) = Base::default().with(&[value("bursts.presets", kept)]);
        assert_eq!(became, [Became::Used]);
        let [relay] = &settings.bursts.presets[..] else {
            panic!("{:?}", settings.bursts)
        };
        assert_eq!(
            (relay.short.get(), relay.long.get(), relay.gap.get(), relay.longest.get()),
            (300, 750_000, 4_000, 200_000)
        );
        assert_eq!(relay.level.map(|level| (level.on.get(), level.off.get())), Some((-525, -600)));
        assert_eq!((relay.name.as_str(), relay.channel, relay.ratio, relay.fft.get()), ("Relay", 1, None, 1024));
    }

    #[test]
    fn a_preset_of_a_project_that_does_not_read_is_named_and_its_other_settings_stay() {
        let kept = "[{ name = \"Relay\", channel = 1, short = \"0.0003 V\", long = \"0.75 s\", \
                    gap = \"0.004 s\", longest = \"0.2 s\", fft = 1024 }]";
        let values = [value("bursts.presets", kept), value("timeline.fold_lanes", "false")];
        let base = Base::default();
        let (settings, became) = base.with(&values);
        assert!(matches!(&became[0], Became::Wrong(why) if why.contains("`bursts.presets.0.short`")), "{became:?}");
        assert_eq!(became[1], Became::Used);
        assert_eq!(settings.bursts, base.settings().bursts, "the person's presets stay");
        assert!(!settings.timeline.fold_lanes);
    }

    #[test]
    fn the_export_settings_of_a_project_join_the_persons() {
        let file = "[exports.groups.\"eventfull.csv\"]\nseparator = \"semicolon\"\nhead = true\n";
        let given = value("exports.groups", "{ \"eventfull.csv\" = { separator = \"tab\" }, other = { deep = 1 } }");
        let (settings, became) = base(file, &[]).with(&[given]);
        assert_eq!(became, [Became::Used]);
        assert_eq!(settings.exports.groups["eventfull.csv"], serde_json::json!({ "separator": "tab", "head": true }));
        assert_eq!(settings.exports.groups["other"], serde_json::json!({ "deep": 1 }));
        let own = super::export_groups("{ other = { deep = 1 } }").expect("it reads");
        assert_eq!(own.into_iter().collect::<Vec<_>>(), [("other".to_owned(), serde_json::json!({ "deep": 1 }))]);
        assert!(super::export_groups("3").is_err());
    }

    #[test]
    fn what_a_project_may_not_set_changes_nothing_and_is_told() {
        let base = base("", &[]);
        let values = [
            value("agents.write_anywhere", "true"),
            value("later.key", "1"),
            value("timeline.fold_lanes", "\"perhaps\""),
            value("timeline.fold_lanes", "true\n[agents]\nwrite_anywhere = true"),
            value("timeline.fold_lanes", "true\nother = 1"),
            value("timeline.fold_lanes", ""),
        ];
        let (settings, became) = base.with(&values);
        assert_eq!(&settings, base.settings());
        assert_eq!(became[0], Became::NotForProjects(NotForProjects::Never));
        assert_eq!(became[1], Became::NotForProjects(NotForProjects::Unknown));
        for became in &became[2..] {
            assert!(matches!(became, Became::Wrong(_)), "{became:?}");
        }
        assert!(check_value("timeline.fold_lanes", "true").is_ok());
    }
}
