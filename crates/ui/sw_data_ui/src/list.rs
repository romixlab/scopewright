//! The entries sorted into groups, and the groups drawn: the list at the left of the page.

use crate::acts::Act;
use crate::bar;
use crate::picks::{Picks, Way};
use crate::row::{self, Line, Mark};
use crate::settings::{self, Said};
use egui::{Color32, Ui};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use sw_api::sw_api_types::{DataPathOwned, DataRoot};
use sw_api::sw_data_api::{EntryInfoOwned, EntryKindOwned, EntryStateOwned, OldItems};
use sw_api::sw_script_api::ScriptUse;
use ve_basics::trim::bytes_text;
use ve_theme::icons::ph;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tokens, Tone, UiExt as _};
use ww_si::Count;

/// Most groups whose fold is remembered.
const TURNED_MAX: usize = 256;

/// What the entries are grouped by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum By {
    /// Tables, Pictures, Files, Scripts, Notes, Settings.
    #[default]
    Kind,
    /// The folder each lies in.
    Folder,
    /// Who made it.
    Maker,
}

/// A group of the list while it is grouped by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Tables,
    Pictures,
    Files,
    Scripts,
    Notes,
    Settings,
}

impl Kind {
    /// The groups, in the list's order.
    pub(crate) const ALL: [Self; 6] = [
        Self::Tables,
        Self::Pictures,
        Self::Files,
        Self::Scripts,
        Self::Notes,
        Self::Settings,
    ];

    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::Tables => "Tables",
            Self::Pictures => "Pictures",
            Self::Files => "Files",
            Self::Scripts => "Scripts",
            Self::Notes => "Notes",
            Self::Settings => "Settings",
        }
    }

    /// The group of an entry; one of a kind this build does not know stands with the files.
    pub(crate) fn of(entry: &EntryInfoOwned) -> Self {
        match &entry.kind {
            EntryKindOwned::Table { .. } | EntryKindOwned::Grid { .. } => Self::Tables,
            EntryKindOwned::File { media_type } if media_type.as_str().starts_with("image/") => Self::Pictures,
            EntryKindOwned::File { media_type } if media_type.as_str() == "text/markdown" => Self::Notes,
            EntryKindOwned::Script { .. } => Self::Scripts,
            // a script of another place has no number here
            EntryKindOwned::File { .. } if entry.path.0.starts_with(DataRoot::Scripts.prefix()) => Self::Scripts,
            EntryKindOwned::Setting => Self::Settings,
            EntryKindOwned::File { .. } | EntryKindOwned::Recipe { .. } | EntryKindOwned::Unknown(_) => Self::Files,
        }
    }

    /// Its sign.
    pub(crate) const fn icon(self) -> &'static str {
        match self {
            Self::Tables => ph::TABLE,
            Self::Pictures => ph::IMAGE,
            Self::Files => ph::FILE,
            Self::Scripts => ph::FILE_CODE,
            Self::Notes => ph::NOTE,
            Self::Settings => ph::SLIDERS_HORIZONTAL,
        }
    }

    /// The colour of its sign.
    pub(crate) const fn colour(self, tokens: &Tokens) -> Color32 {
        let [first, second, third, _, fifth] = tokens.colors.cat;
        match self {
            Self::Tables => third,
            Self::Pictures => second,
            Self::Scripts => first,
            Self::Notes => fifth,
            Self::Files | Self::Settings => tokens.colors.text_muted,
        }
    }

    /// What goes there, while nothing does.
    const fn hint(self) -> &'static str {
        match self {
            Self::Tables => "Sweeps, measurements, CSV files",
            Self::Pictures => "Photos of the set-up, scope pictures",
            Self::Files => "Datasheets, firmware, any other file",
            Self::Scripts => "Programs, analyses and decoders",
            Self::Notes => "What was done, and what came out",
            Self::Settings => "What holds for all who open the project",
        }
    }

    /// What its "+" does, and the name of that control.
    const fn plus(self) -> (Act, &'static str) {
        match self {
            Self::Tables => (Act::NewTable, "Add a table"),
            Self::Pictures => (Act::KeepFile, "Add a picture"),
            Self::Files => (Act::KeepFile, "Add a file"),
            Self::Scripts => (Act::NewScript, "Add a script"),
            Self::Notes => (Act::NewNote, "Add a note"),
            Self::Settings => (Act::SetSetting, "Add a setting"),
        }
    }
}

/// The groups that stand the other way than they start: every group starts open but Settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Folds(BTreeSet<String>);

