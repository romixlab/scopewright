//! The commands an agent can reach, from the API's model and each mounted device's: a path resolved to its item,
//! the list, and one command described with its JSON Schema.

use crate::calls::size_of;
use crate::path::{self, PathError, Segment};
use crate::{FaceError, Root};
use core::num::NonZeroUsize;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use sw_api::{DeviceChanged, Scopewright as _};
use sw_commands::Unbuilt;
use sw_settings::ReplySize;
use sw_tree::hole_of;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, PathAnswer, PathOp};
use wire_weaver::slot::TaggedApi;
use wire_weaver::ww_api::mount::{ApiTag, MountNameOwned, MountPresenceOwned};
use wire_weaver::ww_api::prelude::MaxLen;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned, Effects};

/// Most names offered when a path names no item.
const NEAR_MAX: usize = 32;

/// The mount array at the root that holds the devices by role.
const DEVICES: &str = "devices";

/// What an area is, for a path that ends at one.
const AN_AREA: &str = "an area: list it to see its commands";

/// The key of the mark of a command this build refuses.
pub(crate) const NOT_BUILT: &str = "not_built";

/// The mark of the app's command `path`, if this build refuses it.
pub(crate) fn mark_of(path: &str) -> Option<&'static Unbuilt> {
    sw_commands::unbuilt().find(|mark| mark.path == path)
}

/// Why a path names no command the face calls.
#[derive(Debug)]
pub(crate) enum LookupError {
    /// The text is not a path.
    Path(PathError),
    /// No item by that name; `near` lists the names at that level.
    NoItem { path: String, near: Vec<String> },
    /// The path names something that is not called this way.
    NotCommand { path: String, what: &'static str },
    /// No device is mounted under the role.
    UnknownRole(String),
    /// The device under the role has no model the face could read.
    NoModel(String),
    /// A slot of a device that the app does not serve.
    UnknownSlot(String),
    /// Nothing is loaded in a slot of a device.
    EmptySlot(String),
}

impl core::fmt::Display for LookupError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Path(error) => error.fmt(f),
            Self::NoItem { path, near } if near.is_empty() => write!(f, "`{path}` names no command"),
            Self::NoItem { path, near } => write!(f, "`{path}` names no command; here are: {}", near.join(", ")),
            Self::NotCommand { path, what } => write!(f, "`{path}` is {what}"),
            Self::UnknownRole(role) => write!(f, "no device has the role `{role}`: `list` with prefix `devices` names them"),
            Self::NoModel(role) => write!(f, "the device `{role}` has no model yet: is it connected?"),
            Self::UnknownSlot(slot) => write!(f, "no device has a slot `{slot}` here: `list` with prefix `devices` names them"),
            Self::EmptySlot(slot) => write!(f, "nothing is loaded in the slot `{slot}` of the device"),
        }
    }
}

impl core::error::Error for LookupError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Path(error) => Some(error),
            _ => None,
        }
    }
}

/// What a path names.
pub(crate) enum Named {
    /// A method, property, stream or sink.
    Item(ApiItemOwned),
    /// A whole resource array: a read gives its valid indices.
    Array,
}

/// A path resolved against the models.
pub(crate) struct Target {
    /// The path as the face writes it.
    pub(crate) path: String,
    /// The item ids from the root, an element's index after its array's id, as a request by path takes them.
    pub(crate) ids: Vec<u32>,
    /// The model the item is in: the API's, or the mounted device's.
    pub(crate) model: Arc<ApiBundleOwned>,
    /// The tag of that model's API, which each request to a device carries; `None` for the API's own commands and for an
    /// API without a hash.
    tag: Option<ApiTag>,
    pub(crate) named: Named,
}

/// What an item counts as when called; empty or unknown bits count as destructive, as the gate counts them.
pub(crate) fn item_effects(item: &ApiItemOwned) -> Effects {
    sw_actors::counted(item.effects())
}

impl Target {
    /// Does `op` at the target as `cx`'s actor. A device that has another API than the one the path was resolved in refuses
    /// it, which is told in a plain sentence.
    pub(crate) async fn request(&self, root: &Root, cx: &CallContext, op: PathOp) -> Result<PathAnswer, FaceError> {
        let op = match self.tag {
            Some(tag) => op.in_mount(tag),
            None => op,
        };
        let answer = root.request(cx, &self.ids, op).await;
        answer.map_err(|error| FaceError::Call(DeviceChanged::told(error)))
    }
}

