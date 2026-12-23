//! Every command by its path, from the models of the API and of the devices.
//!
//! A device's model is untrusted input: the depth, the items looked at and the commands kept are bounded.

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api_types::{Effects, PATH_MAX};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned, ArgumentOwned, FieldsOwned, TypeOwned};

/// Most commands in a table.
pub const COMMANDS_MAX: usize = 16_384;
/// Deepest path.
const DEPTH_MAX: usize = 16;
/// Most items looked at while a model is added: one that names itself again and again ends there.
const LOOKS_MAX: usize = 65_536;
/// Stands for any index in a path.
pub const ANY_INDEX: &str = "[*]";
/// The area the devices are in: a script writes `pw0` for `devices.pw0`.
const DEVICES: &str = "devices";
/// Longest name [Table::nearest] looks for; a longer one is near to nothing.
const NEAR_NAME_MAX: usize = 64;

/// What a path names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    /// A method.
    Method,
    /// A property, read or written.
    Property,
    /// A stream to read.
    Stream,
    /// A sink to write to.
    Sink,
    /// A resource array: reading it gives its valid indices.
    Array,
}

/// One id on the way to an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// An item's id, or a known index.
    Id(u32),
    /// The next index of the path.
    Index,
}

/// One command.
#[derive(Debug, Clone)]
pub struct Command {
    /// Its path, with [ANY_INDEX] for each index.
    pub path: String,
    /// What it is.
    pub kind: CommandKind,
    /// Its effects; none declared, or one this app does not know, counts as destructive.
    pub effects: Effects,
    /// Its item in [Self::model].
    pub item: ApiItemOwned,
    /// The model it is in.
    pub model: Arc<ApiBundleOwned>,
    /// Whether it is a device's, not the app's own.
    pub is_of_device: bool,
    steps: Vec<Step>,
}

impl Command {
    /// The first line of its docs.
    #[must_use]
    pub fn summary(&self) -> &str {
        self.item.docs.first().map_or("", |line| line.trim())
    }

    /// The first sentence of its docs.
    #[must_use]
    pub fn about(&self) -> String {
        first_sentence(&self.item.docs)
    }

    /// Its arguments as the model has them; none for what takes none.
    #[must_use]
    pub fn params(&self) -> &[ArgumentOwned] {
        match &self.item.kind {
            ApiItemKindOwned::Method { args, .. } | ApiItemKindOwned::StreamFn { args, .. } => args,
            _ => &[],
        }
    }

    /// The names of its arguments, in order; none for what takes none. One flattened argument gives its fields.
    #[must_use]
    pub fn args(&self) -> Vec<&str> {
        let params = self.params();
        if let [only] = params
            && only.is_flatten()
            && let Ok(TypeOwned::Struct(of)) = only.ty.get_in_line(&self.model)
            && let FieldsOwned::Named(fields) = &of.fields
        {
            return fields.iter().filter_map(|field| field.ident.as_deref()).collect();
        }
        params.iter().map(|arg| arg.ident.as_str()).collect()
    }
}

/// A path found: its command and the ids a request by path takes.
#[derive(Debug, Clone)]
pub struct Found<'t> {
    /// The command.
    pub command: &'t Command,
    /// The ids from the root, with the path's indices.
    // spirit-level: allow(exact-units-plain-number) the ids of a wire_weaver path, which mixes items and indices
    pub ids: Vec<u32>,
}

/// A name one level below an area.
#[derive(Debug, Clone, Copy)]
pub struct Below<'t> {
    /// The name, without an index.
    pub name: &'t str,
    /// The command it is; `None` for an area.
    pub command: Option<&'t Command>,
    /// Whether commands lie below it.
    pub is_area: bool,
}

/// Every command by its path.
#[derive(Debug, Clone, Default)]
pub struct Table {
    commands: BTreeMap<String, Command>,
    /// The prefixes that are areas or devices, not commands (`session`, `devices.pw0`), with their docs' first sentence.
    areas: BTreeMap<String, String>,
    cut: bool,
}

/// Where a walk of a model is.
struct Walk {
    model: Arc<ApiBundleOwned>,
    is_of_device: bool,
    looks: usize,
}

