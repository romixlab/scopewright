//! The devices of a panel: each entry with the device it stands for, followed as every device panel follows its own.

use crate::entries::Revision;
use egui::Context;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api::sw_session_api::ChangeKind;
use sw_device_panels::{DevicePanel, PanelApi, Place};
use sw_panel_files::bind::{self, DeviceEntry};
use sw_panel_files::{PanelOwned, UseIndex, places};
use sw_panels::{Api, Changes, Failed, Home, LaneLooks};
use sw_tree::Items;
use sw_tree::device::{Connected, connected};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_device::State;
use ww_self::ApiBundleOwned;
use ww_si::Millis;

/// How long after a read that failed the devices are read again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// One device entry of the panel.
pub(crate) struct Seat {
    pub(crate) entry: DeviceEntry,
    /// The device it stands for; `None` while none is known.
    pub(crate) device: Option<DevicePanel<Items>>,
    /// Why it stands for none.
    why: String,
    /// The roles it can stand for.
    pub(crate) offers: Vec<String>,
    /// The API of the device, which stays as it leaves: its last values are of these types.
    pub(crate) model: Option<Arc<ApiBundleOwned>>,
    /// When the API was another one last.
    pub(crate) changed: Revision,
}

impl Seat {
    fn new(entry: DeviceEntry) -> Self {
        Self {
            entry,
            device: None,
            why: "The connected devices are not read yet".to_owned(),
            offers: Vec::new(),
            model: None,
            changed: Revision::default(),
        }
    }

    /// The role of its device.
    pub(crate) fn role(&self) -> Option<&str> {
        self.device.as_ref().map(|device| device.place().role.as_str())
    }

    /// The state of what shows or sets its item `path`.
    pub(crate) fn state(&self, path: &str) -> State {
        match &self.device {
            Some(device) => device.known(path),
            None => State::gone(self.why.clone()),
        }
    }

    /// How the device stands as a whole.
    pub(crate) fn stands(&self) -> State {
        self.device.as_ref().map_or_else(|| State::gone(self.why.clone()), DevicePanel::state)
    }

    /// Takes the API of the device where it is another one.
    fn take_model(&mut self, now: Revision) {
        let Some(model) = self.device.as_ref().and_then(DevicePanel::device).map(|device| device.bundle()) else {
            return;
        };
        if !self.model.as_ref().is_some_and(|known| Arc::ptr_eq(known, model)) {
            self.model = Some(Arc::clone(model));
            self.changed = now;
        }
    }
}

/// The devices of one panel.
pub(crate) struct Seats {
    seats: Vec<Seat>,
    api: Api,
    feed: Feed<Vec<Connected>, Failed, Changes>,
    connected: Option<Vec<Connected>>,
    /// When [Self::connected] was read last.
    read: Revision,
    /// Why it could not be read.
    unread: Option<String>,
    /// The list of parts shows the connected devices, also for a panel that names none.
    pub(crate) is_list_wanted: bool,
}

/// What a device panel is opened with: the widgets' context, the window of the tile and the looks of its lanes.
pub(crate) struct Opening<'a> {
    pub(crate) cx: &'a ve_widget::context::Context,
    pub(crate) home: &'a Home,
    pub(crate) looks: &'a LaneLooks,
}

