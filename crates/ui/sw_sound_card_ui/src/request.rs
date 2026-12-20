//! What the view asks of the session: the sound card of its role with its probe, notices, format and setup, and a
//! change of the format or the setup. Each goes through the session's commands, so it passes the gate as an agent's
//! would.

use eventfull_audio_in::{Format, NOTICES_MAX, NoticeOwned, ProbeOwned, RefusalOwned, SetupOwned};
use sw_api::Caller;
use sw_tree::Path;
use sw_tree::device::{self, Reached};
use wire_weaver::by_path::PathOp;
use ww_api::prelude::{DeserializeShrinkWrapOwned, MaxLen, SerializeShrinkWrapOwned as _};
use ww_self::ApiBundleOwned;

/// What the view knows of the card.
#[derive(Debug, Clone)]
pub(crate) struct Card {
    /// What its device takes and offers.
    pub probe: ProbeOwned,
    /// What it says now, before and while it records.
    pub notices: Vec<NoticeOwned>,
    /// The format a recording asks for.
    pub format: Option<Format>,
    /// How the person set up its inputs.
    pub setup: SetupOwned,
}

/// Where the card stands.
#[derive(Debug, Clone)]
pub(crate) enum Reach {
    /// No device is connected under the role.
    Absent,
    /// The card is connected and says this.
    Up(Box<Card>),
}

/// What a finished request gave; each the error's text when it failed.
pub(crate) enum Done {
    /// The card as now reached.
    Loaded(Result<Reach, String>),
    /// The format the card took.
    FormatSet(Result<Option<Format>, String>),
    /// The setup the card took.
    SetupSet(Result<SetupOwned, String>),
}

/// Reaches the card of `role` and reads what it says.
pub(crate) async fn load(api: Caller, role: String) -> Done {
    Done::Loaded(reach(api, role).await)
}

async fn reach(api: Caller, role: String) -> Result<Reach, String> {
    let model = match device::reach(api.clone(), role.clone()).await.map_err(|e| e.to_string())? {
        Reached::Absent => return Ok(Reach::Absent),
        Reached::Up { model: None, .. } => return Err("the device answers no introspection of its API".to_owned()),
        Reached::Up { model: Some(model), .. } => model,
    };
    Ok(Reach::Up(Box::new(card(&api, &role, &model).await?)))
}

/// What the card of `role`, whose API is `model`, says: its probe, notices, format and setup.
async fn card(api: &Caller, role: &str, model: &ApiBundleOwned) -> Result<Card, String> {
    let probe = answer::<ProbeOwned>(call(api, role, model, "probe").await?)?;
    let notices = answer::<MaxLen<Vec<NoticeOwned>, NOTICES_MAX>>(call(api, role, model, "notices").await?)?;
    let format = decode::<Option<Format>>(&read(api, role, model, "format").await?)?;
    let setup = decode::<SetupOwned>(&read(api, role, model, "setup").await?)?;
    Ok(Card { probe, notices: notices.into_inner(), format, setup })
}

/// The wire path of the item `name` of the card's API.
fn at(model: &ApiBundleOwned, name: &str) -> Result<Vec<u32>, String> {
    Path::parse(name, model).map(|path| path.wire()).map_err(|e| format!("{name}: {e}"))
}

/// Calls the method `name` of the card of `role` without arguments; the answer's bytes.
async fn call(api: &Caller, role: &str, model: &ApiBundleOwned, name: &str) -> Result<Vec<u8>, String> {
    let path = at(model, name)?;
    let answer = device::request(api.clone(), role.to_owned(), path, PathOp::Call(Vec::new())).await;
    answer.map_err(|e| e.to_string())?.into_bytes().map_err(|e| e.to_string())
}

/// Reads the property `name` of the card of `role`; its bytes.
async fn read(api: &Caller, role: &str, model: &ApiBundleOwned, name: &str) -> Result<Vec<u8>, String> {
    let path = at(model, name)?;
    let answer = device::request(api.clone(), role.to_owned(), path, PathOp::Read).await;
    answer.map_err(|e| e.to_string())?.into_bytes().map_err(|e| e.to_string())
}

fn decode<T: DeserializeShrinkWrapOwned>(bytes: &[u8]) -> Result<T, String> {
    T::from_ww_bytes_owned(bytes).map_err(|e| format!("the card's answer does not decode: {e:?}"))
}

/// A method's answer: what it gave, or why the card refused.
fn answer<T: DeserializeShrinkWrapOwned>(bytes: Vec<u8>) -> Result<T, String> {
    decode::<Result<T, RefusalOwned>>(&bytes)?.map_err(|refusal| refusal.to_string())
}

/// Writes `bytes` to the property `name` of the card of `role`.
async fn write(api: Caller, role: String, name: &str, bytes: Vec<u8>) -> Result<(), String> {
    let model = match device::reach(api.clone(), role.clone()).await.map_err(|e| e.to_string())? {
        Reached::Up { model: Some(model), .. } => model,
        Reached::Up { model: None, .. } => return Err("the device answers no introspection of its API".to_owned()),
        Reached::Absent => return Err("no device is connected".to_owned()),
    };
    let path = at(&model, name)?;
    device::request(api, role, path, PathOp::Write(bytes)).await.map(drop).map_err(|e| e.to_string())
}

/// Sets the format a recording of the card of `role` asks for.
pub(crate) async fn set_format(api: Caller, role: String, format: Option<Format>) -> Done {
    let set = async {
        let bytes = format.to_ww_bytes_owned().map_err(|e| format!("the format does not encode: {e:?}"))?;
        write(api, role, "format", bytes).await.map(|()| format)
    };
    Done::FormatSet(set.await)
}

/// Sets how the person set up the inputs of the card of `role`.
pub(crate) async fn set_setup(api: Caller, role: String, setup: SetupOwned) -> Done {
    let set = async {
        setup.check().map_err(|e| e.to_string())?;
        let bytes = setup.to_ww_bytes_owned().map_err(|e| format!("the setup does not encode: {e:?}"))?;
        write(api, role, "setup", bytes).await.map(|()| setup)
    };
    Done::SetupSet(set.await)
}
