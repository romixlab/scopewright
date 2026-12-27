//! What the commander asks of the session: the bus's methods on the device of its role, the list saved for the bus,
//! a send and a save. Each goes through the session's commands, so it passes the gate as an agent's would.

use sw_api::Caller;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_library_api::I2cListOwned;
use sw_i2c::{Method, Reply};
use sw_tree::Path;
use sw_tree::device::{self, Reached};
use wire_weaver::by_path::PathOp;
use ww_api::prelude::MaxLen;

/// The item paths of the bus's methods that move bytes, as the device's API has them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Methods {
    write: Vec<u32>,
    read: Vec<u32>,
}

impl Methods {
    /// The path of `method`.
    pub(crate) fn path(&self, method: Method) -> Option<&[u32]> {
        match method {
            Method::Write => Some(&self.write),
            Method::Read => Some(&self.read),
            Method::Transaction => None,
        }
    }
}

/// Where the bus stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Bus {
    /// No device is connected under the role.
    Absent,
    /// The device is connected and has the bus.
    Up(Methods),
}

/// Who a send is for, with the ticket its answer comes back under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    /// The row `row`.
    Row { row: u64, ticket: u64 },
    /// The register editor.
    Register { ticket: u64 },
}

/// What a finished request gave.
pub(crate) enum Done {
    /// The bus as now reached, and the list saved for it; each the error's text when it failed.
    Loaded {
        bus: Result<Bus, String>,
        list: Result<I2cListOwned, String>,
    },
    /// The answer to the send for `target`.
    Sent { target: Target, result: Result<Reply, String> },
    /// The list was saved as `list`, or why not.
    Saved(Result<I2cListOwned, String>),
}

/// The source the library keeps the bus's list under.
pub(crate) fn source(role: &str, bus: &str) -> Result<SourceRefOwned, String> {
    let role = MaxLen::new(role.to_owned()).map_err(|_too_long| "the role's name is too long".to_owned())?;
    let path = MaxLen::new(bus.to_owned()).map_err(|_too_long| "the bus's path is too long".to_owned())?;
    Ok(SourceRefOwned { role: RoleOwned(role), path })
}

/// Reaches the bus `bus` of the device of `role` and reads the list saved for it.
pub(crate) async fn load(api: Caller, role: String, bus: String) -> Done {
    let list = async {
        let source = source(&role, &bus)?;
        api.library().i2c_list(&api.cx(), source).await.map_err(|e| e.to_string())
    };
    let list = list.await;
    Done::Loaded { bus: reach(api, role, &bus).await, list }
}

/// The bus `bus` of the device of `role`.
async fn reach(api: Caller, role: String, bus: &str) -> Result<Bus, String> {
    let model = match device::reach(api, role).await.map_err(|e| e.to_string())? {
        Reached::Absent => return Ok(Bus::Absent),
        Reached::Up { model: None, .. } => return Err("the device answers no introspection of its API".to_owned()),
        Reached::Up { model: Some(model), .. } => model,
    };
    let path = Path::parse(bus, &model).map_err(|e| format!("{bus}: {e}"))?.wire();
    let method = |method| sw_i2c::method_path(&model, &path, method).ok_or_else(|| format!("{bus} is no I2C bus"));
    Ok(Bus::Up(Methods { write: method(Method::Write)?, read: method(Method::Read)? }))
}

/// Calls `method` at `path` of the device of `role` with the bytes `args`, for `target`.
pub(crate) async fn send(api: Caller, role: String, path: Vec<u32>, (method, args): (Method, Vec<u8>), target: Target) -> Done {
    let answer = device::request(api, role, path, PathOp::Call(args)).await;
    let bytes = answer.map_err(|e| e.to_string()).and_then(|answer| answer.into_bytes().map_err(|e| e.to_string()));
    let result = bytes.and_then(|bytes| sw_i2c::reply(method, &bytes).map_err(|e| e.to_string()));
    Done::Sent { target, result }
}

/// Saves `list` for the bus `bus` of `role`.
pub(crate) async fn save(api: Caller, role: String, bus: String, list: I2cListOwned) -> Done {
    let saved = async {
        let source = source(&role, &bus)?;
        api.library().save_i2c_list(&api.cx(), source, list.clone()).await.map_err(|e| e.to_string())
    };
    Done::Saved(saved.await.map(|()| list))
}
