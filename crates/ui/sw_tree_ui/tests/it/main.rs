//! The generic device view, headless through `egui_kittest`, over the real command API behind its gate and the fake
//! Portwright and a counting device in a hub in memory: the person calls, reads, writes, watches and opens dedicated
//! views by clicking.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

mod dedicated;
mod effects;
mod fields;
mod folding;
mod making;
mod questions;
mod requests;
mod slots;
mod tree;

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::RoleOwned;
use sw_commands::Commands;
use sw_devices::FakeHub;
use sw_fake_device::{FakeMeter, FakeNumbers, FakePortwright};
use sw_fields_ui::DeviceFields;
use sw_panels::{TraitName, WidgetKind};
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_tree_ui::{Settings, TreePanel};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The role the fake hub names the first device by.
const ROLE: &str = "portwright0";

/// The role the fake hub names the counting device by.
const NUMBERS: &str = "numbers0";

/// The role the fake hub names the metering device by.
const METER: &str = "meter0";

/// The kind of the tile of a panel file.
const PANEL_FILE: &str = "panel-file";

/// The kind of the test's dedicated view of a bank.
const BANK_VIEW: &str = "bank-view";

/// A widget that shows nothing.
#[derive(serde::Serialize, serde::Deserialize)]
struct Blank;

#[typetag::serde]
impl ve_widget::Widget for Blank {
    fn init(&mut self, _cx: &ve_widget::context::Context) {}

    fn base_title(&self) -> &'static str {
        "Bank"
    }

    fn ui(&mut self, _ui: &mut egui::Ui, _cx: &ve_widget::context::Context, _id: egui::Id) {}
}

inventory::submit!(WidgetKind {
    kind: BANK_VIEW,
    about: "Nothing, for a bank of the fake",
    traits: &[TraitName { krate: "sw_fake_device", name: "BankApi" }],
    spawn: |_| Box::new(Blank),
});

/// The view and its settings, as its widget holds them.
struct View {
    panel: TreePanel,
    settings: Settings,
}

/// A session of the person with one fake Portwright found, connected under [ROLE] when `connected`, and a counting
/// device and a metering one found but not connected.
struct Bench {
    api: sw_api::Caller,
    commands: Commands,
    device: Arc<FakePortwright>,
    meter: Arc<FakeMeter>,
    hub: Arc<FakeHub>,
}

impl Bench {
    fn new(connected: bool) -> Self {
        Self::with(connected, FakePortwright::new())
    }

    /// As [Bench::new], with `device` as the Portwright.
    fn with(connected: bool, device: FakePortwright) -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        commands.set_widget_kinds([BANK_VIEW.to_owned(), sw_panels::DEVICE_API.to_owned(), PANEL_FILE.to_owned()]);
        let hub = Arc::new(FakeHub::new());
        let device = Arc::new(device);
        hub.plug("portwright", "0A1B", device.clone());
        hub.plug("numbers", "0C2D", Arc::new(FakeNumbers::new()));
        let meter = Arc::new(FakeMeter::new());
        hub.plug("meter", "0E3F", meter.clone());
        commands.use_hub(hub.clone());
        let bench = Self { api: commands.caller(), commands, device, meter, hub };
        if connected {
            bench.connect();
        }
        bench
    }

    /// Connects the device of [ROLE].
    fn connect(&self) {
        self.connect_to(ROLE);
    }

    /// Connects the device the hub names `role`.
    fn connect_to(&self, role: &str) {
        let role = RoleOwned(MaxLen::new(role.to_owned()).expect("short"));
        block_on(self.api.hub().connect(&CallContext::local(), role)).expect("found");
    }

    /// Disconnects the device of [ROLE].
    fn disconnect(&self) {
        let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
        block_on(self.api.hub().disconnect(&CallContext::local(), role)).expect("connected");
    }

    /// The view of [ROLE], settled.
    fn view(&self) -> Harness<'static, View> {
        self.view_of(ROLE)
    }

    /// The view of the device under `role`, settled.
    fn view_of(&self, role: &str) -> Harness<'static, View> {
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let asking = sw_panels::Asking::of(&self.commands, runtime).expect("the person's");
        let fields = DeviceFields::new(self.commands.clone(), asking.api().clone());
        let view = View {
            panel: TreePanel::asking(asking, role.to_owned()).dragging(fields),
            settings: Settings::default(),
        };
        let ui = |view: &mut View, ui: &mut egui::Ui| view.panel.ui(ui, &mut view.settings);
        let mut h = sw_ui_testkit::settled(vec2(900.0, 420.0), manual, ui, view);
        h.run_steps(6);
        h
    }

    /// The kind and source path of each widget of the layout.
    fn widgets(&self) -> Vec<(String, String)> {
        let widgets = block_on(self.api.layouts().widgets(&CallContext::local())).expect("read");
        let path = |widget: &sw_api::sw_api_types::WidgetRefOwned| {
            sw_panels::device_source(widget.source.as_ref())
                .map(|source| source.path.as_str().to_owned())
                .unwrap_or_default()
        };
        widgets.into_inner().iter().map(|widget| (widget.kind.as_str().to_owned(), path(widget))).collect()
    }
}

/// Scrolls the one control named `label` into view.
fn scroll_to(h: &mut Harness<'_, View>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(6);
}

/// Clicks the one control named `label` and lets what it asked for end.
fn click(h: &mut Harness<'_, View>, label: &str) {
    scroll_to(h, label);
    h.get_by_label(label).click();
    h.run_steps(6);
}

/// Types `text` in place of what the field `label` holds.
fn type_in(h: &mut Harness<'_, View>, label: &str, text: &str) {
    scroll_to(h, label);
    h.get_by_label(label).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
}

/// Whether the control named `label` is off.
fn disabled(h: &Harness<'_, View>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}
