//! Every command by its path, from the models of the API and of the devices.
//!
//! A device's model is untrusted input: the depth, the items looked at and the commands kept are bounded.

use crate::complete::words::{After, words};
use crate::help::shape::{is_name, key, quoted};
use crate::output::clipped;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::ptr;
use std::sync::Arc;
use sw_api_types::{Effects, PATH_MAX};
use sw_script_api::ScriptUse;
use wire_weaver::by_path::PathOp;
use wire_weaver::slot::TaggedApi;
use wire_weaver::ww_api::mount::ApiTag;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned, ArgumentOwned, FieldsOwned, TypeOwned};

/// Most commands of the app, and of each device: one that has more takes no room from the others.
pub const COMMANDS_MAX: usize = 16_384;
/// Deepest path.
const DEPTH_MAX: usize = 16;
/// Most items looked at while a model is added: one that names itself again and again ends there.
const LOOKS_MAX: usize = 65_536;
/// Stands for any index in a path.
pub const ANY_INDEX: &str = "[*]";
/// The area the devices are in: a script writes `pw0` for `devices.pw0`.
const DEVICES: &str = "devices";
/// What [DEVICES] holds.
const DEVICES_ABOUT: &str = "The connected devices by their roles.";
/// Longest name [Table::nearest] looks for; a longer one is near to nothing.
const NEAR_NAME_MAX: usize = 64;
/// Most bytes of a first sentence, and of each line it is read from.
const ABOUT_MAX: usize = 512;
/// Most lines a first sentence is read from.
const ABOUT_LINES_MAX: usize = 64;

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
    /// An array of areas, properties, streams or sinks: reading it gives its valid indices.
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
    /// Its item in [Self::model], one for all the paths that lead to it.
    pub item: Arc<ApiItemOwned>,
    /// The model it is in.
    pub model: Arc<ApiBundleOwned>,
    /// The tag of that model's API, which each request of a device's command carries; `None` for the app's own commands and
    /// for an API without a hash.
    tag: Option<ApiTag>,
    /// Whether it is a device's, not the app's own.
    pub is_of_device: bool,
    steps: Vec<Step>,
}

impl Command {
    /// `op` as it goes out by path: a device's slot learns which API it was built for, and refuses it in any other.
    pub(crate) fn tagged(&self, op: PathOp) -> PathOp {
        match self.tag {
            Some(tag) => op.in_mount(tag),
            None => op,
        }
    }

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
            _ if self.kind == CommandKind::Array => &[],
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
    /// The prefixes that are areas or devices, not commands (`session`, `devices.pw0`, `devices.pw0.uart[*]`), with their
    /// docs' first sentence.
    areas: BTreeMap<String, String>,
    /// The prefix of each model added, and whether some of its commands were left out.
    added: BTreeMap<String, bool>,
    /// The hash of the API loaded in each slot of a device, by the slot's index in [DEVICES] (DEV-40).
    loaded: BTreeMap<u32, Vec<u8>>,
}

/// Where a walk of a model is.
struct Walk {
    model: Arc<ApiBundleOwned>,
    tag: Option<ApiTag>,
    is_of_device: bool,
    looks: usize,
    kept: usize,
    is_cut: bool,
    /// The items kept so far, by where they are in the model: a level reached by many paths is held once.
    items: BTreeMap<*const ApiItemOwned, Arc<ApiItemOwned>>,
}

impl Table {
    /// Adds the commands of `model` under `prefix`, empty or ending with a dot; `ids` lead to its root. An item whose
    /// name is no name in a script is left out, with all below it.
    pub fn add(&mut self, prefix: &str, ids: &[u32], model: &Arc<ApiBundleOwned>) {
        self.add_tagged(prefix, ids, &TaggedApi { model: model.clone(), tag: None, load: None });
    }

