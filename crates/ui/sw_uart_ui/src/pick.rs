//! The first screen of a terminal: one list of everything it can open. A click opens a row; the arrows move over the
//! rows and Enter opens the one marked.

use crate::keeper::Keeper;
use crate::ports::{PortDevice, PortList, Ports};
use egui::{Atom, Button, Response, RichText, Role, ScrollArea, Ui, WidgetInfo};
use sw_api::sw_devices_api::DeviceState;
use sw_uart::kept::SHELL;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// The height of a row, in points.
const ROW_PX: f32 = 28.0;

/// What the person chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// A shell on this PC.
    Shell,
    /// The port at `port` of the device of `role`.
    Port { role: String, port: String },
    /// The device of this role, whose ports are known once it is connected.
    Device(String),
    /// The list of everything, from the ports of one device.
    All,
}

/// A row of the list.
struct Row {
    pick: Option<Pick>,
    /// What this PC keeps it by; empty for a device whose ports are not known.
    kept_as: String,
    title: String,
    detail: String,
    /// What a click does.
    help: String,
    off: Option<String>,
}

/// What the list is drawn from.
pub(crate) struct Offer<'a> {
    pub(crate) list: &'a PortList,
    pub(crate) keeper: &'a Keeper,
    /// The role of the one device whose ports are listed; empty for everything.
    pub(crate) role: &'a str,
    /// What is under way or went wrong with the device chosen.
    pub(crate) said: Option<(Tone, String)>,
    /// Whether another tile has this port open.
    pub(crate) is_shown: &'a dyn Fn(&str, &str) -> bool,
}

/// The first screen.
#[derive(Default)]
pub(crate) struct Picker {
    /// The keyboard is on the list: it was given to the row marked first.
    has_begun: bool,
}

impl Picker {
    /// Draws the list; what the person chose. The keyboard goes to the row marked, once, where `takes_keys`.
    pub(crate) fn ui(&mut self, ui: &mut Ui, offer: &Offer<'_>, takes_keys: bool) -> Option<Pick> {
        let rows = rows(offer);
        let marked = marked(&rows, offer.keeper.last().as_deref());
        let is_ready = offer.list.is_read() && offer.keeper.is_loaded();
        let mut picked = above(ui, offer);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (at, row) in rows.iter().enumerate() {
                let response = row_ui(ui, row, is_ready && marked == Some(at));
                if takes_keys && is_ready && marked == Some(at) && !self.has_begun {
                    self.has_begun = true;
                    response.request_focus();
                }
                if response.clicked() {
                    picked.clone_from(&row.pick);
                }
            }
            below(ui, offer, rows.iter().any(|row| row.kept_as != SHELL));
        });
        picked
    }

    /// The list is drawn anew: the keyboard goes to it again.
    pub(crate) fn begin(&mut self) {
        self.has_begun = false;
    }
}

/// The line over the rows: what they are, and the way back from the ports of one device.
fn above(ui: &mut Ui, offer: &Offer<'_>) -> Option<Pick> {
    let mut picked = None;
    ui.horizontal(|ui| {
        if offer.role.is_empty() {
            ui.muted_label("Open a terminal on");
            return;
        }
        let name = offer.list.device(offer.role).map_or(offer.role, |device| device.name.as_str());
        ui.muted_label(format!("The serial ports of {name}"));
        if ui.add(ActionButton::new("All ports", "Lists everything a terminal can open")).clicked() {
            picked = Some(Pick::All);
        }
    });
    if let Some((tone, text)) = &offer.said {
        ve_theme::props::notice(ui, *tone, text.as_str());
    }
    picked
}

/// What is said under the rows; `has_ports` where one of them is more than the shell.
fn below(ui: &mut Ui, offer: &Offer<'_>, has_ports: bool) {
    if let Some(why) = offer.list.trouble() {
        ve_theme::props::notice(ui, Tone::Warn, format!("The serial ports were not read: {why}"));
    } else if !offer.list.is_read() {
        ui.muted_label("Looking for serial ports…");
    } else if !has_ports {
        let text = if offer.role.is_empty() {
            "No serial port is there. Plug in an adapter or a device with a UART, and it is listed here"
        } else {
            "This device has no serial port"
        };
        ui.muted_label(text);
    }
}

/// The row to mark: the one opened last, else the only port, else the first that opens.
fn marked(rows: &[Row], last: Option<&str>) -> Option<usize> {
    let opens = |row: &Row| row.pick.is_some() && row.off.is_none();
    let at = |wanted: &dyn Fn(&Row) -> bool| rows.iter().position(|row| opens(row) && wanted(row));
    if let Some(last) = last
        && let Some(found) = at(&|row| row.kept_as == last)
    {
        return Some(found);
    }
    let is_port = |row: &Row| matches!(row.pick, Some(Pick::Port { .. }));
    let ports = rows.iter().filter(|row| is_port(row)).count();
    let only = (ports == 1).then(|| at(&is_port)).flatten();
    only.or_else(|| at(&|_| true))
}

