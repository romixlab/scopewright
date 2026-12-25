//! How much a project may take in beside its recordings, and when that asks (DATA-1).

use crate::Bytes;
use exact_units::Count;
use exact_units::units::Item;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// When keeping a file in a project asks the person, and how many entries a project may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DataSettings {
    /// A single file larger than this many bytes asks before it goes into a project, whoever puts it in. The default is
    /// 10 GiB.
    #[schemars(with = "u64")]
    pub ask_above: Bytes,
    /// Bytes that stay free on the project's drive: a file that would leave less is refused. The default is 10 GiB.
    #[schemars(with = "u64")]
    pub keep_free: Bytes,
    /// Most tables, files, scripts and settings one project holds: `"off"` (the default) or `{ paths = N }`.
    pub paths_max: PathsMax,
}

impl Default for DataSettings {
    fn default() -> Self {
        Self {
            ask_above: Bytes::new(10 << 30),
            keep_free: Bytes::new(10 << 30),
            paths_max: PathsMax::Off,
        }
    }
}

/// The most entries of a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PathsMax {
    /// No limit.
    #[default]
    Off,
    /// At most this many.
    Paths(#[schemars(with = "u32")] Count<Item, u32>),
}

impl PathsMax {
    /// The most entries; `None` without a limit.
    pub fn paths(self) -> Option<Count<Item, u32>> {
        match self {
            Self::Off => None,
            Self::Paths(paths) => Some(paths),
        }
    }
}

/// What an agent does with a project's data that the person may want to be asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DataAsk {
    /// It removes or replaces something a person put in.
    Remove,
    /// It writes a file or a table to disk or to This PC.
    TakeOut,
    /// It reads the content of a file, or opens one in a tile, where a picture of the screen shows it.
    ReadFile,
}

/// The acts on data that ask the person first, written as a list: `["remove", "read_file"]`; none by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(from = "Vec<DataAsk>", into = "Vec<DataAsk>")]
#[schemars(with = "Vec<DataAsk>")]
pub struct DataAsks {
    remove: bool,
    take_out: bool,
    read_file: bool,
}

impl DataAsks {
    /// None of them.
    pub const NONE: Self = Self { remove: false, take_out: false, read_file: false };
    /// All of them.
    pub const ALL: Self = Self { remove: true, take_out: true, read_file: true };

    /// Whether `act` asks.
    pub const fn has(self, act: DataAsk) -> bool {
        match act {
            DataAsk::Remove => self.remove,
            DataAsk::TakeOut => self.take_out,
            DataAsk::ReadFile => self.read_file,
        }
    }
}

impl From<Vec<DataAsk>> for DataAsks {
    fn from(acts: Vec<DataAsk>) -> Self {
        let has = |act| acts.contains(&act);
        Self {
            remove: has(DataAsk::Remove),
            take_out: has(DataAsk::TakeOut),
            read_file: has(DataAsk::ReadFile),
        }
    }
}

impl From<DataAsks> for Vec<DataAsk> {
    fn from(asks: DataAsks) -> Self {
        let all = [DataAsk::Remove, DataAsk::TakeOut, DataAsk::ReadFile];
        all.into_iter().filter(|act| asks.has(*act)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Bytes, DataAsk, DataAsks, PathsMax};
    use crate::project_keys::{Base, Became, NotForProjects, ProjectValue};
    use crate::{AgentsSettings, tool};
    use vc_settings::Layer;

    #[test]
    fn an_agent_asks_before_the_acts_listed_alone() {
        let of = |layer, file: &str| tool("0.0.0").layers().text(layer, "/x/scopewright.toml", file).resolve();
        let agents = of(Layer::User, "[agents]\ndata_asks = [\"remove\", \"read_file\"]\n").settings.agents();
        assert_eq!(agents.data_asks, DataAsks { remove: true, take_out: false, read_file: true });
        assert!(agents.read_anywhere, "the rest stays");
        assert_eq!(of(Layer::User, "").settings.agents().data_asks, DataAsks::NONE);
    }

    #[test]
    fn each_act_asks_alone_and_with_the_others() {
        let acts = [
            (DataAsk::Remove, "\"remove\""),
            (DataAsk::TakeOut, "\"take_out\""),
            (DataAsk::ReadFile, "\"read_file\""),
        ];
        for chosen in 0..1_u8 << acts.len() {
            let is_chosen = |at: usize| chosen & (1 << at) != 0;
            let listed: Vec<&str> = acts.iter().enumerate().filter(|(at, _)| is_chosen(*at)).map(|(_, (_, name))| *name).collect();
            let file = format!("[agents]\ndata_asks = [{}]\n", listed.join(", "));
            let loaded = tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", &file).load().expect("it loads");
            assert!(loaded.problems.is_empty(), "{file}: {:?}", loaded.problems);
            let asks = loaded.settings.agents().data_asks;
            for (at, (act, name)) in acts.iter().enumerate() {
                assert_eq!(asks.has(*act), is_chosen(at), "{name} in {file}");
            }
            assert_eq!(DataAsks::from(Vec::from(asks)), asks, "it is saved as it was read");
        }
    }

    #[test]
    fn a_project_neither_lifts_nor_adds_a_question() {
        let file = "[agents]\ndata_asks = [\"remove\"]\n";
        let loaded = tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        let base = Base::new(loaded.settings, &loaded.entries);
        for (key, value) in [
            ("agents.data_asks", "[]"),
            ("agents.data_asks", "[\"read_file\"]"),
            ("agents", "{ data_asks = [] }"),
        ] {
            let held = ProjectValue { key: key.to_owned(), value: value.to_owned() };
            let (settings, became) = base.with(&[held]);
            assert!(
                matches!(became[..], [Became::NotForProjects(NotForProjects::Never | NotForProjects::Unknown)]),
                "{key}: {became:?}"
            );
            assert_eq!(settings.agents(), base.settings().agents(), "{key} = {value}");
        }
    }

    #[test]
    fn a_damaged_section_asks_before_every_act() {
        for (layer, file) in [
            (Layer::User, "[agents]\ndata_asks = [\"remove\", \"later_act\"]\n"),
            (Layer::User, "[agents]\ndata_asks = \"remove\"\n"),
            (Layer::User, "[agents\n"),
            (Layer::Project, "[agents]\ndata_asks = []\n"),
        ] {
            let loaded = tool("0.0.0").layers().text(layer, "/x/scopewright.toml", file).resolve();
            assert_eq!(loaded.settings.agents(), AgentsSettings::HELD, "{file}");
            assert_eq!(loaded.settings.agents().data_asks, DataAsks::ALL, "{file}");
        }
    }

    #[test]
    fn a_file_limits_what_a_project_takes_in() {
        let file = "[data]\nask_above = 1024\npaths_max = { paths = 500 }\n";
        let loaded = tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        let data = loaded.settings.data;
        assert_eq!(data.ask_above, Bytes::new(1024));
        assert_eq!(data.keep_free, Bytes::new(10 << 30), "the default stays");
        assert_eq!(data.paths_max.paths().map(|paths| paths.get()), Some(500));
        assert_eq!(PathsMax::default().paths(), None);
    }
}
