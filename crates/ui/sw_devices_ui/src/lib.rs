//! The Devices panel (DEV-1): the devices the WireWeaver hub finds, each with its role, label, serial number,
//! firmware, state and route; find one by its LEDs, connect and disconnect it.
//!
//! Every action is a `hub` command, sent through the gate as the person at the window, the way an agent's calls go;
//! the panel never changes the domain itself. [DevicesWidget] puts the panel in the app's tiles.

mod edit;
mod list;
mod model;
mod roles;
mod widget;

use egui::{ScrollArea, Ui};
use model::{Command, Done, Shown, Unread};
use std::collections::BTreeSet;
use sw_api::sw_devices_api::DeviceInfoOwned;
use ve_basics::calls::{Feed, Full};
use ve_theme::Tone;
use ve_theme::loading::SkeletonRows;
use ww_si::Millis;

pub use sw_panels::Api;
pub use widget::{DEVICES_INFO, DevicesWidget, is_devices};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_devices as _;
use sw_dfu as _;

/// The panel's title, also its tab's name.
pub const DEVICES_TITLE: &str = "Devices";

/// Placeholder rows while the first read of the devices runs.
const READING_ROWS: usize = 3;

/// How often the panel reads the devices again.
// TODO(DEV-12): follow the session's change feed, once it tells that the hub went away.
const REFRESH: Millis<u32> = Millis::new(1_000);

/// The busy-set key of a command sent for `role` while it has no device of its own.
pub(crate) fn role_key(role: &str) -> String {
    format!("role:{role}")
}

/// A command the panel's views ask for.
struct Ask {
    command: Command,
    /// The command in words, for the notice when it fails: "Connect pw0".
    what: String,
    /// The hub's key of the device it acts on.
    key: String,
}

/// What the views of one frame ask for.
#[derive(Default)]
pub(crate) struct Asks {
    commands: Vec<Ask>,
    /// Why a typed text was not sent.
    refused: Option<String>,
}

impl Asks {
    /// Sends `command` to `device`, said in words as `what`.
    pub(crate) fn send(&mut self, device: &DeviceInfoOwned, command: Command, what: String) {
        let key = device.key.0.as_str().to_owned();
        self.commands.push(Ask { command, what, key });
    }

    /// Sends `command` for `role`, said in words as `what`, while no device is bound to it.
    pub(crate) fn send_role(&mut self, role: &str, command: Command, what: String) {
        self.commands.push(Ask { command, what, key: role_key(role) });
    }

    /// Says why nothing is sent.
    pub(crate) fn refuse(&mut self, why: String) {
        self.refused = Some(why);
    }
}

/// The Devices panel.
pub struct DevicesPanel {
    api: Api,
    feed: Feed<Done>,
    shown: Option<Shown>,
    unread: Option<Unread>,
    /// What the last command that failed came to, shown until the next one succeeds.
    failed: Option<String>,
    /// The devices a command is on its way to, by the hub's key.
    busy: BTreeSet<String>,
    draft: edit::Draft,
    /// The role whose Remove is armed, asking to confirm.
    confirm_remove: Option<String>,
}

impl DevicesPanel {
    /// A panel over `api`, the command API behind its gate.
    pub fn new(api: Api) -> Self {
        Self {
            api,
            feed: Feed::new(REFRESH.into()),
            shown: None,
            unread: None,
            failed: None,
            busy: BTreeSet::new(),
            draft: edit::Draft::default(),
            confirm_remove: None,
        }
    }

    /// The devices listed, as last read.
    pub fn devices(&self) -> usize {
        self.shown.as_ref().map_or(0, |shown| shown.devices.len())
    }

    /// A frame of the panel: reads when due, takes the answers of finished commands, and draws; never blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        let api = &self.api;
        for done in self.feed.poll(ui.ctx(), || model::read(api.clone())) {
            self.finish(done);
        }
        let mut asks = Asks::default();
        let Self { shown, unread, failed, busy, draft, confirm_remove, .. } = self;
        if let Some(failed) = failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        if let Some(unread) = unread {
            ve_theme::props::notice(ui, unread.tone(), unread.to_string());
        }
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match shown {
            Some(shown) => {
                list::devices(ui, shown, busy, draft, &mut asks);
                roles::waiting(ui, shown, busy, confirm_remove, &mut asks);
            }
            None if unread.is_none() => {
                ui.add(SkeletonRows::new(READING_ROWS).waiting_for("The devices the WireWeaver hub finds"));
            }
            None => {}
        });
        if let Some(why) = asks.refused {
            self.failed = Some(why);
        }
        for ask in asks.commands {
            self.send(ask);
        }
    }

    fn send(&mut self, ask: Ask) {
        let Ask { command, what, key } = ask;
        match self.feed.send(model::send(self.api.clone(), command, what.clone(), key.clone())) {
            Ok(()) => {
                self.busy.insert(key);
            }
            Err(full @ Full { .. }) => self.failed = Some(format!("{what} was not sent: {full}")),
        }
    }

    fn finish(&mut self, done: Done) {
        match done {
            Done::Read(read) => {
                match read {
                    Ok(shown) => {
                        self.unread = None;
                        self.shown = Some(shown);
                    }
                    // What was listed is no longer known to be true.
                    Err(unread) => {
                        self.unread = Some(unread);
                        self.shown = None;
                    }
                }
            }
            Done::Sent { what, key, result } => {
                self.busy.remove(&key);
                self.failed = result.err().map(|error| format!("{what} failed: {error}"));
            }
        }
    }
}