    /// As [Self::add], for the model of a device's slot: each request of its commands carries the tag it came with.
    pub(crate) fn add_tagged(&mut self, prefix: &str, ids: &[u32], TaggedApi { model, tag, .. }: &TaggedApi) {
        let steps: Vec<Step> = ids.iter().copied().map(Step::Id).collect();
        let mut walk = Walk {
            model: model.clone(),
            tag: *tag,
            is_of_device: !prefix.is_empty(),
            looks: 0,
            kept: 0,
            is_cut: false,
            items: BTreeMap::new(),
        };
        if let Some(area) = prefix.strip_suffix('.') {
            if area.split_once('.').is_some_and(|(first, _)| first == DEVICES) {
                self.areas.insert(DEVICES.to_owned(), DEVICES_ABOUT.to_owned());
            }
            // the areas a slot of a device is in: `devices.box.ext` of `devices.box.ext.cast`
            let inner = area.match_indices('.').skip(1).map(|(at, _)| &area[..at]);
            for above in inner {
                self.areas.entry(above.to_owned()).or_default();
            }
            self.areas.insert(area.to_owned(), String::new());
        }
        let model = model.clone();
        self.level(&mut walk, &model.root, prefix, &steps);
        self.added.insert(prefix.to_owned(), walk.is_cut);
    }

    /// Notes that the commands of the slot of a device at `at` are those of the API with `hash`.
    pub(crate) fn note_loaded(&mut self, at: u32, hash: Vec<u8>) {
        self.loaded.insert(at, hash);
    }

    /// The hash of the API whose commands this table has for the slot at `at`; `None` for a device itself.
    pub(crate) fn loaded(&self, at: u32) -> Option<&[u8]> {
        self.loaded.get(&at).map(Vec::as_slice)
    }

