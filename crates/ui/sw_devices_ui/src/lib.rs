//! The Devices panel (DEV-1): the devices found through the WireWeaver hub and directly (DEV-8), each with its role,
//! label, serial number, firmware, state and route; find one by its LEDs, connect, disconnect and move it (DEV-9).
//!
//! Every action is a `hub` command, sent through the gate as the person at the window, the way an agent's calls go;
//! the panel never changes the domain itself. One that takes a device from the recording of another project asks first,
//! above the list (DEV-27). It reads the devices again when the session's change feed tells that they or the roles
//! changed (DEV-12): a device plugged in, unplugged, or the hub going away. [DevicesWidget] puts the
//! panel in the app's tiles.
// the levels of the commands nest deeper than the default of 128
#![recursion_limit = "256"]

mod connected;
mod firmware;
mod first;
mod guard;
mod list;
mod model;
mod roles;
mod sound;
mod sources;
mod widget;

use egui::{ScrollArea, Ui};
use guard::Guards;
use model::{Command, Done, Shown, Unread};
use std::collections::BTreeSet;
use sw_across::Across;
use sw_api::sw_devices_api::DeviceInfoOwned;
use sw_api::sw_session_api::ChangeKind;
use sw_device_panels::{About, OwnQuestions, PanelApi};
use sw_module_menus::Entry;
use sw_panels::{Changes, Failed};
use ve_basics::calls::im_promise::{Failure, Promise, Spec};
use ve_basics::calls::{Feed, Full};
use ve_theme::Tone;
use ve_theme::loading::SkeletonRows;
use ww_si::Millis;

pub use connected::{ConnectedDevice, ConnectedDevices};
pub use sound::take_record;
pub use sw_panels::Api;
pub use widget::{DEVICES_INFO, DevicesWidget, is_devices};

// The edge of the crate map; the `as _` goes once code names the crate.
use sw_dfu as _;

/// The panel's title, also its tab's name.
pub const DEVICES_TITLE: &str = "Devices";

/// Placeholder rows while the first read of the devices runs.
const READING_ROWS: usize = 3;

/// How long after a read that failed the panel reads again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// Connects the device listed under `key` and opens its views: the generic one and one dedicated view of each kind its
/// API has, one with live values in front. For an app opened on one device, such as a browser page (PLAT-6).
#[must_use]
pub fn open_device(api: &Api, key: String) -> Promise<(), Failed> {
    sw_panels::run(api, Spec::command("devices.open_device"), move |caller| {
        let key = key.clone();
        async move {
            let cx = caller.cx();
            first::open_device(&caller, &cx, &key).await.map_err(Failed::from)
        }
    })
}

/// The reason of [show_problem], one for the app's windows.
#[derive(Default, PartialEq)]
struct Problem(Option<String>);

/// Shows on every Devices panel, whole, why a device opened outside of it did not open, such as a browser page's, until
/// a command of a panel succeeds.
pub fn show_problem(ctx: &egui::Context, why: String) {
    Across::of(ctx).give(Problem(Some(why)));
}

/// Whether the Devices panels show the reason of [show_problem] now.
pub fn shows_problem(ctx: &egui::Context) -> bool {
    Across::of(ctx).show(ctx, |Problem(why)| why.is_some())
}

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
    /// The caller of its commands, and the questions before one that takes a device from the recording of another project
    /// (DEV-27).
    asks: OwnQuestions,
    feed: Feed<Done, Failed, Changes>,
    shown: Option<Shown>,
    unread: Option<Unread>,
    /// What the last command that failed came to, shown until the next one succeeds.
    failed: Option<String>,
    /// The devices a command is on its way to, by the hub's key.
    busy: BTreeSet<String>,
    /// What each open device did to protect itself, and its ping times (DEV-38).
    guards: Guards,
    /// The entries that the modules in use have.
    entries: Vec<Entry>,
}

/// Whether a change of the session changes what the panel shows: the devices or the roles.
fn shows(kind: &ChangeKind) -> bool {
    matches!(kind, ChangeKind::Devices | ChangeKind::Roles)
}

