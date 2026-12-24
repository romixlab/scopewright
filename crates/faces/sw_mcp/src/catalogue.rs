//! The commands an agent can reach, from the API's model and each mounted device's: a path resolved to its item,
//! the list, and one command described with its JSON Schema.

use crate::calls::size_of;
use crate::path::{self, PathError, Segment};
use crate::{FaceError, Root};
use core::num::NonZeroUsize;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_commands::Unbuilt;
use sw_settings::ReplySize;
use sw_tree::hole_of;
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath as _;
use wire_weaver::ww_api::mount::{MountNameOwned, MountPresenceOwned};
use wire_weaver::ww_api::prelude::MaxLen;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned, Effects};

/// Most names offered when a path names no item.
const NEAR_MAX: usize = 32;

/// The mount array at the root that holds the devices by role.
const DEVICES: &str = "devices";

/// What an area is, for a path that ends at one.
const AN_AREA: &str = "an area: list it to see its commands";

/// The key of the mark of a command this build refuses.
const NOT_BUILT: &str = "not_built";

/// The mark of the app's command `path`, if this build refuses it.
fn mark_of(path: &str) -> Option<&'static Unbuilt> {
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
    pub(crate) named: Named,
}

/// What an item counts as when called; empty or unknown bits count as destructive, as the gate counts them.
pub(crate) fn item_effects(item: &ApiItemOwned) -> Effects {
    sw_actors::counted(item.effects())
}

/// Where a walk is: the model and the trait items from its root to the level.
struct Place {
    model: Arc<ApiBundleOwned>,
    chain: Vec<u32>,
}

