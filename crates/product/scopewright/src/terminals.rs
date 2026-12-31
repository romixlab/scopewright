//! The ways of a window to a terminal (UART-5): the serial ports in its command palette, and what a device's card, its tree
//! or a terminal asks for. A port with a terminal open brings that tile to the front, in whichever window it is.

use eframe::egui::Context;
use sw_panels::TerminalAsk;
use sw_uart_ui::{PortList, PortRow, Ports};
use ve_app::ve_shell::PaletteItem;
use ve_theme::icons::ph;

use crate::window::{Asked, Window};

/// The command palette's group of serial ports, which `$` narrows to.
pub(crate) const TERMINALS_GROUP: &str = "Terminals";

/// A port as the palette shows it.
struct Entry {
    id: String,
    title: String,
    row: PortRow,
}

/// The serial ports of a window's session, and the terminal asked for there.
pub(crate) struct Terminals {
    list: PortList,
    entries: Vec<Entry>,
    /// With the frame of the click: egui may draw a frame in two passes, and both see it. The next frame opens the tile.
    asked: Option<(u64, TerminalAsk)>,
}

impl Terminals {
    /// Those of the session `api` calls.
    pub(crate) fn new(api: sw_panels::Api) -> Self {
        Self { list: PortList::new(api), entries: Vec::new(), asked: None }
    }

    /// Takes in which ports there are.
    pub(crate) fn poll(&mut self, ctx: &Context) {
        if self.list.poll(ctx) {
            let entry = |row: PortRow| Entry {
                id: format!("{} {}", row.role, row.port),
                title: format!("Terminal: {}", row.title),
                row,
            };
            self.entries = self.list.rows().into_iter().map(entry).collect();
        }
    }

    /// The ports as entries of the command palette.
    pub(crate) fn palette(&self) -> impl Iterator<Item = PaletteItem<'_>> {
        let item = |entry| {
            let Entry { id, title, row } = entry;
            let help = "Opens a terminal on this serial port, or brings the one open on it to the front";
            PaletteItem::new(id, title).icon(ph::TERMINAL_WINDOW).help(help).detail(&row.role)
        };
        self.entries.iter().map(item)
    }

    /// The terminal of the entry `id` of the palette.
    pub(crate) fn picked(&self, id: &str) -> Option<TerminalAsk> {
        let entry = self.entries.iter().find(|entry| entry.id == id)?;
        Some(TerminalAsk { role: entry.row.role.clone(), port: entry.row.port.clone() })
    }

    /// Opens the terminal of `ask` in the next frame of `ctx`.
    pub(crate) fn ask(&mut self, ctx: &Context, ask: TerminalAsk) {
        self.asked = Some((ctx.cumulative_frame_nr(), ask));
        ctx.request_repaint();
    }

    /// What was asked for in an earlier frame than the one `ctx` draws; given once.
    fn take(&mut self, ctx: &Context) -> Option<TerminalAsk> {
        let frame = ctx.cumulative_frame_nr();
        self.asked.take_if(|(asked, _)| *asked != frame).map(|(_, ask)| ask)
    }

    /// The only port of the device of `role`, where that is known.
    fn only_port(&self, role: &str) -> Option<String> {
        match &self.list.device(role)?.ports {
            Ports::Known(ports) => <&[String; 1]>::try_from(ports.as_slice()).ok().map(|[port]| port.clone()),
            Ports::Unopened | Ports::Failed(_) => None,
        }
    }

    /// Whether the ports of the device of `role` are not known until it is connected.
    fn is_unopened(&self, role: &str) -> bool {
        self.list.device(role).is_some_and(|device| device.ports == Ports::Unopened)
    }
}

impl Window {
    /// Takes the terminal picked in the palette as `id`, or asked for by a tile of the window, to open it in the next frame.
    pub(crate) fn note_terminal(&mut self, ctx: &Context, id: Option<&str>) {
        let picked = id.and_then(|id| self.terminals.picked(id));
        let asked = picked.or_else(|| sw_panels::take_terminal(ctx, |id| id == self.commands.focused()));
        if let Some(ask) = asked {
            self.terminals.ask(ctx, ask);
        }
    }

    /// The terminal asked for in an earlier frame, for the app to look for in all windows.
    pub(crate) fn follow_terminal(&mut self, ctx: &Context) -> Option<Asked> {
        let mut ask = self.terminals.take(ctx)?;
        if ask.port.is_empty() && !ask.role.is_empty() {
            let known = self.terminals.only_port(&ask.role);
            // a device not connected tells no ports: a terminal it had is the one meant
            let open = || {
                let is_waiting = self.terminals.is_unopened(&ask.role);
                let mut open = self.shell.widgets().filter_map(sw_panels::on_port);
                open.find(|(role, port)| is_waiting && *role == ask.role && !port.is_empty()).map(|(_, port)| port)
            };
            if let Some(port) = known.or_else(open) {
                ask.port = port;
            }
        }
        ask.send(ctx);
        Some(Asked::Terminal(self.commands.focused(), ask))
    }

    /// Opens a new tile for `ask`, as a tab in front.
    pub(crate) fn open_terminal(&mut self, ask: &TerminalAsk) {
        match ask.widget() {
            Some(widget) => self.open_widget(None, (widget, None)),
            None => self.warn("The terminal did not open: this build has none, or the port's name is too long".to_owned()),
        }
    }
}