/// Where a walk is: the model and the trait items from its root to the level.
struct Place {
    api: TaggedApi,
    chain: Vec<u32>,
    within: Within,
}

/// Whose model a walk is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Within {
    App,
    Device,
    /// The API loaded in a slot of a device (DEV-40).
    Slot,
}

impl Place {
    fn level(&self) -> Result<&ApiLevelOwned, FaceError> {
        level_of(&self.api.model, &self.chain)
    }
}

fn level_of<'m>(model: &'m ApiBundleOwned, chain: &[u32]) -> Result<&'m ApiLevelOwned, FaceError> {
    let mut level = &model.root;
    for id in chain {
        let item = level
            .items
            .iter()
            .find(|item| item.id.0 == *id)
            .ok_or_else(|| FaceError::model("a level of the walk"))?;
        if let Some(hole) = hole_of(item, model) {
            return Err(FaceError::Model(hole.into()));
        }
        level = item.get_as_level(model).map_err(|error| FaceError::Model(error.into()))?;
    }
    Ok(level)
}

/// A path's segments and how far a walk has come.
struct Walk<'a> {
    text: &'a str,
    segments: Vec<Segment<'a>>,
    at: usize,
}

impl Walk<'_> {
    /// The path up to the segment the walk is at.
    fn walked(&self) -> String {
        text_of(&self.segments[..=self.at])
    }

    /// Whether the walk is at the path's last segment.
    fn last(&self) -> bool {
        self.at + 1 == self.segments.len()
    }

    /// The item the current segment names at `place`'s level; an index only on a resource array.
    fn item(&self, place: &Place) -> Result<ApiItemOwned, FaceError> {
        let level = place.level()?;
        let segment = &self.segments[self.at];
        let item = level
            .items
            .iter()
            .find(|item| item.ident == segment.name && !matches!(item.kind, ApiItemKindOwned::Keys { .. }));
        let Some(item) = item else {
            return Err(LookupError::NoItem { path: self.walked(), near: near(level) }.into());
        };
        if segment.index.is_some() && !(matches!(item.kind, ApiItemKindOwned::Trait { .. }) && item.is_array()) {
            let what = "not an array: it takes no `[index]`";
            return Err(LookupError::NotCommand { path: self.walked(), what }.into());
        }
        Ok(item.clone())
    }
}

/// Resolves `text` as `cx`'s actor sees the API: a device's model is read through the gate.
pub(crate) async fn resolve(root: &Root, cx: &CallContext, text: &str) -> Result<Target, FaceError> {
    let segments = path::parse(text).map_err(LookupError::Path)?;
    let mut walk = Walk { text, segments, at: 0 };
    let mut place = Place {
        api: TaggedApi { model: root_model(root)?, tag: None, load: None },
        chain: Vec::new(),
        within: Within::App,
    };
    let mut ids = Vec::new();
    while walk.at < walk.segments.len() {
        let item = walk.item(&place)?;
        match &item.kind {
            ApiItemKindOwned::Mount { .. } => {
                (place, ids) = enter(root, cx, &mut walk, (&place, &item), &ids).await?;
            }
            ApiItemKindOwned::Trait { .. } => {
                if let Some(named) = area(&walk, &item, &mut ids)? {
                    let TaggedApi { model, tag, .. } = place.api;
                    return Ok(Target { path: walk.walked(), ids, model, tag, named });
                }
                place.chain.push(item.id.0);
                walk.at += 1;
            }
            _ => return leaf(walk, item, ids, place.api),
        }
    }
    Err(LookupError::NotCommand { path: text.to_owned(), what: AN_AREA }.into())
}

/// Takes `walk` into what `mount`, an item of `place` at `ids`, leads to: where that is, with its ids.
async fn enter(
    root: &Root,
    cx: &CallContext,
    walk: &mut Walk<'_>,
    (place, mount): (&Place, &ApiItemOwned),
    ids: &[u32],
) -> Result<(Place, Vec<u32>), FaceError> {
    let entry = entry(walk, place, mount)?;
    let devices = ids.first().copied().unwrap_or(mount.id.0);
    let entered = mounted(root, cx, devices, &entry).await?;
    walk.at += entry.segments;
    Ok(entered)
}

