//! The tile "Terminal" (UART-5): one list of everything it can open, then the terminal of the port chosen; a shell of
//! this PC takes its place. It keeps the role and the port with its tab.

use crate::connecting::Connecting;
use crate::keeper::Keeper;
use crate::live::{self, Live, Wish};
use crate::pick::{Offer, Pick, Picker};
use crate::ports::{PortList, Ports};
use egui::{Context as Window, Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Weak};
use sw_across::Across;
use sw_api::sw_api_types::SessionId;
use sw_commands::Commands;
use sw_device_panels::PanelApi;
use sw_panels::{Api, Home, WidgetKind};
use sw_terminal_ask::{TERMINAL, TerminalAsk};
use sw_uart::kept::SHELL;
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};

/// The tile's title before it has a port.
const TITLE: &str = "Terminal";

inventory::submit!(WidgetInfo {
    base_title: TITLE,
    group_path: "",
    tags: &["terminal", "shell", "serial", "port", "uart", "com", "tty", "console", "baud"],
    spawn_fn: || Box::new(TerminalWidget { is_chosen: true, ..TerminalWidget::default() }),
});

inventory::submit!(WidgetKind {
    kind: TERMINAL,
    about: "A terminal: a list of every serial port and a shell of this PC; or the port it is opened on",
    // the UART view is the dedicated one, and "open all" opens one of each kind
    traits: &[],
    spawn: |source| {
        let (role, port) = sw_panels::device_source(source)
            .map(|source| (source.role.0.as_str(), source.path.as_str()))
            .unwrap_or_default();
        Box::new(TerminalWidget::new(role.to_owned(), port.to_owned()))
    },
});

/// The ports that terminals have open, in every window.
#[derive(Default)]
struct Open(Vec<(SessionId, String, String, Weak<()>)>);

impl Open {
    /// Adds the port `port` of the device of `role`, for as long as what it gives is held.
    fn add(&mut self, session: SessionId, role: &str, port: &str) -> Arc<()> {
        let held = Arc::new(());
        self.0.retain(|(.., held)| held.strong_count() > 0);
        self.0.push((session, role.to_owned(), port.to_owned(), Arc::downgrade(&held)));
        held
    }

    fn has(&self, session: SessionId, role: &str, port: &str) -> bool {
        let is_it = |at: &(SessionId, String, String, Weak<()>)| at.0 == session && at.1 == role && at.2 == port;
        self.0.iter().any(|at| is_it(at) && at.3.strong_count() > 0)
    }
}

/// A terminal on a port, or on none yet.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalWidget {
    /// The role of the device; empty before the person chose.
    role: String,
    /// The path of the port; empty before the person chose.
    port: String,
    /// What the port is called, for the tab while its device is away.
    name: String,
    /// The person opened it just now: it takes the keyboard, and connects the device.
    #[serde(skip)]
    is_chosen: bool,
    #[serde(skip)]
    desk: Option<Desk>,
    #[serde(skip)]
    home: Home,
}

/// What the tile works with, once the app gave it the session.
struct Desk {
    api: Api,
    commands: Commands,
    list: PortList,
    keeper: Keeper,
    picker: Picker,
    connecting: Connecting,
    live: Option<Live>,
    /// The device chosen opens its port by itself, if it has only one.
    opens_only: bool,
    /// Why the last choice did not open.
    failed: Option<String>,
    /// What takes the place of the tile.
    next: Option<Box<dyn Widget>>,
}

impl TerminalWidget {
    /// The terminal of the port at the path `port` of the device of `role`; without a port the list of those the device
    /// has, without a role the list of everything.
    pub fn new(role: String, port: String) -> Self {
        Self { role, port, ..Self::default() }
    }

    /// Takes in what changed, connects the device where it is wanted, and opens the port once it is known.
    fn work(&mut self, ctx: &Window) {
        let Some(desk) = &mut self.desk else { return };
        desk.list.poll(ctx);
        desk.keeper.poll();
        if self.role.is_empty() {
            return;
        }
        if desk.list.is_read() {
            let state = desk.list.device(&self.role).map(|device| device.state);
            desk.connecting.poll(&desk.api, &self.role, state);
        }
        if self.port.is_empty()
            && let Some(port) = desk.only_port(ctx, &self.role)
        {
            self.port = port;
        }
        if self.port.is_empty() {
            return;
        }
        if let Some(device) = desk.list.device(&self.role) {
            let title = device.title(&self.port);
            if self.name != title {
                self.name = title;
            }
        }
        if desk.live.is_none() {
            let session = desk.commands.focused();
            let open = Across::of(ctx).with(|open: &mut Open| open.add(session, &self.role, &self.port));
            let asks = PanelApi::asking_all_on(&desk.commands, desk.api.runtime().clone());
            desk.live = Some(Live::new((&desk.api, asks), (&self.role, &self.port), self.is_chosen, open));
        }
        if let Some(live) = &mut desk.live {
            live.logic(ctx, &desk.list, &mut desk.keeper, &desk.commands);
        }
    }

    /// Does what the person chose from the list.
    fn pick(&mut self, ctx: &Window, pick: Pick) {
        let Some(desk) = &mut self.desk else { return };
        desk.failed = None;
        match pick {
            Pick::Shell => match sw_terminal_ask::new_shell(ctx) {
                Ok(shell) => {
                    desk.keeper.opened(SHELL);
                    desk.next = Some(shell);
                }
                Err(why) => desk.failed = Some(why),
            },
            Pick::Port { role, port } => {
                if desk.is_elsewhere(ctx, &role, &port) {
                    return;
                }
                desk.connecting.want();
                (self.role, self.port, self.is_chosen) = (role, port, true);
            }
            Pick::Device(role) => {
                desk.connecting.want();
                desk.opens_only = true;
                (self.role, self.is_chosen) = (role, true);
            }
            Pick::All => self.leave(),
        }
        ctx.request_repaint();
    }