impl Table {
    /// Adds the commands of `model` under `prefix`, empty or ending with a dot; `ids` lead to its root.
    // spirit-level: allow(exact-units-plain-number) the ids of a wire_weaver path, which mixes items and indices
    pub fn add(&mut self, prefix: &str, ids: &[u32], model: &Arc<ApiBundleOwned>) {
        let steps: Vec<Step> = ids.iter().copied().map(Step::Id).collect();
        let mut walk = Walk {
            model: model.clone(),
            is_of_device: !prefix.is_empty(),
            looks: 0,
        };
        if let Some(area) = prefix.strip_suffix('.') {
            self.areas.insert(area.to_owned(), String::new());
        }
        let model = model.clone();
        self.level(&mut walk, &model.root, prefix, &steps);
    }

    fn level(&mut self, walk: &mut Walk, level: &ApiLevelOwned, prefix: &str, steps: &[Step]) {
        for item in &level.items {
            walk.looks += 1;
            if walk.looks > LOOKS_MAX || self.commands.len() >= COMMANDS_MAX || steps.len() >= DEPTH_MAX * 2 {
                self.cut = true;
                return;
            }
            let path = format!("{prefix}{}", item.ident);
            if path.len() > PATH_MAX {
                self.cut = true;
                continue;
            }
            let mut steps = steps.to_vec();
            steps.push(Step::Id(item.id.0));
            self.item(walk, item, path, steps);
        }
    }

    fn item(&mut self, walk: &mut Walk, item: &ApiItemOwned, path: String, mut steps: Vec<Step>) {
        let kind = match &item.kind {
            ApiItemKindOwned::Keys { .. } | ApiItemKindOwned::Mount { .. } => return,
            ApiItemKindOwned::Trait { .. } => {
                let model = walk.model.clone();
                // a level the model does not hold has no commands to name
                let Ok(inner) = item.get_as_level(&model) else { return };
                let below = if item.is_array() {
                    self.keep(walk, item, (path.clone(), CommandKind::Array), steps.clone());
                    steps.push(Step::Index);
                    format!("{path}{ANY_INDEX}.")
                } else {
                    self.areas.insert(path.clone(), first_sentence(&item.docs));
                    format!("{path}.")
                };
                return self.level(walk, inner, &below, &steps);
            }
            ApiItemKindOwned::Method { .. } => CommandKind::Method,
            ApiItemKindOwned::Property { .. } => CommandKind::Property,
            ApiItemKindOwned::Stream { is_up: false, .. } | ApiItemKindOwned::FlowSink { .. } => CommandKind::Sink,
            ApiItemKindOwned::Stream { .. } | ApiItemKindOwned::StreamFn { .. } => CommandKind::Stream,
        };
        self.keep(walk, item, (path, kind), steps);
    }

    fn keep(&mut self, walk: &Walk, item: &ApiItemOwned, (path, kind): (String, CommandKind), steps: Vec<Step>) {
        let effects = match kind {
            CommandKind::Array => Effects::READ,
            _ => sw_actors::counted(item.effects()),
        };
        let model = walk.model.clone();
        let command = Command {
            path: path.clone(),
            kind,
            effects,
            item: item.clone(),
            model,
            is_of_device: walk.is_of_device,
            steps,
        };
        self.commands.insert(path, command);
    }

    /// The command `path` names, whose indices are numbers or [ANY_INDEX].
    #[must_use]
    pub fn command(&self, path: &str) -> Option<&Command> {
        let (pattern, _) = pattern_of(path)?;
        self.commands.get(&pattern)
    }

