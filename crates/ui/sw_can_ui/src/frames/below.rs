//! The lines below an open row: the data past the first bytes, and the signals a DBC file finds in the frame (CAN-6).

use super::columns::{Grid, LINE_BYTES, bytes, changes, mono};
use super::hex;
use egui::Ui;
use sw_can::table::Row;
use sw_dbc::{Database, Message, Signal};
use ve_theme::{Tip, Tokens};
use ww_can_bus::{CanId, FrameOwned};

/// Why a row has no fold to open.
pub(super) const NOTHING: &str = "The row shows all of its data, and no DBC file describes this identifier";

/// Width of a signal's name, its value with the unit and its label, in characters.
const NAME: f32 = 28.0;
const VALUE: f32 = 24.0;
const LABEL: f32 = 24.0;
/// Digits after the point of a value: a factor of 0.1 leaves no tail of rounding.
const PLACES: usize = 9;

/// The message that `names` describes for the identifier `id`.
pub(super) fn message(names: Option<&Database>, id: CanId) -> Option<&Message> {
    names?.messages.get(&id)
}

/// The name of that message; empty for none.
pub(super) fn name(names: Option<&Database>, id: CanId) -> &str {
    message(names, id).map_or("", |message| message.name.as_str())
}

/// What stands below the row of a frame.
pub(super) struct Below<'a> {
    frame: &'a FrameOwned,
    /// The signals the frame carries; `None` when no file describes it.
    signals: Option<Vec<&'a Signal>>,
}

impl<'a> Below<'a> {
    pub(super) fn new(frame: &'a FrameOwned, names: Option<&'a Database>) -> Self {
        let signals = message(names, frame.id).map(|message| message.picked(&frame.data).collect());
        Self { frame, signals }
    }

    /// How many lines of data there are below the row's own.
    fn data_lines(&self) -> usize {
        self.frame.data.len().div_ceil(LINE_BYTES).saturating_sub(1)
    }

    /// How many lines there are; none for a row that has nothing to open.
    pub(super) fn lines(&self) -> usize {
        // a message without signals has a line that says so
        self.data_lines() + self.signals.as_ref().map_or(0, |signals| signals.len().max(1))
    }

    /// Draws the line `at` as the line `nth` of the list. The data stands under the column `data`; `row` tells which bytes
    /// changed.
    pub(super) fn ui(&self, ui: &mut Ui, (grid, data): (&Grid, usize), (nth, at): (usize, usize), row: Option<&Row>) {
        let signal = at.checked_sub(self.data_lines());
        let Some(signal) = signal else {
            self.bytes(ui, (grid, data), nth, (at + 1) * LINE_BYTES, row);
            return;
        };
        match self.signals.as_ref().and_then(|signals| signals.get(signal)) {
            Some(signal) => Told::new(signal, &self.frame.data).ui(ui, grid, nth),
            None => {
                let text = "The DBC file names no signals in this frame.";
                let line = grid.line(ui, nth, text);
                grid.stretch(ui, line, (grid.start(0), f32::INFINITY), text);
            }
        }
    }

    /// Draws the bytes from `from` on, with their place before them.
    fn bytes(&self, ui: &mut Ui, (grid, column): (&Grid, usize), nth: usize, from: usize, row: Option<&Row>) {
        let data = &self.frame.data;
        let last = data.len().min(from + LINE_BYTES);
        let place = format!("bytes {from} to {}", last.saturating_sub(1));
        let line = grid.line(ui, nth, &format!("{place}: {}", hex(data.get(from..last).unwrap_or_default())));
        let shown = grid.stretch(ui, line, (grid.start(0), grid.start(column) - grid.start(0)), mono(place));
        Tip::new("Place").text("The places of these bytes in the frame; the first byte is 0").show(shown);
        let job = bytes(ui, data, from, row);
        let shown = grid.cell(ui, line, column, job);
        let about = row.map_or_else(|| "More bytes of the frame, in hex.".to_owned(), |row| changes(row, from));
        Tip::new("Data").text(about).show(shown);
    }
}

/// A signal as its line tells it.
struct Told<'a> {
    signal: &'a Signal,
    /// The value with its unit, or that it is missing.
    value: String,
    /// Whether the frame ends before the signal.
    is_missing: bool,
    label: &'a str,
    is_outside: bool,
}

impl<'a> Told<'a> {
    fn new(signal: &'a Signal, data: &[u8]) -> Self {
        let Some(raw) = signal.raw(data) else {
            return Self {
                signal,
                value: "missing".to_owned(),
                is_missing: true,
                label: "",
                is_outside: false,
            };
        };
        let value = signal.value(raw);
        Self {
            signal,
            value: format!("{} {}", number(value), signal.unit_text()).trim_end().to_owned(),
            is_missing: false,
            label: signal.label(raw).unwrap_or_default(),
            is_outside: signal.is_outside(value),
        }
    }

