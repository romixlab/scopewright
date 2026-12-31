//! The way to a terminal from any panel (UART-5): a device's card, its tree and the command palette ask for the one of
//! a port, and the app brings that tile to the front, or opens it. A shell on this PC runs in another kind of tile, which
//! its crate offers here.

use egui::{Context, Id};
use sw_across::Across;
use sw_api::sw_api_types::{SessionId, WidgetSourceOwned};
use sw_panels::{bus_source, widget_kind};
use ve_widget::Widget;

/// The kind of the terminal tile: on a port, or on none, for the person to choose.
pub const TERMINAL: &str = "terminal";

/// The name the terminal tile is saved by.
pub const TERMINAL_WIDGET: &str = "TerminalWidget";

/// Whether the trait `name` of the API crate `krate` is a serial port, which a terminal opens on.
pub fn is_serial_port(krate: &str, name: &str) -> bool {
    krate == "ww_uart" && name == "Uart"
}

/// Why no control opens a terminal; `None` in an app with that tile.
pub fn why_no_terminal() -> Option<&'static str> {
    widget_kind(TERMINAL).is_none().then_some("This build has no terminal tile")
}

/// The terminal a person asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalAsk {
    /// The role of the device.
    pub role: String,
    /// The path of the port in the device's API, "uart\[0\]"; empty for a device with several, of which the person
    /// chooses one.
    pub port: String,
}

impl TerminalAsk {
    /// The terminal on none yet: its list of everything it can open.
    pub fn list() -> Self {
        Self { role: String::new(), port: String::new() }
    }

    /// Whether `tile` is the terminal asked for.
    pub fn is(&self, tile: &dyn Widget) -> bool {
        on_port(tile).is_some_and(|(role, port)| role == self.role && port == self.port)
    }

    /// The terminal asked for, new; `None` in an app without that tile.
    pub fn widget(&self) -> Option<Box<dyn Widget>> {
        let kind = widget_kind(TERMINAL)?;
        let source = bus_source(&self.role, &self.port).ok()?;
        Some((kind.spawn)(Some(&WidgetSourceOwned::Device(source))))
    }
}

/// The terminal the person asked for last, until its tile takes it up.
#[derive(Default)]
struct Wanted(Option<TerminalAsk>);

impl TerminalAsk {
    /// Tells the tile of this terminal, once it is there or in front, that the person asked for it: it takes the keyboard
    /// and connects the device. A layout or an agent that opens the tile tells it nothing.
    pub fn send(&self, ctx: &Context) {
        Across::of(ctx).with(|wanted: &mut Wanted| wanted.0 = Some(self.clone()));
    }
}

/// Whether the person asked for the terminal of the port `port` of the device of `role`, once ([TerminalAsk::send]).
pub fn was_asked(ctx: &Context, role: &str, port: &str) -> bool {
    let is_it = |ask: &mut TerminalAsk| ask.role == role && ask.port == port;
    Across::of(ctx).with(|wanted: &mut Wanted| wanted.0.take_if(is_it)).is_some()
}

/// The role and the port the terminal tile `tile` is on, both empty while the person has not chosen; `None` for another
/// widget.
pub fn on_port(tile: &dyn Widget) -> Option<(String, String)> {
    if tile.typetag_name() != TERMINAL_WIDGET {
        return None;
    }
    // the trait gives no way back to the type; what is saved of the tile names its port
    let kept = serde_json::to_value(tile).ok()?;
    let text = |name: &str| kept.get(name).and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
    Some((text("role"), text("port")))
}

/// Where what a control asked for waits for its tile, in egui's memory of the frame.
fn asked_id() -> Id {
    Id::unique("sw_terminal_ask::terminal")
}

/// Asks for a terminal, from a control that knows no session; its tile hands it on with [tell_terminal].
pub fn ask_for_terminal(ctx: &Context, ask: TerminalAsk) {
    ctx.data_mut(|data| data.insert_temp(asked_id(), Some(ask)));
}

/// Gives the app what [ask_for_terminal] asked in this frame, in the session that `session` names.
pub fn tell_terminal(ctx: &Context, session: impl FnOnce() -> Option<SessionId>) {
    let asked = ctx.data_mut(|data| data.remove_temp::<Option<TerminalAsk>>(asked_id()).flatten());
    if let Some((session, asked)) = asked.and_then(|asked| Some((session()?, asked))) {
        Across::of(ctx).hand(session, asked);
    }
}

/// The terminal asked for since the last call, in any window, in a session that `is_own`.
pub fn take_terminal(ctx: &Context, is_own: impl Fn(SessionId) -> bool) -> Option<TerminalAsk> {
    Across::of(ctx).take(ctx, is_own)
}

/// The tile that runs a shell on this PC.
pub struct ShellTile {
    /// A new one, whose shell starts once the tile is drawn, in whichever window; else why this app runs none.
    pub spawn: fn(&Context) -> Result<Box<dyn Widget>, String>,
}

inventory::collect!(ShellTile);

/// The tile of a new shell on this PC.
///
/// # Errors
///
/// Why this app runs none, in words.
pub fn new_shell(ctx: &Context) -> Result<Box<dyn Widget>, String> {
    let tile = inventory::iter::<ShellTile>.into_iter().next();
    let tile = tile.ok_or_else(|| "This build has no tile that runs a shell".to_owned())?;
    (tile.spawn)(ctx)
}

/// Whether the app has a tile that runs a shell on this PC, or why not.
///
/// # Errors
///
/// Why it has none, in words.
pub fn has_shell() -> Result<(), &'static str> {
    if cfg!(target_arch = "wasm32") {
        return Err("A browser starts no program: a shell runs in the installed app only");
    }
    inventory::iter::<ShellTile>
        .into_iter()
        .next()
        .map(drop)
        .ok_or("This build has no tile that runs a shell")
}

#[cfg(test)]
mod tests {
    use super::{TerminalAsk, ask_for_terminal, take_terminal, tell_terminal, was_asked};
    use sw_across::Across;
    use sw_api::sw_api_types::SessionId;

    #[test]
    fn a_control_reaches_the_window_of_its_session_once() {
        let (across, tile, app) = (Across::default(), egui::Context::default(), egui::Context::default());
        let _windows = [across.join(&tile), across.join(&app)];
        let (session, ask) = (SessionId(3), TerminalAsk { role: "pw0".to_owned(), port: "uart[0]".to_owned() });
        ask_for_terminal(&tile, ask.clone());
        tell_terminal(&tile, || Some(session));
        assert_eq!(take_terminal(&app, |id| id != session), None, "it waits for the window of its session");
        assert_eq!(take_terminal(&app, |id| id == session), Some(ask.clone()));
        assert_eq!(take_terminal(&app, |_| true), None);
        assert!(!was_asked(&tile, "pw0", "uart[0]"), "nobody told the tile");
        ask.send(&app);
        assert!(!was_asked(&tile, "pw0", ""), "another tile");
        assert!(was_asked(&tile, "pw0", "uart[0]"));
        assert!(!was_asked(&tile, "pw0", "uart[0]"), "once");
    }
}
