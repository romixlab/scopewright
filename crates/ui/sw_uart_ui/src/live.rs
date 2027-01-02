//! The terminal of one port: its panel under the head, its settings as this PC keeps them, and its recording.

use crate::head::{self, Ask};
use crate::keeper::Keeper;
use crate::panel::{Status, TerminalPanel};
use crate::ports::PortList;
use crate::recording::Recording;
use egui::{Context, Ui};
use std::sync::Arc;
use sw_api::sw_devices_api::DeviceState;
use sw_commands::Commands;
use sw_device_panels::PanelApi;
use sw_panels::Api;
use sw_uart::kept::Options;
use sw_uart::line::default_config;
use ve_theme::Tone;
use ww_uart::UartConfig;

/// What the head asked of the tile around the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wish {
    /// Connect the device.
    Connect,
    /// Show the list of ports.
    Ports,
}

/// How the device of the port stands for its tile.
pub(crate) struct Around {
    /// The device is there and only not connected.
    pub(crate) can_connect: bool,
    /// What is under way or went wrong with its connection.
    pub(crate) said: Option<Status>,
}

/// The terminal of one port.
pub(crate) struct Live {
    role: String,
    port: String,
    panel: TerminalPanel,
    /// What this PC keeps the port by, once its device is known.
    kept_as: Option<String>,
    /// The line settings kept last.
    kept_line: Option<UartConfig>,
    options: Options,
    recording: Recording,
    /// The rate in the head's field.
    typed: String,
    /// The person opened it, so it counts as the last choice.
    is_chosen: bool,
    /// The keyboard goes to the screen in the next frame.
    takes_keys: bool,
    /// It was drawn since the last [Self::logic].
    is_drawn: bool,
    /// The person has it open: other tiles find it by this.
    _open: Arc<()>,
}

impl Live {
    /// The terminal of the port `port` of the device of `role`, its requests to the port on the caller `asks`; `is_chosen` when the person opened it just now.
    pub(crate) fn new((api, asks): (&Api, PanelApi), (role, port): (&str, &str), is_chosen: bool, open: Arc<()>) -> Self {
        Self {
            role: role.to_owned(),
            port: port.to_owned(),
            panel: TerminalPanel::for_tile(asks, role.to_owned(), port.to_owned()),
            kept_as: None,
            kept_line: None,
            options: Options::default(),
            recording: Recording::new(api.clone(), role, port),
            typed: String::new(),
            is_chosen,
            takes_keys: is_chosen,
            is_drawn: false,
            _open: open,
        }
    }

    /// The line settings that the port took last, for the tile's frame.
    pub(crate) fn line(&self) -> Option<String> {
        self.panel.line_worked().map(sw_uart::line::short)
    }

    /// Takes in what came and sends what waits; also while the tile is hidden.
    pub(crate) fn logic(&mut self, ctx: &Context, list: &PortList, keeper: &mut Keeper, commands: &Commands) {
        self.begin(list, keeper);
        if self.options.stamps {
            self.panel.set_time(sw_panels::clock::text(commands.now()));
        }
        if !std::mem::take(&mut self.is_drawn) {
            self.panel.hidden();
        }
        self.panel.logic(ctx);
        self.recording.poll(ctx);
        self.keep_line(keeper);
    }

    /// Gives the panel the settings kept of the port, once the file is read and the device known.
    fn begin(&mut self, list: &PortList, keeper: &mut Keeper) {
        if !self.panel.waits_for_line() || !keeper.is_loaded() || !(list.is_read() || list.trouble().is_some()) {
            return;
        }
        let name = match list.device(&self.role) {
            Some(device) => device.kept_as(&self.port),
            // a device that no hub lists is known by its role alone
            None if self.panel.is_up() => format!("{}/{}", self.role, self.port),
            None => return,
        };
        let kept = keeper.of(&name);
        self.options = kept.options;
        self.panel.set_options(kept.options);
        self.kept_line = kept.line();
        self.panel.begin_with(self.kept_line.clone().unwrap_or_else(default_config));
        if self.is_chosen {
            keeper.opened(&name);
        }
        self.kept_as = Some(name);
    }

