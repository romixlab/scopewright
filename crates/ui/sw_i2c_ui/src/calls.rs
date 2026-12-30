//! The calls behind the tile: the bus and its file read, a request sent, the file kept, a register map read. Each goes
//! through the session's commands, so it passes the gate as an agent's would.

use crate::state::Refused;
use sw_api::Caller;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, RoleOwned, SourceRefOwned};
use sw_api::sw_data_api::{Data as _, DataError, NewPartOwned, PART_BYTES_MAX, PartContentOwned, PartWanted, PathError};
use sw_api::sw_library_api::{Library as _, RegmapInfoOwned, RegmapPageOwned, UsualChipOwned};
use sw_i2c::bench::{BusFile, FILE_MAX};
use sw_i2c::control::{BusAnswer, BusRequest};
use sw_regmap::ChipMap;
use sw_tree::Path;
use sw_tree::device::{self, DeviceError, Reached, TaggedApi, Target};
use wire_weaver::by_path::PathOp;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_api::ww_error::CommonErrorOwned;
use ww_i2c::I2cLinesState;
use ww_si::Bytes;

/// Most pages of a register map: a map of 4,096 registers has fewer.
const PAGES_MAX: usize = 256;

/// A bus of a connected device.
#[derive(Debug, Clone)]
pub(crate) struct Line {
    pub(crate) role: String,
    /// The device's API and version: "portwright_api 0.3.1".
    pub(crate) device: String,
    /// The device's model and the tag its requests carry.
    tagged: TaggedApi,
    path: Vec<u32>,
}

/// Why a request to the bus was not done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// What it says of the bus's state, where it does.
    pub state: Option<Refused>,
    /// Why, in words.
    pub text: String,
    /// The device has another API than the one the bus was found in: nothing was done, and the bus is found anew.
    pub(crate) is_changed: bool,
}

impl Refusal {
    /// A refusal that says nothing of the bus's state.
    pub(crate) fn plain(text: impl ToString) -> Self {
        Self { state: None, text: text.to_string(), is_changed: false }
    }
}

impl From<DeviceError> for Refusal {
    fn from(why: DeviceError) -> Self {
        let is_changed = why.is_changed();
        let common = match &why {
            DeviceError::Call(error) => error.common_error(),
            DeviceError::NoSlot(_) | DeviceError::Gone(_) | DeviceError::Indices(_) => None,
        };
        let text = why.to_string();
        let state = common.and_then(|common| match common {
            CommonErrorOwned::WrongState { .. } => Some(Refused::Off),
            CommonErrorOwned::InUse { .. } => Some(Refused::Held(text.clone())),
            CommonErrorOwned::NoPower { .. } => Some(Refused::NoLevel),
            _ => None,
        });
        Self { state, text, is_changed }
    }
}

/// What the bus was found to be, with what is kept of it.
pub(crate) struct Loaded {
    /// The bus and its lines, or why it cannot be asked.
    pub(crate) line: Result<(Line, Option<I2cLinesState>), String>,
    pub(crate) file: Result<BusFile, String>,
    /// Every register map of the app, the project and this PC.
    pub(crate) maps: Result<Vec<RegmapInfoOwned>, String>,
}

/// The bus `bus` of the device of `role`, as the session and the library name it.
pub(crate) fn source(role: &str, bus: &str) -> Result<SourceRefOwned, String> {
    let role = MaxLen::new(role.to_owned()).map_err(|_too_long| "the role's name is too long".to_owned())?;
    let path = MaxLen::new(bus.to_owned()).map_err(|_too_long| "the bus's path is too long".to_owned())?;
    Ok(SourceRefOwned { role: RoleOwned(role), path })
}

/// Reaches the bus `bus` of the device of `role`, reads its file at `file` and lists the register maps.
pub(crate) async fn load(api: Caller, role: String, bus: String, file: String) -> Loaded {
    let maps = api.library().regmaps(&api.cx()).await;
    Loaded {
        file: read_file(&api, &file).await,
        maps: maps.map(MaxLen::into_inner).map_err(|e| e.to_string()),
        line: line(api, role, &bus).await,
    }
}

async fn line(api: Caller, role: String, bus: &str) -> Result<(Line, Option<I2cLinesState>), String> {
    source(&role, bus)?;
    let (tagged, device) = match device::reach(api.clone(), role.clone()).await.map_err(|e| e.to_string())? {
        Reached::Absent => return Err(format!("No device is connected as {role}")),
        Reached::Up { model: None, .. } => return Err("The device answers no introspection of its API".to_owned()),
        Reached::Up { model: Some(tagged), api } => (tagged, api),
    };
    let path = Path::parse(bus, &tagged.model).map_err(|e| format!("{bus}: {e}"))?.wire();
    let line = Line { role, device, tagged, path };
    if line.path_of(&BusRequest::Scan).is_none() {
        return Err(format!("{bus} is no I2C bus"));
    }
    let lines = lines(api, &line).await;
    Ok((line, lines))
}

