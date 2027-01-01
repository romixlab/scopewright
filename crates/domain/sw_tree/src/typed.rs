//! A device's items by name, with their own types: what a panel asks of a device whose API crate it knows.
//!
//! [Device::reach] finds the device of a role; its methods read, write, call, observe and open by an item's name
//! (`plug.vbus`, `gpio[1].pin[0].pull`), each through the gate as [device::request] does. The types are
//! the caller's to name, as the API crate declares them.

mod raw;

use crate::Path;
use crate::device::{self, Api, DeviceError, Reached, TaggedApi, Target};
use core::fmt;
use futures_lite::StreamExt as _;
use std::sync::Arc;
use wire_weaver::by_path::{self, PathOp, Written};
use wire_weaver::call::{CallError, Error, ItemStream};
use wire_weaver::observe::{ObserveMode, ObserveProperty, Observed};
use wire_weaver::prelude::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use wire_weaver::stream::Positioned;
use ww_board_info::BoardSummaryOwned;
use ww_self::ApiBundleOwned;
use ww_si::units::Item;
use ww_si::{Count, Second};

/// The property a device tells its board by, where the device information of the standard library stands.
const BOARD: &str = "device.board.BOARD";

/// The board and its revision: "Portwright B153 rev B".
pub fn board_kind(board: &BoardSummaryOwned) -> String {
    match (board.name.as_str(), board.revision.as_str()) {
        (name, "") => name.to_owned(),
        (name, revision) => format!("{name} rev {revision}"),
    }
}

/// The connected device of a role, and the model its items are named by.
#[derive(Clone)]
pub struct Device {
    api: Api,
    role: String,
    named: String,
    /// The model and the tag of the API it is of, which each request carries.
    tagged: TaggedApi,
    path: String,
    /// What a panel made from a text wants of it, by full name.
    wanted: Arc<[String]>,
}

impl fmt::Debug for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Device").field("role", &self.role).field("api", &self.named).finish_non_exhaustive()
    }
}

/// One change of the properties a caller follows.
#[derive(Debug, Clone, PartialEq)]
pub enum Followed {
    /// A value of a property.
    Value(Value),
    /// Updates were lost on the way.
    Missed(Count<Item, u64>),
    /// The link went down: the values so far are old.
    Disconnected,
    /// The link is back: each property's value now follows.
    Resumed,
    /// The device or the element is gone: the last change.
    Ended,
}

/// The properties of one level as [Device::follow] observes them.
pub struct Following {
    /// The values now, then their changes, until it is dropped.
    pub changes: ItemStream<Followed>,
    /// The full names of the properties the device does not let be observed, each with the reason.
    pub refused: Vec<(String, String)>,
}

/// A value of a device's item, not yet read as its type.
#[derive(Debug, Clone, PartialEq)]
pub struct Value {
    /// The item's full name: `plug.vbus`.
    pub name: String,
    /// When the device took it, on its own clock, where it says so.
    pub at: Option<Second>,
    bytes: Vec<u8>,
}

impl Value {
    /// The value `value` of the item `name`: what a test gives a [Model](crate::live::Model).
    ///
    /// # Errors
    ///
    /// When `value` is larger than a message holds.
    pub fn of<T: SerializeShrinkWrapOwned>(name: &str, at: Option<Second>, value: &T) -> Result<Self, Error> {
        Ok(Self { name: name.to_owned(), at, bytes: by_path::encode(value)? })
    }

    /// The value.
    ///
    /// # Errors
    ///
    /// When the item is of another type.
    pub fn read<T: DeserializeShrinkWrapOwned>(&self) -> Result<T, Error> {
        by_path::decode(&self.bytes)
    }