    /// Keeps the line settings once the port took them.
    fn keep_line(&mut self, keeper: &mut Keeper) {
        let (Some(name), Some(worked)) = (&self.kept_as, self.panel.line_worked()) else {
            return;
        };
        if self.kept_line.as_ref() != Some(worked) {
            self.kept_line = Some(worked.clone());
            keeper.change(name, |kept| kept.set_line(worked));
        }
    }

    /// What the head says: the device's connection, the port, the recording, the settings' file, the most pressing alone.
    fn status(&self, around: &mut Around, keeper: &Keeper) -> Option<Status> {
        let warn = |text: &str| Status { text: text.to_owned(), tone: Tone::Warn };
        around
            .said
            .take()
            .or_else(|| self.panel.status())
            .or_else(|| self.recording.trouble().map(warn))
            .or_else(|| keeper.trouble().map(warn))
    }

    /// Draws the head and the screen; what the head asks of the tile.
    pub(crate) fn ui(&mut self, ui: &mut Ui, mut around: Around, keeper: &mut Keeper) -> Option<Wish> {
        self.is_drawn = true;
        let shown = head::Shown {
            line: self.panel.line(),
            capabilities: self.panel.capabilities(),
            off: self.panel.off(),
            options: self.options,
            recording: (self.recording.is_on(), self.recording.off()),
            can_connect: around.can_connect,
            has_selection: self.panel.selected().is_some(),
            status: self.status(&mut around, keeper),
        };
        let asks = head::ui(ui, &shown, &mut self.typed);
        let mut wish = None;
        for ask in asks {
            wish = self.answer(ui.ctx(), ask, keeper).or(wish);
        }
        if std::mem::take(&mut self.takes_keys) {
            self.panel.focus(ui.ctx());
        }
        self.panel.show_screen(ui);
        wish
    }

    /// Does what the head asked, or gives it on.
    fn answer(&mut self, ctx: &Context, ask: Ask, keeper: &mut Keeper) -> Option<Wish> {
        self.takes_keys = !matches!(ask, Ask::Options(_) | Ask::Find | Ask::Ports);
        match ask {
            Ask::Line(config) => self.panel.set_line(config),
            Ask::Options(options) => self.set_options(options, keeper),
            Ask::Record => self.recording.switch(),
            Ask::Break => self.panel.send_break(),
            Ask::Copy => self.copy(ctx),
            Ask::Paste => self.panel.paste(ctx),
            Ask::Find => self.panel.find(),
            Ask::Connect => return Some(Wish::Connect),
            Ask::Ports => return Some(Wish::Ports),
        }
        None
    }

    /// Sends and shows as `options` say from now on, and keeps them for the port.
    fn set_options(&mut self, options: Options, keeper: &mut Keeper) {
        self.options = options;
        self.panel.set_options(options);
        if let Some(name) = &self.kept_as {
            keeper.change(name, |kept| kept.options = options);
        }
    }

    /// Copies the text selected on the screen.
    fn copy(&self, ctx: &Context) {
        if let Some(text) = self.panel.selected() {
            ctx.copy_text(text);
        }
    }

    /// The keyboard goes to the screen in the next frame.
    pub(crate) fn take_keys(&mut self) {
        self.takes_keys = true;
    }

    /// The tile is in another window.
    pub(crate) fn moved(&mut self) {
        self.panel.moved();
    }
}

/// How the device of a port at `state` stands, while a connection goes on (`is_connecting`) or failed for the reason `why`.
pub(crate) fn around(state: Option<DeviceState>, is_connecting: bool, why: Option<&str>) -> Around {
    let say = |tone, text: String| Some(Status { text, tone });
    let is_there = matches!(state, Some(DeviceState::Present));
    let said = match (is_connecting, why) {
        (true, _) => say(Tone::Neutral, "Connecting the device…".to_owned()),
        (false, Some(why)) if state != Some(DeviceState::Open) => say(Tone::Warn, format!("The device was not connected: {why}")),
        _ if is_there => say(Tone::Neutral, "The device is there and not connected".to_owned()),
        _ => None,
    };
    Around { can_connect: is_there && !is_connecting, said }
}
