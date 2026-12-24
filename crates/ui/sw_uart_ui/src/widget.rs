//! The terminal as a widget of the app's tiles: the dedicated view of `ww_uart::Uart`, which the device view opens on
//! a port with `layouts.open_widget("uart-terminal", {role, "uart[0]"})`; it keeps the role, the port and how it
//! sends with its tab.

use crate::panel::{SendSettings, TerminalPanel};
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_panels::{TraitName, WidgetKind};
use sw_uart::port::{UART_CRATE, UART_TRAIT};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The widget's kind in a layout.
pub const UART_TERMINAL: &str = "uart-terminal";

/// The tab's title when it names no port.
const TITLE: &str = "UART";

inventory::submit!(WidgetKind {
    kind: UART_TERMINAL,
    about: "A UART port: the text it receives with its escape codes, text or hex to send, its line settings",
    traits: &[TraitName { krate: UART_CRATE, name: UART_TRAIT }],
    spawn: |source| {
        let (role, port) = sw_panels::device_source(source)
            .map(|source| (source.role.0.as_str(), source.path.as_str()))
            .unwrap_or_default();
        Box::new(UartWidget::new(role.to_owned(), port.to_owned()))
    },
});

/// The terminal of one port of the device of one role.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UartWidget {
    role: String,
    port: String,
    send: SendSettings,
    #[serde(skip)]
    panel: Option<TerminalPanel>,
    /// The window it is in, also for the work of a hidden tab.
    #[serde(skip)]
    home: sw_panels::Home,
}

impl UartWidget {
    /// The terminal of the port at the path `port` of the device of `role`; it reaches the port once the app gives it
    /// the session.
    pub fn new(role: String, port: String) -> Self {
        Self {
            role,
            port,
            send: SendSettings::default(),
            panel: None,
            home: sw_panels::Home::default(),
        }
    }
}

#[typetag::serde]
impl Widget for UartWidget {
    fn init(&mut self, cx: &Context) {
        let (role, port, send) = (self.role.clone(), self.port.clone(), self.send);
        self.home = sw_panels::Home::of(cx);
        self.panel = sw_panels::api(cx, &self.home).map(|api| TerminalPanel::new(api, role, port, send));
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        if self.port.is_empty() {
            TITLE.into()
        } else {
            format!("{} {}", self.role, self.port).into()
        }
    }

    /// Also runs while the tab is hidden: the port goes on sending, and a full queue would drop what it sent.
    fn logic(&mut self, _cx: &Context) {
        if self.role.is_empty() || self.port.is_empty() {
            return;
        }
        if let (Some(panel), Some(ctx)) = (&mut self.panel, self.home.ctx()) {
            panel.logic(&ctx);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        if self.role.is_empty() || self.port.is_empty() {
            ve_theme::props::notice(ui, Tone::Crit, "This view names no UART: open it from a device's API.");
            return;
        }
        sw_panels::show(self.panel.as_mut(), ui, TerminalPanel::ui);
        if let Some(panel) = &self.panel {
            self.send = panel.send_settings();
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        let line = self.panel.as_ref().and_then(TerminalPanel::line_set).map(sw_uart::line::short);
        FrameSpec {
            about: "One UART port: what it receives drawn as a terminal draws it, text or hex sent to it, and its \
                    line settings."
                .to_owned(),
            stats: line.into_iter().map(|line| ("line".to_owned(), line)).collect(),
            ..FrameSpec::default()
        }
    }
}