    /// The value as the device encoded it.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The index in the array `array` the item belongs to and the rest of its name: `(3, "mode")` of
    /// `gpio[0].pin[3].mode` in `pin`. `None` for an item outside such an array.
    pub fn element(&self, array: &str) -> Option<(u32, &str)> {
        let mut rest = self.name.as_str();
        loop {
            let (level, after) = rest.split_once('.')?;
            let index = level.strip_prefix(array).and_then(|index| index.strip_prefix('[')?.strip_suffix(']'));
            match index.and_then(|index| index.parse().ok()) {
                Some(index) => return Some((index, after)),
                None => rest = after,
            }
        }
    }
}

impl Device {
    /// The device connected under `role`; `None` when none is.
    ///
    /// # Errors
    ///
    /// The gate's refusal, or a device that answers no introspection.
    pub async fn reach(api: Api, role: String) -> Result<Option<Self>, Error> {
        match device::reach(api.clone(), role.clone()).await? {
            Reached::Absent => Ok(None),
            Reached::Up { model: None, .. } => Err(Error::unimplemented("the device answers no introspection of its API")),
            Reached::Up { api: named, model: Some(tagged) } => Ok(Some(Self {
                api,
                role,
                named,
                tagged,
                path: String::new(),
                wanted: Arc::default(),
            })),
        }
    }

    /// The device as a panel of its element `path` sees it, for [Self::path]; names stay whole.
    #[must_use]
    pub fn at(mut self, path: impl Into<String>) -> Self {
        self.path = path.into();
        self
    }

    /// The element a panel was opened on: `gpio[1]`. Empty for the whole device.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The role it is connected under.
    pub fn role(&self) -> &str {
        &self.role
    }

    /// Its API's crate and version: "portwright_api 0.13.1".
    pub fn api(&self) -> &str {
        &self.named
    }

    /// Its API as it tells it.
    pub fn bundle(&self) -> &Arc<ApiBundleOwned> {
        &self.tagged.model
    }

    /// Whether `other` has the same API by its tag too: a version alone does not tell two builds of a firmware apart.
    pub fn is_same_api(&self, other: &Self) -> bool {
        self.named == other.named && self.tagged.tag == other.tagged.tag
    }

    /// Whether the device under the role still has the API its items are named by. Not so for one that left or cannot be
    /// asked: either is to be looked for anew.
    pub async fn is_current(&self) -> bool {
        let now = Self::reach(self.api.clone(), self.role.clone()).await;
        now.is_ok_and(|now| now.is_some_and(|now| self.is_same_api(&now)))
    }

    /// What its requests are for.
    fn target(&self) -> Target {
        Target::new(self.role.as_str(), &self.tagged)
    }

    /// What kind of device it is, in a few words: its board and revision, "Portwright B153 rev B", or [Self::api] for
    /// one that does not tell its board.
    pub async fn kind(&self) -> String {
        if !self.has(BOARD) {
            return self.named.clone();
        }
        let board = self.read::<BoardSummaryOwned>(BOARD).await;
        board.map_or_else(|_| self.named.clone(), |board| board_kind(&board))
    }

    /// Whether its API has the item `name`: an older firmware lacks newer items.
    pub fn has(&self, name: &str) -> bool {
        Path::parse(name, &self.tagged.model).is_ok()
    }

    /// Reads the property `name`.
    ///
    /// # Errors
    ///
    /// The gate's or the device's refusal, or a value that is no `T`.
    pub async fn read<T: DeserializeShrinkWrapOwned>(&self, name: &str) -> Result<T, Error> {
        by_path::decode(&self.bytes(name, PathOp::Read).await?)
    }

    /// Reads the property `name`, or calls the method `name` that takes no arguments, into a [Value].
    ///
    /// # Errors
    ///
    /// The gate's or the device's refusal.
    pub(crate) async fn value(&self, name: &str, called: bool) -> Result<Value, Error> {
        let op = if called { PathOp::Call(Vec::new()) } else { PathOp::Read };
        let bytes = self.bytes(name, op).await?;
        Ok(Value { name: name.to_owned(), at: None, bytes })
    }