    /// The command `path` names with a number for each index, and the ids that lead to it.
    #[must_use]
    pub fn find(&self, path: &str) -> Option<Found<'_>> {
        let (pattern, indices) = pattern_of(path)?;
        let command = self.commands.get(&pattern)?;
        let mut indices = indices.into_iter();
        let ids = command.steps.iter().map(|step| match step {
            Step::Id(id) => Some(*id),
            Step::Index => indices.next().flatten(),
        });
        let ids: Option<Vec<u32>> = ids.collect();
        Some(Found { command, ids: ids? })
    }

    /// Whether `path` is an area, a device or an element of an array, which has commands below it.
    #[must_use]
    pub fn is_area(&self, path: &str) -> bool {
        let Some((pattern, _)) = pattern_of(path) else { return false };
        let element = pattern.strip_suffix(ANY_INDEX).is_some_and(|array| self.commands.contains_key(array));
        element || self.areas.contains_key(&pattern)
    }

    /// The commands whose path starts with `prefix`, by path.
    pub fn starts<'t>(&'t self, prefix: &'t str) -> impl Iterator<Item = &'t Command> {
        self.commands
            .range(prefix.to_owned()..)
            .map(|(_, command)| command)
            .take_while(move |command| command.path.starts_with(prefix))
    }

    /// The first sentence of the docs of the area `path`; empty for one without docs, such as a device.
    #[must_use]
    pub fn area_about(&self, path: &str) -> &str {
        self.areas.get(&stars(path)).map_or("", String::as_str)
    }

    /// The names one level below the area `area`, by name; those at the top for an empty one.
    #[must_use]
    pub fn below<'t>(&'t self, area: &str) -> Vec<Below<'t>> {
        let mut prefix = stars(area);
        if !prefix.is_empty() {
            prefix.push('.');
        }
        let mut names: BTreeMap<&'t str, Below<'t>> = BTreeMap::new();
        let commands = self.commands.range(prefix.clone()..).take_while(|(path, _)| path.starts_with(&prefix));
        for (path, command) in commands {
            let rest = &path[prefix.len()..];
            let end = rest.find(['.', '[']).unwrap_or(rest.len());
            let name = &rest[..end];
            let is_area = end < rest.len();
            let command = (!is_area).then_some(command);
            match names.entry(name) {
                Entry::Vacant(free) => {
                    free.insert(Below { name, command, is_area });
                }
                Entry::Occupied(mut known) => {
                    let known = known.get_mut();
                    known.is_area |= is_area;
                    known.command = known.command.or(command);
                }
            }
        }
        names.into_values().collect()
    }

    /// The areas a script names without `devices.` before them: the roles of the devices.
    #[must_use]
    pub fn roles(&self) -> Vec<Below<'_>> {
        let mut roles = self.below(DEVICES);
        roles.retain(|below| below.command.is_none());
        roles
    }

    /// `path` as the table has it: with [ANY_INDEX] for each index, whatever stands in it, and with `devices.` before a
    /// role. It need not name anything.
    #[must_use]
    pub fn rooted(&self, path: &str) -> String {
        let path = stars(path);
        let first = &path[..path.find(['.', '[']).unwrap_or(path.len())];
        let device = format!("{DEVICES}.{first}");
        if !self.areas.contains_key(first) && self.areas.contains_key(&device) {
            format!("{DEVICES}.{path}")
        } else {
            path
        }
    }

    /// The name that was meant by the first part of `path` that names nothing: `set_level` for
    /// `devices.pw0.dac.set_levle`. `None` when nothing is near, or when every part names something.
    #[must_use]
    pub fn nearest(&self, path: &str) -> Option<String> {
        if path.len() > PATH_MAX {
            return None;
        }
        let path = self.rooted(path);
        let mut area = String::new();
        for part in path.split('.') {
            let name = part.trim_end_matches(ANY_INDEX);
            let mut known = self.below(&area);
            if !known.iter().any(|below| below.name == name) {
                if area.is_empty() {
                    known.extend(self.roles());
                }
                return nearest_of(name, known.iter().map(|below| below.name));
            }
            if !area.is_empty() {
                area.push('.');
            }
            area.push_str(part);
        }
        None
    }

    /// All commands, by path.
    pub fn iter(&self) -> impl Iterator<Item = &Command> {
        self.commands.values()
    }

    /// Whether some commands were left out: the models hold more than the table.
    #[must_use]
    pub fn is_cut(&self) -> bool {
        self.cut
    }
}