impl Folds {
    pub(crate) fn is_open(&self, group: &Group) -> bool {
        (group.kind == Some(Kind::Settings)) == self.0.contains(&group.key)
    }

    pub(crate) fn turn(&mut self, group: &Group) {
        if !self.0.remove(&group.key) && self.0.len() < TURNED_MAX {
            self.0.insert(group.key.clone());
        }
    }
}

/// Some entries under one title.
pub(crate) struct Group {
    /// What its fold is remembered by.
    key: String,
    pub(crate) title: String,
    /// Its kind, while the list is grouped by it.
    pub(crate) kind: Option<Kind>,
    /// Its lines, ready to draw.
    pub(crate) lines: Vec<Line>,
}

/// The path of `entry` below its root, as a line shows it: characters that do not show are written out.
pub(crate) fn name(entry: &EntryInfoOwned) -> String {
    sw_panels::shown(below_root(entry))
}

/// The path of `entry` below its root, as it is.
pub(crate) fn below_root(entry: &EntryInfoOwned) -> &str {
    let path = entry.path.0.as_str();
    DataRoot::split(path).map_or(path, |(_, rest)| rest)
}

/// Who made `entry`, in words.
pub(crate) fn maker(entry: &EntryInfoOwned) -> String {
    let name = entry.by_name.as_ref().map(|name| sw_panels::shown(name));
    name.unwrap_or_else(|| "Maker not known".to_owned())
}

/// The one fact a line gives: the rows of a table, the use of a script, else the size.
pub(crate) fn fact(entry: &EntryInfoOwned) -> String {
    match &entry.kind {
        EntryKindOwned::Table { rows, .. } if rows.get() == 1 => "1 row".to_owned(),
        EntryKindOwned::Table { rows, .. } => format!("{} rows", rows.get()),
        EntryKindOwned::Grid { cells, .. } => format!("{} cells", cells.get()),
        EntryKindOwned::Script { used_as, .. } => used_for(*used_as).to_owned(),
        EntryKindOwned::Recipe { steps } if steps.get() == 1 => "1 step".to_owned(),
        EntryKindOwned::Recipe { steps } => format!("{} steps", steps.get()),
        EntryKindOwned::Setting | EntryKindOwned::File { .. } | EntryKindOwned::Unknown(_) => bytes_text(entry.size.get()),
    }
}

/// What a script of the use `used_as` is, in a word.
fn used_for(used_as: ScriptUse) -> &'static str {
    match used_as {
        ScriptUse::Program => "program",
        ScriptUse::Analysis => "analysis",
        ScriptUse::Decoder => "decoder",
        ScriptUse::Look => "look",
        ScriptUse::Unknown(_) => "script",
    }
}

/// What a person must know of `entry` before they use it, each in a word with its sentence.
pub(crate) fn marks(entry: &EntryInfoOwned) -> Vec<Mark> {
    let state = match &entry.state {
        EntryStateOwned::Whole => None,
        EntryStateOwned::Growing => Some(Mark::new("being written", Tone::Accent, "Rows still arrive")),
        EntryStateOwned::EndedEarly => Some(Mark::new("ended early", Tone::Warn, "Whoever wrote it stopped before the end")),
        EntryStateOwned::Damaged { why } => {
            let why = format!("Part of it cannot be read: {}", sw_panels::shown(why));
            Some(Mark::new("damaged", Tone::Crit, why))
        }
        EntryStateOwned::Unknown(_) => Some(Mark::new("state unknown", Tone::Warn, "A later version wrote it")),
    };
    let stale = entry.is_stale.then(|| Mark::new("stale", Tone::Warn, "What it was made from changed since"));
    let outside =
        (entry.is_from_outside == Some(true)).then(|| Mark::new("from outside", Tone::Accent, "It came from another person or place"));
    let is_old = matches!(entry.kind, EntryKindOwned::Script { is_old: true, .. });
    let old = is_old.then(|| Mark::new("older version", Tone::Warn, "It is only read from there and does not run"));
    state.into_iter().chain(old).chain(stale).chain(outside).collect()
}

fn line(entry: &EntryInfoOwned, name: String, said: &Said) -> Line {
    Line {
        path: entry.path.clone(),
        name,
        kind: Kind::of(entry),
        fact: said.fact(entry).unwrap_or_else(|| fact(entry)),
        marks: marks(entry).into_iter().chain(said.mark(entry)).collect(),
    }
}