impl Place {
    fn level(&self) -> Result<&ApiLevelOwned, FaceError> {
        level_of(&self.model, &self.chain)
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
    let mut place = Place { model: root_model(root)?, chain: Vec::new() };
    let mut ids = Vec::new();
    while walk.at < walk.segments.len() {
        let item = walk.item(&place)?;
        match &item.kind {
            ApiItemKindOwned::Mount { .. } => {
                place = device(root, cx, &walk, &item, &mut ids).await?;
                walk.at += 2;
            }
            ApiItemKindOwned::Trait { .. } => {
                if let Some(named) = area(&walk, &item, &mut ids)? {
                    return Ok(Target { path: walk.walked(), ids, model: place.model, named });
                }
                place.chain.push(item.id.0);
                walk.at += 1;
            }
            _ => return leaf(walk, item, ids, place.model),
        }
    }
    Err(LookupError::NotCommand { path: text.to_owned(), what: AN_AREA }.into())
}

/// The target of a method, property, stream or sink, which must end the path.
fn leaf(mut walk: Walk<'_>, item: ApiItemOwned, mut ids: Vec<u32>, model: Arc<ApiBundleOwned>) -> Result<Target, FaceError> {
    if !walk.last() {
        walk.at += 1;
        return Err(LookupError::NoItem { path: walk.walked(), near: Vec::new() }.into());
    }
    ids.push(item.id.0);
    Ok(Target { path: walk.walked(), ids, model, named: Named::Item(item) })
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

/// The place of the device whose role follows the mount the walk is at.
async fn device(root: &Root, cx: &CallContext, walk: &Walk<'_>, mount: &ApiItemOwned, ids: &mut Vec<u32>) -> Result<Place, FaceError> {
    let Some(role) = walk.segments.get(walk.at + 1).filter(|role| role.index.is_none()) else {
        let what = "the devices by role: `devices.<role>.<command>`";
        return Err(LookupError::NotCommand { path: walk.walked(), what }.into());
    };
    if walk.at + 2 == walk.segments.len() {
        let what = "a device: list it to see its commands";
        return Err(LookupError::NotCommand { path: walk.text.to_owned(), what }.into());
    }
    mounted(root, cx, mount, role.name, ids).await
}

/// The model of the device under `role`, and its ids pushed onto `ids`: the mount array's, the role's index, the
/// slot's `api`.
async fn mounted(root: &Root, cx: &CallContext, array: &ApiItemOwned, role: &str, ids: &mut Vec<u32>) -> Result<Place, FaceError> {
    if array.ident != DEVICES {
        let what = "a mount the face does not reach";
        return Err(LookupError::NotCommand { path: array.ident.clone(), what }.into());
    }
    let served = root.inner();
    let name = MaxLen::new(role.to_owned()).expect("a segment's name is at most SEGMENT_NAME_MAX bytes, a mount name's bound");
    let index = served
        .devices_index_of(cx, MountNameOwned(name))
        .await
        .map_err(FaceError::Call)?
        .ok_or_else(|| LookupError::UnknownRole(role.to_owned()))?;
    let slot = served.devices(cx, index).await.map_err(FaceError::Call)?;
    let model = slot.api(cx).await.map_err(FaceError::Call)?.ok_or_else(|| LookupError::NoModel(role.to_owned()))?;
    ids.extend([array.id.0, index, ww_self::mount::API]);
    Ok(Place { model, chain: Vec::new() })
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
struct Entry {
    path: String,
    kind: &'static str,
    effects: Effects,
    summary: String,
    /// The mark of a command this build refuses (AI-39).
    not_built: Option<&'static Unbuilt>,
}

impl Entry {
    fn of(path: String, item: &ApiItemOwned) -> Self {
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
    let model = root_model(root)?;
    let mut entries = Vec::new();
    walk(&model, &model.root, "", &mut entries);
    for entry in &mut entries {
        entry.not_built = mark_of(&entry.path);
    }
    if DEVICES.starts_with(prefix) || prefix.starts_with(DEVICES) {
        devices(root, cx, &mut entries).await?;
    }
    let mut chosen = entries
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

/// The devices by role, each with its commands from its own model.
async fn devices(root: &Root, cx: &CallContext, out: &mut Vec<Entry>) -> Result<(), FaceError> {
    let served = root.inner();
    let indices = served.devices_valid_indices(cx).await.map_err(FaceError::Call)?;
    for index in indices.iter() {
        let role = served.devices_key(cx, index).await.map_err(FaceError::Call)?;
        let prefix = format!("{DEVICES}.{}", role.0.as_str());
        let slot = served.devices(cx, index).await.map_err(FaceError::Call)?;
        let summary = match slot.presence(cx).await.map_err(FaceError::Call)? {
            MountPresenceOwned::Up { api, .. } => {
                format!("{} {}.{}.{}", api.crate_id, api.version.major.0, api.version.minor.0, api.version.patch.0)
            }
            _ => String::from("nothing connected"),
        };
        out.push(Entry {
            path: prefix.clone(),
            kind: "device",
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

/// The description of `target`: its kind, effects, docs and the JSON Schema of what it takes and gives.
pub(crate) fn describe(target: &Target) -> Result<Value, FaceError> {
    let Named::Item(item) = &target.named else {
        return Ok(json!({
            "path": target.path,
            "kind": "array",
            "effects": ["read"],
            "description": "A resource array: `query` this path for its valid indices, then name an element as `name[i]`."
        }));
    };
    let schemas = ww_json::schema::item_schemas(item, &target.model).map_err(FaceError::Schema)?;
    let entry = Entry::of(target.path.clone(), item);
    let mut out = Map::new();
    if let Some(mark) = mark_of(&target.path) {
        out.insert(NOT_BUILT.to_owned(), json!(mark.to_string()));
    }
    out.insert("path".to_owned(), json!(target.path));
    out.insert("kind".to_owned(), json!(entry.kind));
    out.insert("effects".to_owned(), json!(entry.effects.names().collect::<Vec<_>>()));
    out.insert(
        "tool".to_owned(),
        json!(if crate::calls::reads_only(entry.effects) {
            "query"
        } else {
            "execute"
        }),
    );
    if let Some(description) = schemas.description {
        out.insert("description".to_owned(), json!(description));
    }
    let parts = [
        ("arguments", schemas.arguments),
        ("result", schemas.result),
        ("value", schemas.value),
        ("write_error", schemas.write_error),
    ];
    for (key, schema) in parts {
        if let Some(mut schema) = schema {
            crate::json_text::describe(&target.model, &mut schema);
            out.insert(key.to_owned(), schema);
        }
    }
    Ok(Value::Object(out))
}