    /// The whole line, for a screen reader.
    fn text(&self) -> String {
        let label = if self.label.is_empty() {
            String::new()
        } else {
            format!(", {}", self.label)
        };
        let outside = if self.is_outside { ", outside" } else { "" };
        format!("{} {}{label}{outside}", self.signal.name, self.value)
    }

    fn ui(&self, ui: &mut Ui, grid: &Grid, nth: usize) {
        let warn = Tokens::of_ui(ui).colors.warn;
        let line = grid.line(ui, nth, &self.text());
        let start = grid.start(0);
        let name = grid.stretch(ui, line, (start, NAME), mono(&self.signal.name));
        let about = if self.signal.comment.is_empty() {
            "A signal of the message, by its name in the DBC file"
        } else {
            self.signal.comment.as_str()
        };
        Tip::new(self.signal.name.as_str()).text(about).show(name);
        let value = mono(&self.value);
        let value = if self.is_missing { value.color(warn) } else { value };
        let value = grid.stretch(ui, line, (start + NAME, VALUE), value);
        let about = if self.is_missing {
            "The frame ends before this signal does"
        } else {
            "The value in the unit the DBC file gives it"
        };
        Tip::new("Value").text(about).show(value);
        if !self.label.is_empty() {
            let label = grid.stretch(ui, line, (start + NAME + VALUE, LABEL), mono(self.label));
            Tip::new("Label").text("The name the DBC file gives this value").show(label);
        }
        if let Some(limits) = self.signal.limits.filter(|_| self.is_outside) {
            let place = (start + NAME + VALUE + LABEL, f32::INFINITY);
            let outside = grid.stretch(ui, line, place, mono("outside").color(warn));
            let about = format!("The DBC file limits the value to {} to {}", number(limits.min), number(limits.max));
            Tip::new("Outside").text(about).show(outside);
        }
    }
}

/// `value` without a tail of rounding: `0.3`, not `0.30000000000000004`. A very small one is written with its power of ten.
fn number(value: f64) -> String {
    if value != 0.0 && value.abs() < 1e-6 {
        return format!("{value:e}");
    }
    let text = format!("{value:.PLACES$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &[u8] = b"BO_ 256 Engine: 8 Ecu\n SG_ Speed : 0|16@1+ (0.1,0) [0|100] \"rpm\" Dash\n SG_ State : 16|8@1+ (1,0) [0|0] \"\" Dash\n\nVAL_ 256 State 2 \"Running\" ;\n";

    fn frame(id: u16, data: &[u8]) -> FrameOwned {
        sw_can::data_frame(CanId::standard(id).expect("11 bits"), data).expect("a frame")
    }

    #[test]
    fn a_number_has_no_tail_of_rounding() {
        let texts = [0.1 * 3.0, 2500.0, -0.5, 0.0, 2.5e-7, f64::NAN].map(number);
        assert_eq!(texts, ["0.3", "2500", "-0.5", "0", "2.5e-7", "NaN"]);
    }

    #[test]
    fn a_signal_tells_its_value_its_label_and_whether_it_is_outside() {
        let names = sw_dbc::parse(FILE);
        let frame = frame(256, &[0xE9, 0x03, 2]);
        let below = Below::new(&frame, Some(&names));
        let signals = below.signals.as_ref().expect("the file describes it");
        let texts: Vec<_> = signals.iter().map(|signal| Told::new(signal, &frame.data).text()).collect();
        assert_eq!(texts.first().map(String::as_str), Some("Speed 100.1 rpm, outside"));
        assert!(texts.get(1).is_some_and(|text| text.starts_with("State 2, Running")), "{texts:?}");
        let short = Told::new(signals.get(1).expect("two signals"), &[1, 2]);
        assert_eq!((short.is_missing, short.text().as_str()), (true, "State missing"));
    }

    #[test]
    fn the_lines_below_are_the_other_bytes_and_the_signals() {
        let names = sw_dbc::parse(FILE);
        let lines = |frame: &FrameOwned, names| Below::new(frame, names).lines();
        assert_eq!(lines(&frame(256, &[0; 8]), None), 0, "nothing to open");
        assert_eq!(lines(&frame(256, &[0; 8]), Some(&names)), 2);
        assert_eq!(lines(&frame(1, &[0; 8]), Some(&names)), 0);
        assert_eq!(lines(&frame(1, &[0; 20]), Some(&names)), 2);
        assert_eq!(lines(&frame(256, &[0; 64]), Some(&names)), 9);
    }
}
