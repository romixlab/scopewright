//! Where the role stands among the PC's sound endpoints.
//!
//! The device bound to it with the person's label of it, and the other endpoints the role can be bound to. The hub
//! keeps both, so an agent and the Devices tool see what the panel changes.

use sw_api::Caller;
use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned};
use sw_api::sw_devices_api::{DeviceInfoOwned, DeviceState, LABEL_MAX, SOUND_KEY_PREFIX, SoundCardsOwned};
use ww_api::prelude::MaxLen;

/// A person's label of a device, as the hub takes it.
pub type Label = MaxLen<String, LABEL_MAX>;

/// A sound endpoint in the hub's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The key the hub knows it by.
    pub key: String,
    /// The device it belongs to: `UMC202HD 192k`.
    pub device: String,
    /// The endpoint's own name: `IN 1/2`.
    pub name: String,
    /// Whether it is there now.
    pub present: bool,
    /// The person's label of it.
    pub label: Option<String>,
    /// The role bound to it.
    pub role: Option<String>,
}

/// The sound endpoints the hub lists and what the role takes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    /// The role, as the layouts name it.
    pub role: String,
    /// The device the role takes, by its name; `None` for a role the hub does not know.
    pub takes: Option<String>,
    /// The endpoints, as the hub lists them.
    pub endpoints: Vec<Listed>,
    /// Why the hub lists no sound card of this PC, such as no backend for its system; `None` where one lists them.
    pub unlisted: Option<String>,
}

impl Place {
    /// The endpoint bound to the role; while none is, the one of the system's id `last`, as last seen.
    pub fn bound(&self, last: Option<&str>) -> Option<&Listed> {
        let bound = self.endpoints.iter().find(|listed| listed.role.as_deref() == Some(self.role.as_str()));
        bound.or_else(|| {
            let last = last?;
            self.endpoints.iter().find(|listed| listed.key.strip_prefix(SOUND_KEY_PREFIX) == Some(last))
        })
    }

    /// The endpoints the role is not bound to.
    pub fn others(&self) -> impl Iterator<Item = &Listed> {
        self.endpoints.iter().filter(|listed| listed.role.as_deref() != Some(self.role.as_str()))
    }

    /// Why the role cannot be bound to `listed`; `None` where it can.
    pub fn refuses(&self, listed: &Listed) -> Option<String> {
        if !listed.present {
            return Some("not connected now".to_owned());
        }
        let takes = self.takes.as_ref().filter(|takes| **takes != listed.device)?;
        Some(format!(
            "{} takes inputs of {takes} only: give another device a role of its own in the Devices tool",
            self.role
        ))
    }
}

/// Reads where `role` stands.
///
/// # Errors
///
/// The gate's or the hub's refusal, in words.
pub async fn place(api: Caller, role: String) -> Result<Place, String> {
    let cx = api.cx();
    let devices = api.hub().devices(&cx).await.map_err(|e| e.to_string())?.into_inner();
    let roles = api.hub().roles(&cx).await.map_err(|e| e.to_string())?.into_inner();
    let takes = roles
        .into_iter()
        .find(|binding| binding.role.0.as_str() == role)
        .map(|binding| binding.product.into_inner());
    let endpoints = devices.into_iter().map(listed);
    let endpoints = endpoints.filter(|listed| listed.key.starts_with(SOUND_KEY_PREFIX) || listed.role.as_ref() == Some(&role));
    let endpoints = endpoints.collect();
    let sound = api.hub().sources(&cx).await.map_err(|e| e.to_string())?.sound;
    Ok(Place { role, takes, endpoints, unlisted: unlisted(sound) })
}

/// Why the sound cards are not listed, as the hub says it; `None` where a backend lists them.
fn unlisted(sound: SoundCardsOwned) -> Option<String> {
    match sound {
        SoundCardsOwned::Listed { .. } => None,
        SoundCardsOwned::Off { why } => Some(why.into_inner()),
        SoundCardsOwned::Denied => Some("a privacy setting of the system keeps the sound inputs from programs".to_owned()),
        SoundCardsOwned::Unsearched => Some("this session lists no sound card of its own".to_owned()),
        SoundCardsOwned::Unknown(_) => Some("the session is newer than this panel and says why in words it does not know".to_owned()),
    }
}

/// `device` as the panel lists it.
fn listed(device: DeviceInfoOwned) -> Listed {
    Listed {
        present: !matches!(device.state, DeviceState::Gone),
        key: device.key.0.into_inner(),
        device: device.product.into_inner(),
        name: device.location.into_inner(),
        label: device.label.map(MaxLen::into_inner),
        role: device.role.map(|role| role.0.into_inner()),
    }
}

/// Binds `role` to the endpoint of `key` and opens it, unless the bind did: a recording that waited goes on with an open one.
pub(crate) async fn bind(api: &Caller, role: String, key: String) -> Result<(), String> {
    let cx = api.cx();
    let role = RoleOwned(MaxLen::new(role).map_err(|e| format!("the role's name is too long: {e:?}"))?);
    let key = device_key(key)?;
    api.hub().bind(&cx, role.clone(), key.clone()).await.map_err(|e| e.to_string())?;
    let devices = api.hub().devices(&cx).await.map_err(|e| e.to_string())?;
    if devices.iter().any(|device| device.key == key && device.state == DeviceState::Open) {
        return Ok(());
    }
    api.hub().connect(&cx, role).await.map_err(|e| format!("bound, but the endpoint did not open: {e}"))
}

/// Sets the person's label of the device of `key`; `None` removes it.
pub(crate) async fn label(api: &Caller, key: String, text: Option<Label>) -> Result<(), String> {
    api.hub().label(&api.cx(), device_key(key)?, text).await.map_err(|e| e.to_string())
}

/// `key` as the hub takes it.
fn device_key(key: String) -> Result<DeviceKeyOwned, String> {
    MaxLen::new(key).map(DeviceKeyOwned).map_err(|e| format!("the device's key is too long: {e:?}"))
}