/// `path` with [ANY_INDEX] for each index, and the indices, `None` for one that is [ANY_INDEX] already. `None` for a
/// path whose brackets hold something else.
fn pattern_of(path: &str) -> Option<(String, Vec<Option<u32>>)> {
    let mut pattern = String::with_capacity(path.len());
    let mut indices = Vec::new();
    let mut rest = path;
    while let Some((before, after)) = rest.split_once('[') {
        let (index, after) = after.split_once(']')?;
        indices.push(if index == "*" { None } else { Some(index.parse().ok()?) });
        pattern.push_str(before);
        pattern.push_str(ANY_INDEX);
        rest = after;
    }
    pattern.push_str(rest);
    Some((pattern, indices))
}

/// `path` with [ANY_INDEX] for each index, whatever stands in the brackets.
pub(crate) fn stars(path: &str) -> String {
    let mut stars = String::with_capacity(path.len());
    let mut depth = 0_usize;
    for c in path.chars() {
        match c {
            '[' => {
                if depth == 0 {
                    stars.push_str(ANY_INDEX);
                }
                depth += 1;
            }
            ']' => depth = depth.saturating_sub(1),
            c if depth == 0 => stars.push(c),
            _ => {}
        }
    }
    stars
}

/// The first sentence of `docs`, whose lines are one paragraph up to the first empty one.
pub(crate) fn first_sentence(docs: &[String]) -> String {
    let lines = docs.iter().map(|line| line.trim()).skip_while(|line| line.is_empty());
    let lines: Vec<&str> = lines.take_while(|line| !line.is_empty()).collect();
    let text = lines.join(" ");
    // a capital after it, so `e.g. 5 V` ends nothing
    let end = text.match_indices(". ").find(|(at, _)| text[at + 2..].starts_with(|c: char| !c.is_lowercase() && !c.is_ascii_digit()));
    end.map_or(text.clone(), |(at, _)| text[..=at].to_owned())
}

/// The one of `names` nearest to `name`, when it is near: a third of its letters may be wrong.
fn nearest_of<'n>(name: &str, names: impl Iterator<Item = &'n str>) -> Option<String> {
    let meant: Vec<char> = name.chars().take(NEAR_NAME_MAX + 1).collect();
    if meant.is_empty() || meant.len() > NEAR_NAME_MAX {
        return None;
    }
    let wrong_max = (meant.len() / 3).max(1);
    names
        .filter_map(|known| {
            let letters: Vec<char> = known.chars().take(NEAR_NAME_MAX + 1).collect();
            // each letter more or less is one wrong
            let is_far = letters.len() > NEAR_NAME_MAX || letters.len().abs_diff(meant.len()) > wrong_max;
            let wrong = if is_far { return None } else { wrong_letters(&meant, &letters) };
            (wrong <= wrong_max).then_some((wrong, known))
        })
        .min()
        .map(|(_, known)| known.to_owned())
}