    fn level(&mut self, walk: &mut Walk, level: &ApiLevelOwned, prefix: &str, steps: &[Step]) {
        for item in &level.items {
            walk.looks += 1;
            if walk.looks > LOOKS_MAX || walk.kept >= COMMANDS_MAX || steps.len() >= DEPTH_MAX * 2 {
                walk.is_cut = true;
                return;
            }
            let path = format!("{prefix}{}", item.ident);
            // a name with other signs would be code of its own where a completion writes it
            if path.len() > PATH_MAX || !is_name(&item.ident) {
                walk.is_cut = true;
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
                    let element = format!("{path}{ANY_INDEX}");
                    self.areas.insert(element.clone(), first_sentence(&item.docs));
                    format!("{element}.")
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
        if !item.is_array() {
            return self.keep(walk, item, (path, kind), steps);
        }
        self.keep(walk, item, (path.clone(), CommandKind::Array), steps.clone());
        // Rhai calls nothing on an index, `led[1](5)`: an array of what takes arguments has only its indices
        if !matches!(item.kind, ApiItemKindOwned::Method { .. } | ApiItemKindOwned::StreamFn { .. }) {
            steps.push(Step::Index);
            self.keep(walk, item, (format!("{path}{ANY_INDEX}"), kind), steps);
        }
    }

    fn keep(&mut self, walk: &mut Walk, item: &ApiItemOwned, (path, kind): (String, CommandKind), steps: Vec<Step>) {
        let effects = match kind {
            CommandKind::Array => Effects::READ,
            _ => sw_actors::counted(item.effects()),
        };
        let model = walk.model.clone();
        let command = Command {
            path: path.clone(),
            kind,
            effects,
            item: walk.items.entry(ptr::from_ref(item)).or_insert_with(|| Arc::new(item.clone())).clone(),
            model,
            tag: walk.tag,
            is_of_device: walk.is_of_device,
            steps,
        };
        walk.kept += 1;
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

    /// Whether `path` is an area, a device or an element of an array of areas, which has commands below it.
    #[must_use]
    pub fn is_area(&self, path: &str) -> bool {
        let Some((pattern, _)) = pattern_of(path) else { return false };
        self.areas.contains_key(&pattern)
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
            // `led[*]` alone is an element of an array of values, with nothing below it
            let is_area = rest.contains('.');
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

    /// `path` as a script writes it, `devices["bench-left"].led`: a role that is no name in a script, or a word of the
    /// language, stands in brackets. Any other path stays as it is.
    #[must_use]
    pub fn spelled(&self, path: &str) -> String {
        let from_role = path.strip_prefix(DEVICES).and_then(|rest| rest.strip_prefix('.')).unwrap_or(path);
        let (role, rest) = from_role.split_at(from_role.find(['.', '[']).unwrap_or(from_role.len()));
        if key(role) == role || !self.areas.contains_key(&format!("{DEVICES}.{role}")) {
            path.to_owned()
        } else {
            format!("{DEVICES}[{}]{rest}", quoted(role))
        }
    }

    /// `path` as the table has it: with [ANY_INDEX] for each index, whatever stands in it, `.name` for `["name"]`, and
    /// with `devices.` before a role. It need not name anything.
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
    /// `devices.pw0.dac.set_leevl`. `None` when nothing is near, or when every part names something.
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
                // the language has functions of its own there, such as `session.wait_error`
                let is_here = |after: After| matches!(after, After::Name(before) if before == area);
                let of_language = words(ScriptUse::Program).filter(|word| is_here(word.after)).map(|word| word.name);
                let names: Vec<&str> = known.iter().map(|below| below.name).chain(of_language).collect();
                return if names.contains(&name) {
                    None
                } else {
                    nearest_of(name, names.into_iter())
                };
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

    /// The path of each area, by path.
    pub fn areas(&self) -> impl Iterator<Item = &str> {
        self.areas.keys().map(String::as_str)
    }

    /// Whether some commands were left out: the models hold more than the table.
    #[must_use]
    pub fn is_cut(&self) -> bool {
        self.added.values().any(|is_cut| *is_cut)
    }

    /// Whether commands were left out where `path` leads: of its device, or of the app. A name not found there may be one
    /// of them.
    #[must_use]
    pub fn is_cut_at(&self, path: &str) -> bool {
        let path = format!("{}.", self.rooted(path));
        let holding = self.added.iter().filter(|(prefix, _)| path.starts_with(prefix.as_str()));
        holding.max_by_key(|(prefix, _)| prefix.len()).is_some_and(|(_, is_cut)| *is_cut)
    }
}

/// `path` with [ANY_INDEX] for each index, and the indices, `None` for one that is [ANY_INDEX] already. `None` for a
/// path whose brackets hold something else.
pub(crate) fn pattern_of(path: &str) -> Option<(String, Vec<Option<u32>>)> {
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

/// `path` with [ANY_INDEX] for each index, whatever stands in the brackets; a name in quotes there is `.name`.
pub(crate) fn stars(path: &str) -> String {
    let mut stars = String::with_capacity(path.len());
    let mut rest = path;
    while let Some((before, within)) = rest.split_once('[') {
        stars.push_str(before);
        let (index, after) = within.split_at(closing(within));
        match name_in(index) {
            Some(name) => stars.extend([".", name]),
            None => stars.push_str(ANY_INDEX),
        }
        rest = after.strip_prefix(']').unwrap_or(after);
    }
    stars.push_str(rest);
    stars
}

/// Where the bracket opened before `within` closes; its end when it does not.
fn closing(within: &str) -> usize {
    let mut depth = 0_usize;
    for (at, c) in within.char_indices() {
        match c {
            '[' => depth += 1,
            ']' if depth == 0 => return at,
            ']' => depth -= 1,
            _ => {}
        }
    }
    within.len()
}

/// The name the index `index` is, as `"bench-left"`; `None` for any other index.
fn name_in(index: &str) -> Option<&str> {
    let name = index.trim().strip_prefix('"')?.strip_suffix('"')?;
    let is_plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
    is_plain.then_some(name)
}

/// The first sentence of `docs`, whose lines are one paragraph up to the first empty one. The docs may be a device's:
/// only their start is read, and at most [ABOUT_MAX] bytes are given.
pub(crate) fn first_sentence(docs: &[String]) -> String {
    let lines = docs.iter().take(ABOUT_LINES_MAX).map(|line| clipped(line, ABOUT_MAX).trim());
    let lines: Vec<&str> = lines.skip_while(|line| line.is_empty()).take_while(|line| !line.is_empty()).collect();
    let text = lines.join(" ");
    // a capital after it, so `e.g. 5 V` ends nothing
    let end = text
        .match_indices(". ")
        .find(|(at, _)| text[at + 2..].starts_with(|c: char| !c.is_lowercase() && !c.is_ascii_digit()));
    clipped(end.map_or(text.as_str(), |(at, _)| &text[..=at]), ABOUT_MAX).to_owned()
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
mod tests;