/// The target of a method, property, stream or sink, which must end the path.
fn leaf(mut walk: Walk<'_>, item: ApiItemOwned, mut ids: Vec<u32>, api: TaggedApi) -> Result<Target, FaceError> {
    if !walk.last() {
        walk.at += 1;
        return Err(LookupError::NoItem { path: walk.walked(), near: Vec::new() }.into());
    }
    ids.push(item.id.0);
    let TaggedApi { model, tag, .. } = api;
    Ok(Target { path: walk.walked(), ids, model, tag, named: Named::Item(item) })
}

/// Steps into a trait item: `Some` when the path ends at a whole resource array, `None` to walk on.
fn area(walk: &Walk<'_>, item: &ApiItemOwned, ids: &mut Vec<u32>) -> Result<Option<Named>, LookupError> {
    ids.push(item.id.0);
    let index = walk.segments[walk.at].index;
    let what = match (item.is_array(), index, walk.last()) {
        (true, None, true) => return Ok(Some(Named::Array)),
        (true, None, false) => "an array: give the element, `name[i]`",
        (_, _, true) => AN_AREA,
        (_, index, false) => {
            ids.extend(index);
            return Ok(None);
        }
    };
    Err(LookupError::NotCommand { path: walk.walked(), what })
}

/// An entry of the devices that a path names.
struct Mounted {
    /// The role, or for a slot of its device `<role>.<slot>`.
    name: String,
    /// How many segments name it, from the mount the walk is at.
    segments: usize,
    within: Within,
}

/// The entry of the devices that `mount`, an item of `place`, leads to.
fn entry(walk: &Walk<'_>, place: &Place, mount: &ApiItemOwned) -> Result<Mounted, LookupError> {
    match place.within {
        Within::App => role(walk, mount),
        Within::Device => slot(walk, mount),
        Within::Slot => {
            let what = "a slot in a loaded module, which the app does not reach";
            Err(LookupError::NotCommand { path: walk.walked(), what })
        }
    }
}

/// The device whose role follows the mount the walk is at.
fn role(walk: &Walk<'_>, mount: &ApiItemOwned) -> Result<Mounted, LookupError> {
    if mount.ident != DEVICES {
        let what = "a mount the face does not reach";
        return Err(LookupError::NotCommand { path: mount.ident.clone(), what });
    }
    let Some(role) = walk.segments.get(walk.at + 1).filter(|role| role.index.is_none()) else {
        let what = "the devices by role: `devices.<role>.<command>`";
        return Err(LookupError::NotCommand { path: walk.walked(), what });
    };
    if walk.at + 2 == walk.segments.len() {
        let what = "a device: list it to see its commands";
        return Err(LookupError::NotCommand { path: walk.text.to_owned(), what });
    }
    Ok(Mounted { name: role.name.to_owned(), segments: 2, within: Within::Device })
}

/// The slot of a device the walk is at, by its own name or, in an array of slots, by the one that follows.
fn slot(walk: &Walk<'_>, mount: &ApiItemOwned) -> Result<Mounted, LookupError> {
    let segments = if mount.is_array() { 2 } else { 1 };
    let refused = |what| Err(LookupError::NotCommand { path: walk.walked(), what });
    let Some(named) = walk.segments.get(1..walk.at + segments) else {
        return refused("an array of slots: name one, `<slots>.<slot>.<command>`");
    };
    if named.iter().any(|segment| segment.index.is_some()) {
        return refused("a slot inside an array, which the app does not reach");
    }
    if walk.at + segments == walk.segments.len() {
        return refused("a slot of a device: list it to see its commands");
    }
    Ok(Mounted { name: text_of(named), segments, within: Within::Slot })
}