    /// Writes `value` to the property `name`, whose error type is `E`.
    ///
    /// # Errors
    ///
    /// [CallError::Api] when the device refused the value, the other variants when the write failed on its way.
    pub async fn write<T, E>(&self, name: &str, value: &T) -> Result<(), CallError<E>>
    where
        T: SerializeShrinkWrapOwned,
        E: DeserializeShrinkWrapOwned,
    {
        match self.written(name, value).await? {
            Written::Done => Ok(()),
            Written::Refused(bytes) => by_path::decode::<Result<(), E>>(&bytes)?.map_err(CallError::Api),
        }
    }

    /// Writes `value` to the property `name`, declared without an error type of its own.
    ///
    /// # Errors
    ///
    /// The gate's or the device's refusal; [ErrorKind::Internal](wire_weaver::call::ErrorKind::Internal) when the
    /// property does have an error type and refused the value with it: [Self::write] gives that one typed.
    pub async fn set<T: SerializeShrinkWrapOwned>(&self, name: &str, value: &T) -> Result<(), Error> {
        let written = self.written(name, value).await?;
        match written.error(&self.tagged.model, &self.ids(name)?)? {
            None => Ok(()),
            Some(error) => Err(Error::internal(format!("{name} refused the value: {error:?}"))),
        }
    }

    /// Calls the method `name` declared without a `Result`, with `args`: one struct or tuple of all of them, `()` for
    /// none.
    ///
    /// # Errors
    ///
    /// The gate's or the device's refusal, or an answer that is no `T`.
    pub async fn call<A, T>(&self, name: &str, args: &A) -> Result<T, Error>
    where
        A: SerializeShrinkWrapOwned,
        T: DeserializeShrinkWrapOwned,
    {
        by_path::decode(&self.bytes(name, PathOp::Call(by_path::encode(args)?)).await?)
    }

    /// Calls the method `name` declared `-> Result<T, E>`, with `args` as [Self::call] takes them.
    ///
    /// # Errors
    ///
    /// [CallError::Api] with the method's own error, the other variants when the call failed on its way.
    pub async fn ask<A, T, E>(&self, name: &str, args: &A) -> Result<T, CallError<E>>
    where
        A: SerializeShrinkWrapOwned,
        T: DeserializeShrinkWrapOwned,
        E: DeserializeShrinkWrapOwned,
    {
        self.call::<A, Result<T, E>>(name, args).await?.map_err(CallError::Api)
    }

    /// Follows the properties `names` of the level `level` (`plug`, `""` for the root): each one's value now, then its
    /// changes, until the stream is dropped. Panels and recordings that follow a level share one observation of it.
    ///
    /// # Errors
    ///
    /// The gate's refusal, or a name the level lacks.
    pub async fn follow<N: AsRef<str>>(&self, level: &str, names: &[N], mode: ObserveMode) -> Result<Following, Error> {
        let path = if level.is_empty() { Vec::new() } else { self.ids(level)? };
        let mut known = Vec::with_capacity(names.len());
        for name in names {
            let full = full_name(level, name.as_ref());
            let index = self.ids(&full)?.last().copied();
            known.push((index.ok_or_else(|| Error::internal("a property's path names it"))?, full));
        }
        let asked = known.iter().map(|&(index, _)| ObserveProperty { index, mode }).collect();
        let observation = device::observe(self.api.clone(), self.target(), path, asked).await?;
        let refused = observation.refused.iter().filter_map(|refused| {
            let (_, name) = known.iter().find(|(index, _)| *index == refused.index)?;
            Some((name.clone(), format!("it cannot be observed: {:?}", refused.reason)))
        });
        let refused = refused.collect();
        let changes = observation.updates.filter_map(move |change| match change {
            Ok(change) => followed(change, &known).map(Ok),
            Err(error) => Some(Err(error)),
        });
        Ok(Following { changes: Box::pin(changes), refused })
    }