impl DevicesPanel {
    /// A panel over `api`, the command API behind its gate on a caller that asks.
    pub fn new(api: PanelApi) -> Self {
        let asks = OwnQuestions::new(api);
        Self {
            feed: sw_panels::following(asks.api().clone(), shows),
            asks,
            shown: None,
            unread: None,
            failed: None,
            busy: BTreeSet::new(),
            guards: Guards::default(),
            entries: Vec::new(),
        }
    }

    /// The devices listed, as last read.
    pub fn devices(&self) -> usize {
        self.shown.as_ref().map_or(0, |shown| shown.devices.len())
    }

    /// Follows what each open device listed does to protect itself, on callers that ask the person, which `make` gives.
    /// Before [Self::ui] in each frame; without it the cards show what the devices declare and no more (DEV-38).
    pub fn protect(&mut self, make: &dyn Fn() -> Option<PanelApi>) {
        if let Some(shown) = &self.shown {
            self.guards.follow(shown, make);
        }
    }

    /// Shows `entries` of modules in the menu of each device they fit (DATA-25). Before [Self::ui] in each frame, so that those
    /// of a module turned off are gone.
    pub fn offer(&mut self, entries: Vec<Entry>) {
        self.entries = entries;
    }

    /// A frame of the panel: reads when something changed, takes the answers of finished commands, and draws; never
    /// blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        self.draw(ui);
    }

    /// Takes the answers of finished reads and commands, and reads when something changed.
    fn poll(&mut self, ctx: &egui::Context) {
        self.asks.poll(ctx, self.feed.commands_waiting() > 0);
        let api = self.asks.api();
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("hub.read"), model::read)) {
            if matches!(&done, Ok(Done::Sent { result: Ok(()), .. })) {
                Across::of(ctx).give(Problem(None));
            }
            self.finish(done);
        }
        if let Some(error) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            // What was listed is no longer known to be true.
            self.unread = Some(Unread::Failed(error));
            self.shown = None;
        }
        if self.feed.commands_waiting() == 0 {
            // a command lost on its way says no key: none waits, so no device is busy
            self.busy.clear();
        }
    }

    /// Draws the list and its notices, then sends what was asked in it.
    fn draw(&mut self, ui: &mut Ui) {
        let mut asks = Asks::default();
        let Self {
            asks: questions,
            feed,
            shown,
            unread,
            failed,
            busy,
            guards,
            entries,
        } = self;
        if let Some(failed) = failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        let told = shown.as_ref().is_some_and(|shown| shown.devices.iter().any(|device| device.mismatch.is_some()));
        // The card of a device whose versions differ says it better (DEV-36).
        if let Some(problem) = Across::of(ui.ctx()).show(ui.ctx(), |Problem(why)| why.clone()).filter(|_| !told) {
            ve_theme::props::notice(ui, Tone::Crit, problem);
        }
        if let Some(why) = feed.trigger().refused() {
            let text = format!("The session's changes are not followed, so this list may be a second old: {why}");
            ve_theme::props::notice(ui, Tone::Warn, text);
        }
        if let Some(unread) = unread {
            ve_theme::props::notice(ui, unread.tone(), unread.to_string());
        }
        questions.ui(ui, About::hub(), feed.commands_waiting() > 0);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match shown {
            Some(shown) => {
                list::devices(ui, (shown, guards, entries), busy, &mut asks);
                roles::waiting(ui, shown, busy, &mut asks);
                sound::section(ui, (shown, entries), busy, &mut asks);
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
        let (api, named, keyed) = (self.asks.api(), what.clone(), key.clone());
        let send = move |api| model::send(api, command.clone(), named.clone(), keyed.clone());
        match self.feed.send(|| sw_panels::run(api, Spec::command("hub.send"), send)) {
            Ok(()) => {
                self.busy.insert(key);
            }
            Err(full @ Full { .. }) => self.failed = Some(format!("{what} was not sent: {full}")),
        }
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Read(Ok(shown))) => {
                self.unread = None;
                self.shown = Some(shown);
            }
            // What was listed is no longer known to be true.
            Ok(Done::Read(Err(unread))) => {
                self.unread = Some(unread);
                self.shown = None;
            }
            Ok(Done::Sent { what, key, result }) => {
                self.busy.remove(&key);
                self.failed = result.err().map(|error| format!("{what} failed: {error}"));
            }
            Err(failure) => self.failed = Some(format!("A command failed: {failure}")),
        }
    }
}