/// The model of `entry` with its tag, and its ids: the array's `devices`, the entry's index, the slot's `api`.
async fn mounted(root: &Root, cx: &CallContext, devices: u32, entry: &Mounted) -> Result<(Place, Vec<u32>), FaceError> {
    let served = root.inner();
    let (unknown, empty): (fn(String) -> LookupError, fn(String) -> LookupError) = match entry.within {
        Within::Slot => (LookupError::UnknownSlot, LookupError::EmptySlot),
        Within::App | Within::Device => (LookupError::UnknownRole, LookupError::NoModel),
    };
    // a name longer than a mount name is none of them
    let name = MaxLen::new(entry.name.clone()).map_err(|_long| unknown(entry.name.clone()))?;
    let index = served
        .devices_index_of(cx, MountNameOwned(name))
        .await
        .map_err(FaceError::Call)?
        .ok_or_else(|| unknown(entry.name.clone()))?;
    let slot = served.devices(cx, index).await.map_err(FaceError::Call)?;
    let api = slot.api_with_tag(cx).await.map_err(FaceError::Call)?.ok_or_else(|| empty(entry.name.clone()))?;
    let place = Place { api, chain: Vec::new(), within: entry.within };
    Ok((place, vec![devices, index, ww_self::mount::API]))
}

/// The API's own model, which the root answers.
fn root_model(root: &Root) -> Result<Arc<ApiBundleOwned>, FaceError> {
    root.api().ok_or_else(|| FaceError::model("the root has no model"))
}

fn text_of(segments: &[Segment<'_>]) -> String {
    let parts: Vec<String> = segments
        .iter()
        .map(|segment| match segment.index {
            Some(index) => format!("{}[{index}]", segment.name),
            None => segment.name.to_owned(),
        })
        .collect();
    parts.join(".")
}

/// The names a level offers, for an error that names none of them.
fn near(level: &ApiLevelOwned) -> Vec<String> {
    level
        .items
        .iter()
        .filter(|item| !matches!(item.kind, ApiItemKindOwned::Keys { .. }))
        .take(NEAR_MAX)
        .map(|item| item.ident.clone())
        .collect()
}

/// One entry of the list.
pub(crate) struct Entry {
    path: String,
    pub(crate) kind: &'static str,
    pub(crate) effects: Effects,
    summary: String,
    /// The mark of a command this build refuses (AI-39).
    not_built: Option<&'static Unbuilt>,
}

impl Entry {
    pub(crate) fn of(path: String, item: &ApiItemOwned) -> Self {
        let kind = match &item.kind {
            ApiItemKindOwned::Method { .. } => "method",
            ApiItemKindOwned::Property { .. } => "property",
            ApiItemKindOwned::Stream { .. } | ApiItemKindOwned::StreamFn { .. } => "stream",
            ApiItemKindOwned::FlowSink { .. } => "sink",
            ApiItemKindOwned::Trait { .. } => "array",
            ApiItemKindOwned::Mount { .. } | ApiItemKindOwned::Keys { .. } => "device",
        };
        Self {
            path,
            kind,
            effects: item_effects(item),
            summary: summary(item),
            not_built: None,
        }
    }

    /// The entry of an area or a level of one, which comes before its commands.
    fn area(path: String, item: &ApiItemOwned) -> Self {
        Self {
            path,
            kind: "area",
            effects: Effects::NONE,
            summary: summary(item),
            not_built: None,
        }
    }

    /// The entry of an area this app has no definition of: its summary says so in place of its commands.
    fn hole(path: String, item: &ApiItemOwned, model: &ApiBundleOwned) -> Self {
        let told = hole_of(item, model).map(|hole| format!("Closed: {hole}."));
        let area = Self::area(path, item);
        Self { summary: told.unwrap_or(area.summary), ..area }
    }

    fn json(&self) -> Value {
        let effects: Vec<&str> = self.effects.names().collect();
        let mut entry = Map::new();
        entry.insert("path".to_owned(), json!(self.path));
        entry.insert("kind".to_owned(), json!(self.kind));
        if let Some(mark) = self.not_built {
            entry.insert(NOT_BUILT.to_owned(), json!(mark.to_string()));
        }
        if !effects.is_empty() {
            entry.insert("effects".to_owned(), json!(effects));
        }
        if !self.summary.is_empty() {
            entry.insert("summary".to_owned(), json!(self.summary));
        }
        Value::Object(entry)
    }
}

/// The first line of `item`'s docs.
fn summary(item: &ApiItemOwned) -> String {
    item.docs.first().map(|line| line.trim().to_owned()).unwrap_or_default()
}

/// Every item under `level`, an array's elements as `name[i]`, each area or level of one before its items.
fn walk(model: &ApiBundleOwned, level: &ApiLevelOwned, prefix: &str, out: &mut Vec<Entry>) {
    for item in &level.items {
        let path = format!("{prefix}{}", item.ident);
        match &item.kind {
            ApiItemKindOwned::Keys { .. } | ApiItemKindOwned::Mount { .. } => {}
            ApiItemKindOwned::Trait { .. } => {
                let Ok(inner) = item.get_as_level(model) else {
                    out.push(Entry::hole(path, item, model));
                    continue;
                };
                if item.is_array() {
                    out.push(Entry::of(path.clone(), item));
                    walk(model, inner, &format!("{path}[i]."), out);
                } else {
                    out.push(Entry::area(path.clone(), item));
                    walk(model, inner, &format!("{path}."), out);
                }
            }
            _ => out.push(Entry::of(path, item)),
        }
    }
}

/// A page of the list: which entries it holds and how many.
pub(crate) struct Page<'a> {
    /// Only paths that start with it.
    pub(crate) prefix: &'a str,
    /// The path the page starts after.
    pub(crate) after: Option<&'a str>,
    /// Most entries.
    pub(crate) limit: NonZeroUsize,
    /// Most bytes of the entries' JSON; a page ends before the entry that would pass it.
    pub(crate) reply_max: ReplySize,
}

