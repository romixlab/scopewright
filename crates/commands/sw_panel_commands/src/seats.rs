//! The devices that a panel names, each with the connected one it stands for.

use crate::{Reply, first, short};
use sw_api::Caller;
use sw_api_types::RoleOwned;
use sw_panel_files::bind::{self, DeviceEntry};
use sw_panel_files::{PanelOwned, UseIndex, places};
use sw_panels_api::{PANEL_ENTRIES_MAX, PanelErrorOwned, PanelRoleOwned, PanelSeatOwned};
use sw_tree::Device;
use sw_tree::device::{Connected, connected};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;

/// A device that a panel names.
pub(crate) struct Seat {
    entry: DeviceEntry,
    /// The role of the connected device it stands for.
    role: Option<String>,
    /// That device, or why there is none.
    pub(crate) device: Result<Device, String>,
}

/// The devices of one panel.
pub(crate) struct Seats(Vec<Seat>);

impl Seats {
    /// The devices of `panel`, looked for as `caller`. `picks` are the roles that the caller chose.
    ///
    /// # Errors
    ///
    /// [PanelErrorOwned::BadDevices] for a pick of no device of the panel, or the refusal to show the connected devices.
    pub(crate) async fn of(caller: &Caller, panel: &PanelOwned, picks: &[PanelRoleOwned]) -> Reply<Self> {
        let entries = bind::devices(panel);
        check_picks(&entries, picks)?;
        if entries.is_empty() {
            return Ok(Self(Vec::new()));
        }
        let connected = connected(caller).await?;
        let mut seats = Vec::with_capacity(entries.len());
        for entry in entries {
            seats.push(sit(caller, entry, &connected, picks).await);
        }
        Ok(Self(seats))
    }

    /// The device of the entry `of`.
    pub(crate) fn of_entry(&self, of: UseIndex) -> Option<&Seat> {
        self.0.iter().find(|seat| seat.entry.entry == of)
    }

    /// The API of the device of the entry `of`, where one is connected.
    pub(crate) fn model(&self, of: UseIndex) -> Option<&ApiBundleOwned> {
        Some(&**self.of_entry(of)?.device.as_ref().ok()?.bundle())
    }

    /// The devices as an answer tells them.
    pub(crate) fn told(&self) -> MaxLen<Vec<PanelSeatOwned>, PANEL_ENTRIES_MAX> {
        first(self.0.iter().map(|seat| PanelSeatOwned {
            id: short(&seat.entry.id),
            api: short(&seat.entry.api),
            role: seat.role.as_deref().map(|role| RoleOwned(short(role))),
            why: seat.device.as_ref().err().map(|why| short(why)),
        }))
    }
}

fn check_picks(entries: &[DeviceEntry], picks: &[PanelRoleOwned]) -> Reply<()> {
    let is_good = |(at, pick): (usize, &PanelRoleOwned)| {
        let id = pick.device.as_str();
        let is_first = picks.iter().take(at).all(|before| before.device.as_str() != id);
        is_first && entries.iter().any(|entry| entry.id == id)
    };
    if picks.iter().enumerate().all(is_good) {
        Ok(())
    } else {
        Err(CallError::Api(PanelErrorOwned::BadDevices))
    }
}

/// The device among those `connected` that `entry` stands for.
async fn sit(caller: &Caller, entry: DeviceEntry, connected: &[Connected], picks: &[PanelRoleOwned]) -> Seat {
    let picked = picks.iter().find(|pick| pick.device.as_str() == entry.id).map(|pick| pick.role.0.as_str());
    let role = match places::place(&entry, connected, picked, None) {
        Ok(role) => role,
        Err(why) => return Seat { entry, role: None, device: Err(why) },
    };
    match Device::reach(caller.clone(), role.clone()).await {
        Ok(Some(device)) => Seat { entry, role: Some(role), device: Ok(device) },
        Ok(None) => Seat {
            entry,
            role: None,
            device: Err(format!("No device is connected as {role}")),
        },
        Err(error) => Seat { entry, role: Some(role), device: Err(error.to_string()) },
    }
}