/// Everything `offer` lists, the shell first.
fn rows(offer: &Offer<'_>) -> Vec<Row> {
    let mut rows = Vec::new();
    if offer.role.is_empty() {
        rows.push(Row {
            pick: Some(Pick::Shell),
            kept_as: SHELL.to_owned(),
            title: "Shell on this PC".to_owned(),
            detail: "in the folder of the project".to_owned(),
            help: "Starts your shell in this tile".to_owned(),
            off: sw_terminal_ask::has_shell().err().map(str::to_owned),
        });
    }
    let is_listed =
        |device: &&PortDevice| device.state != DeviceState::Gone && (offer.role.is_empty() || device.role.as_deref() == Some(offer.role));
    for device in offer.list.devices().iter().filter(is_listed) {
        device_rows(&mut rows, device, offer.is_shown);
    }
    rows
}

/// Adds the ports of `device`, or the one row that connects it.
fn device_rows(rows: &mut Vec<Row>, device: &PortDevice, is_shown: &dyn Fn(&str, &str) -> bool) {
    let role = device.role.as_deref().unwrap_or_default();
    let no_role = "This device has no role yet, and a terminal goes to a role: type one in the Devices panel";
    let off = device.role.is_none().then(|| no_role.to_owned());
    let detail = |port: &str| [role, port].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
    match &device.ports {
        Ports::Known(paths) => rows.extend(paths.iter().map(|path| {
            let is_shown = is_shown(role, path);
            Row {
                pick: Some(Pick::Port { role: role.to_owned(), port: path.clone() }),
                kept_as: device.kept_as(path),
                title: device.title(path),
                detail: detail(if is_shown { "open in another tile" } else { &device.place }),
                help: if is_shown {
                    "Brings the tile that has this port open to the front".to_owned()
                } else {
                    "Opens this port in this tile, with the line settings that worked last".to_owned()
                },
                off: off.clone(),
            }
        })),
        Ports::Unopened => rows.push(Row {
            pick: Some(Pick::Device(role.to_owned())),
            kept_as: String::new(),
            title: format!("{} {}", device.name, device.place).trim_end().to_owned(),
            detail: detail("connects to list its ports"),
            help: "Connects this device and opens its serial port; with several, lists them".to_owned(),
            off: off
                .or_else(|| (device.state == DeviceState::Busy).then(|| "Another program has this device open: close it there".to_owned())),
        }),
        Ports::Failed(why) => rows.push(Row {
            pick: None,
            kept_as: String::new(),
            title: format!("{} {}", device.name, device.place).trim_end().to_owned(),
            detail: detail("its ports were not read"),
            help: String::new(),
            off: Some(format!("Its serial ports were not read: {why}")),
        }),
    }
}

/// Draws `row`, marked where `is_marked` and no other row has the keyboard.
fn row_ui(ui: &mut Ui, row: &Row, is_marked: bool) -> Response {
    let muted = ui.tokens().colors.text_muted;
    let detail = RichText::new(row.detail.as_str()).color(muted);
    let button = Button::selectable(is_marked, (row.title.as_str(), Atom::grow(), detail)).truncate();
    let size = egui::vec2(ui.available_width(), ROW_PX);
    let response = ui.add_enabled(row.off.is_none(), button.min_size(size));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, row.off.is_none(), row.title.as_str()));
    Tip::new(row.title.as_str())
        .text(row.help.as_str())
        .key("Enter")
        .off_because(row.off.as_deref())
        .show(response)
}

#[cfg(test)]
mod tests {
    use super::{Pick, Row, marked};

    fn row(pick: Pick, kept_as: &str) -> Row {
        Row {
            pick: Some(pick),
            kept_as: kept_as.to_owned(),
            title: String::new(),
            detail: String::new(),
            help: String::new(),
            off: None,
        }
    }

    fn port(kept_as: &str) -> Row {
        row(Pick::Port { role: "a".to_owned(), port: "uart".to_owned() }, kept_as)
    }

    #[test]
    fn the_only_port_is_marked_until_something_else_was_chosen() {
        let mut rows = vec![row(Pick::Shell, "shell"), port("a/1/uart")];
        assert_eq!(marked(&rows, None), Some(1));
        assert_eq!(marked(&rows, Some("shell")), Some(0), "the last choice goes first");
        assert_eq!(marked(&rows, Some("gone/2/uart")), Some(1), "one that is not there says nothing");
        rows.push(port("b/2/uart"));
        assert_eq!(marked(&rows, None), Some(0), "of several ports none is meant");
        assert_eq!(marked(&rows, Some("b/2/uart")), Some(2));
        rows[0].off = Some("a browser".to_owned());
        assert_eq!(marked(&rows, None), Some(1), "one that does not open is not marked");
        assert_eq!(marked(&[], None), None);
    }
}