    /// Opens the counted or reliable stream `name` with `args` as [Self::call] takes them: its items with their
    /// positions, and the gaps between them.
    ///
    /// # Errors
    ///
    /// The gate's or the device's refusal, or a plain stream.
    pub async fn open<A, T>(&self, name: &str, args: &A) -> Result<ItemStream<Positioned<T>>, Error>
    where
        A: SerializeShrinkWrapOwned,
        T: DeserializeShrinkWrapOwned + Send + 'static,
    {
        let items = self.items(name, by_path::encode(args)?).await?;
        Ok(Box::pin(items.map(|item| item?.try_map(|bytes| by_path::decode(&bytes)))))
    }

    /// The items of the stream `name`, opened with the bytes `args`, not yet read as their type.
    pub(crate) async fn items(&self, name: &str, args: Vec<u8>) -> Result<ItemStream<Positioned<Vec<u8>>>, Error> {
        let op = PathOp::Open(args);
        let answer = device::request(self.api.clone(), self.target(), self.ids(name)?, op).await?;
        answer.into_positioned()
    }

    /// The valid indices of the array `name`, ascending.
    ///
    /// # Errors
    ///
    /// As [device::indices].
    pub async fn indices(&self, name: &str) -> Result<Vec<u32>, Error> {
        Ok(device::indices(self.api.clone(), self.target(), self.ids(name)?).await?)
    }

    /// Does `op` at the item `name`; the answer's bytes.
    async fn bytes(&self, name: &str, op: PathOp) -> Result<Vec<u8>, Error> {
        let answer = device::request(self.api.clone(), self.target(), self.ids(name)?, op).await?;
        answer.into_bytes()
    }

    /// Writes `value` to the property `name`; whether the device took it.
    async fn written<T: SerializeShrinkWrapOwned>(&self, name: &str, value: &T) -> Result<Written, Error> {
        let op = PathOp::Write(by_path::encode(value)?);
        let answer = device::request(self.api.clone(), self.target(), self.ids(name)?, op).await?;
        answer.into_written()
    }

    /// The ids of the item `name`.
    fn ids(&self, name: &str) -> Result<Vec<u32>, Error> {
        let path = Path::parse(name, &self.tagged.model).map_err(|why| Error::unimplemented(format!("{name}: {why}")))?;
        Ok(path.wire())
    }
}

/// The full name of the item `name` of the level `level`: `plug.vbus`.
pub(crate) fn full_name(level: &str, name: &str) -> String {
    if level.is_empty() {
        name.to_owned()
    } else {
        format!("{level}.{name}")
    }
}

/// An item of the stream `name` as a [Value], taken at `at`.
pub(crate) fn item(name: &str, at: Option<Second>, bytes: Vec<u8>) -> Value {
    Value { name: name.to_owned(), at, bytes }
}

/// `change` with the name of its property out of `known`; `None` for what this version of the app does not know.
fn followed(change: Observed, known: &[(u32, String)]) -> Option<Followed> {
    match change {
        Observed::Value { index, t, value } => {
            let (_, name) = known.iter().find(|(known, _)| *known == index)?;
            Some(Followed::Value(Value { name: name.clone(), at: t, bytes: value }))
        }
        Observed::Missed { updates } => Some(Followed::Missed(Count::new(updates))),
        Observed::Disconnected => Some(Followed::Disconnected),
        Observed::Resumed => Some(Followed::Resumed),
        Observed::Ended(_) => Some(Followed::Ended),
        _ => None,
    }
}

impl From<DeviceError> for Error {
    fn from(error: DeviceError) -> Self {
        match error {
            DeviceError::Call(error) => error,
            DeviceError::NoSlot(_) | DeviceError::Gone(_) => Self::unavailable(error),
            DeviceError::Indices(_) => Self::internal(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_names_its_element() {
        let value = Value::of("gpio[0].pin[3].mode", None, &1_u8).expect("a byte");
        assert_eq!(value.element("pin"), Some((3, "mode")));
        assert_eq!(value.element("gpio"), Some((0, "pin[3].mode")));
        assert_eq!(value.element("uart"), None);
    }
}
