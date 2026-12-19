//! The Devices panel (DEV-1): the devices found through the WireWeaver hub and directly (DEV-8), each with its role,
//! label, serial number, firmware, state and route; find one by its LEDs, connect, disconnect and move it (DEV-9).
//!
//! Every action is a `hub` command, sent through the gate as the person at the window, the way an agent's calls go;
//! the panel never changes the domain itself. It reads the devices again when the session's change feed tells that
//! they or the roles changed (DEV-12): a device plugged in, unplugged, or the hub going away. [DevicesWidget] puts the
//! panel in the app's tiles.

mod list;
mod model;
mod roles;
mod sources;
mod widget;

use egui::{ScrollArea, Ui};
use model::{Command, Done, Shown, Unread};
use std::collections::BTreeSet;
use sw_api::sw_devices_api::DeviceInfoOwned;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::Changes;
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

/// How long after a read that failed the panel reads again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// The busy-set key of the start of the LAN search.
pub(crate) const DISCOVER_KEY: &str = "discover";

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

    /// Starts the search of the local network.
    pub(crate) fn discover(&mut self) {
        self.commands.push(Ask {
            command: Command::Discover,
            what: "Discover".to_owned(),
            key: DISCOVER_KEY.to_owned(),
        });
    }

    /// Says why nothing is sent.
    pub(crate) fn refuse(&mut self, why: String) {
        self.refused = Some(why);
    }
}

/// The Devices panel.
pub struct DevicesPanel {
    api: Api,
    feed: Feed<Done, Changes>,
    shown: Option<Shown>,
    unread: Option<Unread>,
    /// What the last command that failed came to, shown until the next one succeeds.
    failed: Option<String>,
    /// The devices a command is on its way to, by the hub's key.
    busy: BTreeSet<String>,
}

/// Whether a change of the session changes what the panel shows: the devices or the roles.
fn shows(kind: &ChangeKind) -> bool {
    matches!(kind, ChangeKind::Devices | ChangeKind::Roles)
}

impl DevicesPanel {
    /// A panel over `api`, the command API behind its gate.
    pub fn new(api: Api) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), shows),
            api,
            shown: None,
            unread: None,
            failed: None,
            busy: BTreeSet::new(),
        }
    }

    /// The devices listed, as last read.
    pub fn devices(&self) -> usize {
        self.shown.as_ref().map_or(0, |shown| shown.devices.len())
    }

    /// A frame of the panel: reads when something changed, takes the answers of finished commands, and draws; never
    /// blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        let api = &self.api;
        for done in self.feed.poll(ui.ctx(), || model::read(api.clone())) {
            self.finish(ui.ctx(), done);
        }
        let mut asks = Asks::default();
        let Self { feed, shown, unread, failed, busy, .. } = self;
        if let Some(failed) = failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        if let Some(why) = feed.trigger().refused() {
            let text = format!("The session's changes are not followed, so this list may be a second old: {why}");
            ve_theme::props::notice(ui, Tone::Warn, text);
        }
        if let Some(unread) = unread {
            ve_theme::props::notice(ui, unread.tone(), unread.to_string());
        }
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match shown {
            Some(shown) => {
                list::devices(ui, shown, busy, &mut asks);
                roles::waiting(ui, shown, busy, &mut asks);
            }
            None if unread.is_none() => {
                ui.add(SkeletonRows::new(READING_ROWS).waiting_for("The devices on USB, the LAN and the hub"));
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

    fn finish(&mut self, ctx: &egui::Context, done: Done) {
        match done {
            Done::Read(read) => {
                match read {
                    Ok(shown) => {
                        self.unread = None;
                        self.shown = Some(shown);
                    }
                    // What was listed is no longer known to be true.
                    Err(unread) => {
                        if matches!(unread, Unread::Failed(_)) {
                            self.feed.read_within(ctx, RETRY.into());
                        }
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