/// The `page` of the list: `{ "commands": [..], "next": path or null }`.
pub(crate) async fn list(root: &Root, cx: &CallContext, page: &Page<'_>) -> Result<Value, FaceError> {
    let Page { prefix, after, limit, reply_max } = *page;
    let mut chosen = entries(root, cx, prefix)
        .await?
        .into_iter()
        .filter(|entry| entry.path.starts_with(prefix))
        .skip_while(|entry| after.is_some_and(|after| entry.path != after));
    if after.is_some() {
        chosen.next();
    }
    let mut commands = Vec::new();
    let mut size = ReplySize::new(0);
    let mut last = None;
    for entry in chosen {
        let json = entry.json();
        size = size + size_of(&json);
        // The first entry always fits, so the pages move on.
        if commands.len() == limit.get() || (size > reply_max && !commands.is_empty()) {
            return Ok(json!({ "commands": commands, "next": last }));
        }
        commands.push(json);
        last = Some(entry.path);
    }
    Ok(json!({ "commands": commands, "next": Value::Null }))
}

/// The app's own entries, and those of the devices where `prefix` may mean them.
async fn entries(root: &Root, cx: &CallContext, prefix: &str) -> Result<Vec<Entry>, FaceError> {
    let model = root_model(root)?;
    let mut entries = Vec::new();
    walk(&model, &model.root, "", &mut entries);
    for entry in &mut entries {
        entry.not_built = mark_of(&entry.path);
    }
    if DEVICES.starts_with(prefix) || prefix.starts_with(DEVICES) {
        devices(root, cx, &mut entries).await?;
    }
    Ok(entries)
}

/// What a device entry holds, by its `presence`, in words.
fn held(presence: &MountPresenceOwned, is_slot: bool) -> String {
    match presence {
        MountPresenceOwned::Up { api, .. } => {
            format!("{} {}.{}.{}", api.crate_id, api.version.major.0, api.version.minor.0, api.version.patch.0)
        }
        _ if is_slot => String::from("nothing loaded"),
        _ => String::from("nothing connected"),
    }
}

/// The devices by role, each with its commands from its own model.
async fn devices(root: &Root, cx: &CallContext, out: &mut Vec<Entry>) -> Result<(), FaceError> {
    let served = root.inner();
    let indices = served.devices_valid_indices(cx).await.map_err(FaceError::Call)?;
    for index in indices.iter() {
        let role = served.devices_key(cx, index).await.map_err(FaceError::Call)?;
        let prefix = format!("{DEVICES}.{}", role.0.as_str());
        // a slot of a device has its name after the device's role
        let is_slot = role.0.as_str().contains('.');
        let slot = served.devices(cx, index).await.map_err(FaceError::Call)?;
        let summary = held(&slot.presence(cx).await.map_err(FaceError::Call)?, is_slot);
        out.push(Entry {
            path: prefix.clone(),
            kind: if is_slot { "slot" } else { "device" },
            effects: Effects::READ,
            summary,
            not_built: None,
        });
        if let Some(model) = slot.api(cx).await.map_err(FaceError::Call)? {
            walk(&model, &model.root, &format!("{prefix}."), out);
        }
    }
    Ok(())
}