    /// Closes the port and lists everything.
    fn leave(&mut self) {
        self.role.clear();
        self.port.clear();
        self.name.clear();
        self.is_chosen = true;
        if let Some(desk) = &mut self.desk {
            desk.live = None;
            desk.opens_only = false;
            desk.connecting.leave();
            desk.picker.begin();
        }
    }

    /// Draws the terminal of the port, or the list.
    fn draw(&mut self, ui: &mut Ui) {
        let Some(desk) = &mut self.desk else { return };
        let state = desk.list.device(&self.role).map(|device| device.state);
        let around = live::around(state, desk.connecting.is_connecting(), desk.connecting.trouble());
        if let Some(live) = &mut desk.live {
            match live.ui(ui, around, &mut desk.keeper) {
                Some(Wish::Connect) => desk.connecting.want(),
                Some(Wish::Ports) => self.leave(),
                None => {}
            }
            return;
        }
        let failed = desk.failed.clone().map(|why| (Tone::Warn, why));
        let said = failed.or_else(|| around.said.filter(|_| !self.role.is_empty()).map(|status| (status.tone, status.text)));
        let session = desk.commands.focused();
        let across = Across::of(ui.ctx());
        let offer = Offer {
            list: &desk.list,
            keeper: &desk.keeper,
            role: &self.role,
            said,
            is_shown: &|role, port| across.with(|open: &mut Open| open.has(session, role, port)),
        };
        if let Some(pick) = desk.picker.ui(ui, &offer, self.is_chosen) {
            self.pick(ui.ctx(), pick);
        }
    }
}

impl Desk {
    fn new(ctx: &Window, api: Api, commands: Commands) -> Self {
        Self {
            list: PortList::new(api.clone()),
            keeper: Keeper::new(ctx, api.clone(), commands.clone()),
            api,
            commands,
            picker: Picker::default(),
            connecting: Connecting::default(),
            live: None,
            opens_only: false,
            failed: None,
            next: None,
        }
    }

    /// Whether another tile has the port `port` of the device of `role` open; the app is asked to bring it to the front.
    fn is_elsewhere(&self, ctx: &Window, role: &str, port: &str) -> bool {
        let (session, across) = (self.commands.focused(), Across::of(ctx));
        let is_open = across.with(|open: &mut Open| open.has(session, role, port));
        if is_open {
            across.hand(session, TerminalAsk { role: role.to_owned(), port: port.to_owned() });
        }
        is_open
    }

    /// The only port of the device of `role`, once, where the person chose the device to open it.
    fn only_port(&mut self, ctx: &Window, role: &str) -> Option<String> {
        if !self.opens_only {
            return None;
        }
        let Ports::Known(ports) = &self.list.device(role)?.ports else {
            return None;
        };
        let ports = ports.clone();
        // with several the person chooses
        self.opens_only = false;
        let only = <[String; 1]>::try_from(ports).ok().map(|[port]| port);
        only.filter(|port| !self.is_elsewhere(ctx, role, port))
    }
}

#[typetag::serde]
impl Widget for TerminalWidget {
    fn init(&mut self, cx: &Context) {
        self.home = Home::of(cx);
        let (Some(ctx), Some(api), Some(commands)) = (self.home.ctx(), sw_panels::api(cx, &self.home), sw_panels::commands(cx)) else {
            return;
        };
        let mut desk = Desk::new(&ctx, api, commands);
        if sw_terminal_ask::was_asked(&ctx, &self.role, &self.port) {
            self.is_chosen = true;
            if !self.role.is_empty() {
                desk.opens_only = self.port.is_empty();
                desk.connecting.want();
            }
        }
        self.desk = Some(desk);
    }

    fn moved(&mut self, ctx: &Window) {
        self.home.moved(ctx);
        if let Some(live) = self.desk.as_mut().and_then(|desk| desk.live.as_mut()) {
            live.moved();
        }
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        match (self.port.is_empty(), self.name.is_empty()) {
            (true, _) => TITLE.into(),
            (false, true) => format!("{} {}", self.role, self.port).into(),
            (false, false) => self.name.as_str().into(),
        }
    }

    /// Also runs while the tab is hidden: the port goes on sending, and a full queue would drop what it sent.
    fn logic(&mut self, _cx: &Context) {
        if let Some(ctx) = self.home.ctx() {
            self.work(&ctx);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        if self.desk.is_none() {
            ve_theme::props::notice(ui, Tone::Crit, "This terminal has no session to work in.");
            return;
        }
        // brought to the front by a control that asked for it
        if sw_terminal_ask::was_asked(ui.ctx(), &self.role, &self.port)
            && let Some(desk) = &mut self.desk
        {
            self.is_chosen = true;
            if !self.role.is_empty() {
                desk.connecting.want();
            }
            match &mut desk.live {
                Some(live) => live.take_keys(),
                None => desk.picker.begin(),
            }
        }
        self.draw(ui);
    }

    fn replacement(&mut self) -> Option<Box<dyn Widget>> {
        let desk = self.desk.as_mut()?;
        // the choice is written first: it goes with the tile otherwise
        if desk.keeper.is_saving() { None } else { desk.next.take() }
    }

    fn frame_spec(&self) -> FrameSpec {
        let line = self.desk.as_ref().and_then(|desk| desk.live.as_ref()).and_then(Live::line);
        FrameSpec {
            about: "A terminal: a shell of this PC, or any serial port of the PC or of a connected device. The line \
                    settings that worked are kept for each port on this PC."
                .to_owned(),
            stats: line.into_iter().map(|line| ("line".to_owned(), line)).collect(),
            ..FrameSpec::default()
        }
    }
}