impl Seats {
    /// The devices `panel` names, looked for through `api`.
    pub(crate) fn new(api: Api, panel: &PanelOwned) -> Self {
        Self {
            seats: bind::devices(panel).into_iter().map(Seat::new).collect(),
            feed: sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles)),
            api,
            connected: None,
            read: Revision::default(),
            unread: None,
            is_list_wanted: false,
        }
    }

    /// The devices `panel` names, after its text changed: one with the same items goes on, so neither its values nor an
    /// open question go.
    pub(crate) fn renew(&mut self, panel: &PanelOwned) {
        let mut before = core::mem::take(&mut self.seats);
        let renewed = bind::devices(panel).into_iter().map(|entry| {
            let same = |seat: &Seat| (&seat.entry.id, &seat.entry.api, &seat.entry.items) == (&entry.id, &entry.api, &entry.items);
            match before.iter().position(same) {
                Some(at) => Seat { entry, ..before.swap_remove(at) },
                None => Seat::new(entry),
            }
        });
        self.seats = renewed.collect();
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Seat> {
        self.seats.iter()
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Seat> {
        self.seats.iter_mut()
    }

    /// The command API that they are asked through.
    pub(crate) const fn api(&self) -> &Api {
        &self.api
    }

    /// The devices connected now, or why they are not known.
    pub(crate) fn connected(&self) -> Result<&[Connected], &str> {
        let unread = self.unread.as_deref().unwrap_or("The connected devices are not read yet");
        self.connected.as_deref().ok_or(unread)
    }

    /// When the connected devices were read last: one of the same name may be another one since.
    pub(crate) const fn read(&self) -> Revision {
        self.read
    }

    /// The panel's name for the device `role` with the API `api`: that of the entry that stands for it, else of one that
    /// stands for none yet.
    pub(crate) fn id_of(&self, role: &str, api: &str) -> Option<&str> {
        let same = || self.seats.iter().filter(|seat| seat.entry.api == api);
        let found = same().find(|seat| seat.role() == Some(role)).or_else(|| same().find(|seat| seat.role().is_none()));
        found.map(|seat| seat.entry.id.as_str())
    }

    /// The device of the entry `of`.
    pub(crate) fn of(&self, of: UseIndex) -> Option<&Seat> {
        self.seats.iter().find(|seat| seat.entry.entry == of)
    }

    pub(crate) fn of_mut(&mut self, of: UseIndex) -> Option<&mut Seat> {
        self.seats.iter_mut().find(|seat| seat.entry.entry == of)
    }

    /// Takes what the devices and the session sent since the last frame; it never blocks. `picked` holds the roles the
    /// person chose, by the panel's names.
    pub(crate) fn poll(&mut self, ctx: &Context, now: Revision, opening: &Opening<'_>, picked: &BTreeMap<String, String>) {
        if self.seats.is_empty() && !self.is_list_wanted {
            return;
        }
        let api = &self.api;
        let read = self.feed.poll(ctx, || {
            sw_panels::run(api, Spec::read("panel.devices"), |caller| async move { Ok(connected(&caller).await?) })
        });
        if let Some(read) = read.into_iter().filter_map(Result::ok).next_back() {
            self.connected = Some(read);
            self.read = now;
        }
        let failed = sw_panels::failed_read(&mut self.feed, ctx, RETRY);
        self.unread = failed.map(|why| format!("The connected devices could not be read: {why}"));
        for seat in &mut self.seats {
            match &self.connected {
                Some(connected) => sit(seat, connected, opening, picked),
                None => {
                    if let Some(why) = &self.unread {
                        seat.why.clone_from(why);
                    }
                }
            }
            if let Some(device) = &mut seat.device {
                device.poll(ctx);
            }
            seat.take_model(now);
        }
    }
}

/// Gives `seat` the device it stands for among those `connected`.
fn sit(seat: &mut Seat, connected: &[Connected], opening: &Opening<'_>, picked: &BTreeMap<String, String>) {
    let picked = picked.get(&seat.entry.id).map(String::as_str);
    let placed = places::place(&seat.entry, connected, picked, seat.role());
    seat.offers = places::offers(&seat.entry, connected).map(str::to_owned).collect();
    match placed {
        Ok(role) if seat.role() == Some(role.as_str()) => {}
        Ok(role) => {
            let Some(api) = PanelApi::of(opening.cx, opening.home) else {
                "The app gave this panel no session".clone_into(&mut seat.why);
                return;
            };
            let place = Place { role, path: String::new() };
            let items = Arc::clone(&seat.entry.items);
            seat.device = Some(DevicePanel::of_items(api.with_looks(opening.looks), place, items));
            seat.model = None;
        }
        Err(why) => (seat.device, seat.why) = (None, why),
    }
}