/// `entries`, of which `said` is what the settings say, in groups, in the order they came in. Grouped by kind, each kind has its group, also without an entry.
pub(crate) fn arranged(entries: &[EntryInfoOwned], said: &Said, by: By) -> Vec<Group> {
    if by == By::Kind {
        let of = |kind| {
            entries
                .iter()
                .filter(move |entry| Kind::of(entry) == kind)
                .map(|entry| line(entry, name(entry), said))
        };
        return Kind::ALL
            .map(|kind| Group {
                key: kind.title().to_owned(),
                title: kind.title().to_owned(),
                kind: Some(kind),
                lines: of(kind).collect(),
            })
            .into();
    }
    let mut groups: BTreeMap<String, Vec<Line>> = BTreeMap::new();
    for entry in entries {
        let (title, name) = match (by, below_root(entry).rsplit_once('/')) {
            (By::Folder, Some((folder, name))) => (sw_panels::shown(folder), sw_panels::shown(name)),
            (By::Folder, None) => ("Not in a folder".to_owned(), name(entry)),
            _ => (maker(entry), name(entry)),
        };
        groups.entry(title).or_default().push(line(entry, name, said));
    }
    let group = |(title, lines): (String, Vec<Line>)| Group { key: format!("{by:?} {title}"), title, kind: None, lines };
    groups.into_iter().map(group).collect()
}

/// What happened in the list.
#[derive(Default)]
pub(crate) struct Did {
    /// The line clicked, and how it picks.
    pub(crate) picked: Option<(DataPathOwned, Way)>,
    pub(crate) act: Option<Act>,
}

/// What the groups are drawn by.
pub(crate) struct Draw<'a> {
    /// The lines picked.
    pub(crate) picks: &'a Picks,
    /// The line picked is to be scrolled to.
    pub(crate) reveals: bool,
    /// What the project keeps in the way of an older version.
    pub(crate) old: OldItems,
    /// What an empty group says in place of what goes there.
    pub(crate) says: Option<&'static str>,
    /// Why an action is off for the entry at a path, together with those picked where it is one of them.
    pub(crate) off: &'a dyn Fn(Act, &DataPathOwned) -> Option<&'static str>,
    /// Draws what modules have for the entry at a path at the end of its menu, and follows what is chosen there.
    pub(crate) more: &'a dyn Fn(&mut Ui, &DataPathOwned),
}

/// Says what of an older version the project keeps unused, with the button that brings it in; nothing where there is none.
fn old_ui(ui: &mut Ui, old: OldItems) -> Option<Act> {
    let scripts = match old.scripts.get() {
        0 => None,
        1 => Some("1 script".to_owned()),
        many => Some(format!("{many} scripts")),
    };
    let says = match (scripts, old.has_export_settings) {
        (None, false) => return None,
        (None, true) => "Export settings from an older version. They do not hold from there.".to_owned(),
        (Some(scripts), false) => format!("{scripts} from an older version. They do not run from there."),
        (Some(scripts), true) => format!("{scripts} and export settings from an older version. They do not run or hold from there."),
    };
    notice(ui, Tone::Warn, says);
    let button = ActionButton::new(Act::BringInOld.label(), Act::BringInOld.help()).disabled_because(Act::BringInOld.off());
    ui.add(button).clicked().then_some(Act::BringInOld)
}

/// Draws `groups` one below the other.
pub(crate) fn ui(ui: &mut Ui, groups: &[Group], folds: &mut Folds, draw: &Draw<'_>) -> Did {
    let mut did = Did::default();
    ui.spacing_mut().item_spacing.y = 0.0;
    let gap = ui.tokens().space.s;
    did.act = old_ui(ui, draw.old);
    for group in groups {
        let is_open = folds.is_open(group);
        let plus = group.kind.map(|kind| {
            let (act, name) = kind.plus();
            (act, bar::plus(act, name.to_owned()))
        });
        let head = row::Head {
            title: &group.title,
            kind: group.kind,
            count: Count::new(group.lines.len() as u64),
            is_open,
        };
        let (turned, added) = row::head(ui, &head, plus);
        if turned {
            folds.turn(group);
        }
        did.act = did.act.or(added);
        if !is_open {
            continue;
        }
        if let Some(line) = row::lines(ui, &group.lines, draw) {
            did.act = did.act.or(line.act);
            did.picked = line.pick.or(did.picked);
        }
        if let (true, Some(kind)) = (group.lines.is_empty(), group.kind) {
            row::faint(ui, draw.says.unwrap_or_else(|| kind.hint()));
        }
        if group.kind == Some(Kind::Settings) && draw.says.is_none() {
            settings::keys(ui, &group.lines);
        }
        ui.add_space(gap);
    }
    did
}