impl Line {
    fn path_of(&self, request: &BusRequest) -> Option<Vec<u32>> {
        sw_i2c::named_path(&self.tagged.model, &self.path, request.method())
    }
}

/// The lines of the bus; `None` from a device that does not tell them.
async fn lines(api: Caller, line: &Line) -> Option<I2cLinesState> {
    match call(api, line, &BusRequest::Lines).await {
        Ok(BusAnswer::Lines(lines)) => Some(lines),
        Ok(_) | Err(_) => None,
    }
}

/// Sends `request` to `line`; its answer, and the lines after it.
pub(crate) async fn send(api: Caller, line: Line, request: BusRequest) -> (Result<BusAnswer, Refusal>, Option<I2cLinesState>) {
    let answer = call(api.clone(), &line, &request).await;
    (answer, lines(api, &line).await)
}

async fn call(api: Caller, line: &Line, request: &BusRequest) -> Result<BusAnswer, Refusal> {
    let path = line.path_of(request).ok_or_else(|| Refusal::plain("the bus has no such call"))?;
    let args = request.args().map_err(Refusal::plain)?;
    let to = Target::new(line.role.as_str(), &line.tagged);
    let answer = device::request(api, to, path, PathOp::Call(args)).await?;
    let bytes = answer.into_bytes().map_err(DeviceError::Call)?;
    request.answer(&bytes).map_err(Refusal::plain)
}

/// The path of a file of the project's Data.
fn data_path(path: &str) -> Result<DataPathOwned, String> {
    MaxLen::new(path.to_owned())
        .map(DataPathOwned)
        .map_err(|_too_long| "the bus's file has too long a path".to_owned())
}

/// The file at `path` of the project; an empty one when it has none.
async fn read_file(api: &Caller, path: &str) -> Result<BusFile, String> {
    let at = DataRefOwned { place: DataPlaceOwned::Project, path: data_path(path)? };
    let mut bytes = Vec::new();
    let mut wanted = Some(PartWanted::BytesFrom(Bytes::new(0)));
    while let Some(part) = wanted {
        let part = match api.data().read_file(&api.cx(), at.clone(), part).await {
            Ok(part) => part,
            Err(CallError::Api(DataError::Path { why: PathError::NothingThere })) => return Ok(BusFile::default()),
            Err(why) => return Err(why.to_string()),
        };
        match &part.content {
            PartContentOwned::Bytes(more) => bytes.extend_from_slice(more),
            PartContentOwned::Text(more) => bytes.extend_from_slice(more.as_bytes()),
            PartContentOwned::Unknown(_) => return Err("the file came in a form this version does not know".to_owned()),
        }
        if bytes.len() as u64 > FILE_MAX.get() {
            return Err(sw_i2c::bench::FileError::TooLong.to_string());
        }
        wanted = part.next;
    }
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    BusFile::parse(&text).map_err(|e| e.to_string())
}

/// Keeps `file` at `path` of the project, in place of what lies there.
pub(crate) async fn keep(api: Caller, path: String, file: BusFile) -> Result<(), String> {
    let text = file.text().map_err(|e| e.to_string())?;
    put_text(api, path, text, true).await
}

/// Keeps `text` as the file at `path` of the project; unless it may `replace` what lies there, a path in use is refused.
pub(crate) async fn put_text(api: Caller, path: String, text: String, replace: bool) -> Result<(), String> {
    let path = data_path(&path)?;
    let mut at = 0_u64;
    let mut parts = text.as_bytes().chunks(PART_BYTES_MAX).peekable();
    while let Some(part) = parts.next() {
        let content = MaxLen::new(part.to_vec()).map_err(|e| e.to_string())?;
        let new = NewPartOwned {
            path: path.clone(),
            at: Bytes::new(at),
            content: PartContentOwned::Bytes(content),
            is_last: parts.peek().is_none(),
            replace,
            whole: (at == 0).then_some(Bytes::new(text.len() as u64)),
        };
        at = api.data().put_file(&api.cx(), new).await.map_err(|e| e.to_string())?.get();
    }
    Ok(())
}

/// The register map `id` of the library.
pub(crate) async fn map(api: Caller, id: String) -> Result<ChipMap, String> {
    let id = MaxLen::new(id).map_err(|_too_long| "the map's id is too long".to_owned())?;
    let mut pages: Vec<RegmapPageOwned> = Vec::new();
    let mut from = None;
    while pages.len() < PAGES_MAX {
        let mut page = api.library().regmap(&api.cx(), id.clone(), from).await.map_err(|e| e.to_string())?;
        from = page.next.take();
        pages.push(page);
        if from.is_none() {
            return sw_i2c::chip_map(&pages).map_err(|e| e.to_string());
        }
    }
    Err("the register map has too many pages".to_owned())
}

/// The chips that may sit at `address`.
pub(crate) async fn chips_at(api: Caller, address: u8) -> Result<Vec<UsualChipOwned>, String> {
    api.library().chips_at(&api.cx(), address).await.map(MaxLen::into_inner).map_err(|e| e.to_string())
}