/// How many letters are wrong between `a` and `b`: one put in, left out or changed, or two neighbours swapped.
fn wrong_letters(a: &[char], b: &[char]) -> usize {
    // the row before the last one, the last one and the one being filled, each over `b`
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for (i, &from) in a.iter().enumerate() {
        let mut row = Vec::with_capacity(last.len());
        row.push(i + 1);
        for (j, &to) in b.iter().enumerate() {
            let mut wrong = (last[j] + usize::from(from != to)).min(last[j + 1] + 1).min(row[j] + 1);
            if i > 0 && j > 0 && from == b[j - 1] && a[i - 1] == to {
                wrong = wrong.min(before[j - 1] + 1);
            }
            row.push(wrong);
        }
        before = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// The app's own table with the API once more as the device `pw0`.
    fn with_device() -> Table {
        let mut table = crate::fake_table();
        let model = table.iter().next().expect("a command").model.clone();
        table.add("devices.pw0.", &[7, 0], &model);
        table
    }

    #[test]
    fn a_path_gives_its_pattern_and_indices() {
        assert_eq!(pattern_of("a.b[3].c[*]"), Some(("a.b[*].c[*]".to_owned(), vec![Some(3), None])));
        assert_eq!(pattern_of("a.b"), Some(("a.b".to_owned(), vec![])));
        for wrong in ["a[", "a[x]", "a[-1]", "a[4294967296]"] {
            assert_eq!(pattern_of(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_api_gives_its_commands_with_their_effects() {
        let table = crate::fake_table();
        let undo = table.find("session.history.undo").expect("a command");
        assert_eq!(undo.command.kind, CommandKind::Method);
        assert!(!undo.command.effects.is_read(), "undo changes the project");
        assert!(table.is_area("session.history"), "an area is no command");
        assert!(table.command("session.history").is_none(), "an area is no command");
        assert!(table.starts("session.").count() > 10, "the area's commands");
        assert!(!table.is_cut(), "the API fits");
    }
    #[test]
    fn a_table_is_made_well_within_a_frame() {
        let model = crate::fake_table().iter().next().expect("a command").model.clone();
        let from = Instant::now();
        let mut table = Table::default();
        table.add("", &[], &model);
        let took = from.elapsed();
        // expected: under 20 ms, a few in a release build; the limit is wide for a busy PC
        assert!(took < Duration::from_secs(1), "it took {took:?}");
        assert!(table.iter().count() > 100, "the whole API");
    }

    #[test]
    fn a_device_is_an_area_with_its_commands() {
        let table = with_device();
        let undo = table.find("devices.pw0.session.history.undo").expect("a command of the device");
        assert!(undo.command.is_of_device, "it came with the device");
        assert_eq!(undo.ids[..2], [7, 0], "the ids lead through the device");
        assert!(!table.command("session.history.undo").expect("a command").is_of_device, "the app's own");
        assert!(table.roles().iter().any(|role| role.name == "pw0"), "it has a role");
    }

    #[test]
    fn a_role_alone_stands_for_its_device() {
        let table = with_device();
        assert_eq!(table.rooted("pw0.uart[i + 1].config"), "devices.pw0.uart[*].config");
        assert_eq!(table.rooted("session.new"), "session.new", "an area of the app comes first");
        assert_eq!(table.rooted("nothing.here"), "nothing.here", "it need not name anything");
    }

    #[test]
    fn the_names_below_an_area_are_one_level_deep() {
        let table = crate::fake_table();
        let below = table.below("session");
        let history = below.iter().find(|below| below.name == "history").expect("an area");
        assert!(history.is_area && history.command.is_none(), "an area is no command");
        let new = below.iter().find(|below| below.name == "new").expect("a command");
        assert!(new.command.is_some() && !new.is_area, "a method has nothing below it");
        assert!(below.iter().all(|below| !below.name.contains(['.', '['])), "one level only");
        assert!(table.below("sess").is_empty(), "only a whole name is an area");
    }

    #[test]
    fn a_name_that_nearly_fits_gives_the_nearest() {
        let table = with_device();
        for (path, meant) in [
            ("session.history.udno", "undo"),
            ("session.histroy.undo", "history"),
            ("sesion.history.undo", "session"),
            ("pw0.session.history.und", "undo"),
            ("pw1.session.history.undo", "pw0"),
        ] {
            assert_eq!(table.nearest(path).as_deref(), Some(meant), "{path}");
        }
        for path in ["session.history.undo", "session.history", "session.qqqqqqqq", "", "session.", &"x".repeat(1000)] {
            assert_eq!(table.nearest(path), None, "{path}");
        }
    }

    #[test]
    fn wrong_letters_are_counted() {
        for (a, b, wrong) in [("level", "levle", 1), ("level", "level", 0), ("", "ab", 2), ("undo", "redo", 2), ("abc", "ac", 1)] {
            let (letters_a, letters_b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
            assert_eq!(wrong_letters(&letters_a, &letters_b), wrong, "{a} and {b}");
        }
    }

    #[test]
    fn the_first_sentence_may_span_lines() {
        let docs = |lines: &[&str]| lines.iter().map(|line| (*line).to_owned()).collect::<Vec<_>>();
        assert_eq!(first_sentence(&docs(&[" Sets the", " level, e.g. 5 V. Then waits."])), "Sets the level, e.g. 5 V.");
        assert_eq!(first_sentence(&docs(&["One line", "", "More."])), "One line", "a paragraph ends it");
        assert_eq!(first_sentence(&[]), "", "no docs");
    }
}
