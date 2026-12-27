//! The line that sends one transaction without a row (I2C-4): the chip's address, what to do, the bytes and the length,
//! with the transaction in words below it. More than the bus can do is refused before anything is sent.

use crate::bus::{Ticket, TileBus};
use crate::draft::{self, Draft, Kind, Limits};
use crate::named;
use egui::{Align, Button, Layout, TextEdit, Ui, WidgetType, vec2};
use sw_api::sw_library_api::I2cTransactionOwned;
use sw_i2c::control::{BusAnswer, BusRequest};
use sw_i2c::text::bytes_text;
use sw_i2c::{ChipAddress, Reply};
use sw_regmap_ui::control_row;
use ve_theme::props::Segmented;
use ve_theme::{Tip, UiExt as _};

/// Width of the address field, in points.
const ADDRESS_WIDTH: f32 = 56.0;
/// Width of the bytes field, in points.
const BYTES_WIDTH: f32 = 104.0;
/// Width of the length field, in points.
const LEN_WIDTH: f32 = 40.0;

/// What the last send of the line came to.
#[derive(Debug)]
enum Came {
    Waiting(Ticket),
    Replied(Reply),
    /// It did not get to the chip, for this reason.
    Failed(String),
}

/// What the tile keeps between frames for it.
#[derive(Debug, Default)]
pub(crate) struct OneLine {
    draft: Draft,
    /// The picked chip whose address was taken last.
    followed: Option<ChipAddress>,
    /// The question for the bus's limits was put; once is enough, a bus without the call has the limits of any.
    is_asked: bool,
    came: Option<Came>,
}

impl OneLine {
    /// Takes the answers of this frame and draws it.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus) {
        self.follow(bus);
        control_row(ui, |ui| self.chip_and_kind(ui));
        control_row(ui, |ui| {
            self.bytes_and_length(ui, bus);
            let why = self.why_not(bus);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let send = ui.add_enabled(why.is_none(), Button::new("Send"));
                let about = "Sends it now, without saving it. It also stands on the timeline.";
                if Tip::new("Send").text(about).off_because(why).show(send).clicked() {
                    self.send(bus);
                }
            });
        });
        self.answer(ui);
        let words = match self.transaction(bus) {
            Ok(transaction) => draft::steps(&transaction),
            Err(why) => format!("Nothing to send yet: {why}"),
        };
        let about = "What goes over the bus, step by step";
        Tip::new("In words").text(about).show(ui.muted_label(words));
    }

    /// The transaction the line holds, without a name, or why it holds none that the bus does.
    pub(crate) fn transaction(&self, bus: &TileBus) -> Result<I2cTransactionOwned, String> {
        self.draft.transaction(&Limits::of(bus.capabilities()))
    }

    /// Puts `transaction` into the line; nothing is sent.
    pub(crate) fn put(&mut self, transaction: &I2cTransactionOwned) {
        self.draft = Draft::of(transaction);
        if !matches!(self.came, Some(Came::Waiting(_))) {
            self.came = None;
        }
    }

    /// Why no transaction can be sent now, whatever the line holds; `None` when one can.
    pub(crate) fn busy(&self, bus: &TileBus) -> Option<String> {
        let is_waiting = matches!(self.came, Some(Came::Waiting(_)));
        let waits = || is_waiting.then(|| "The last transaction is not answered yet".to_owned());
        bus.state().why_not().or_else(waits)
    }

    /// Sends what the line holds, unless it holds nothing the bus does.
    pub(crate) fn send(&mut self, bus: &mut TileBus) {
        let asked = self
            .transaction(bus)
            .and_then(|transaction| bus.ask(BusRequest::Send(transaction)).map_err(|e| e.to_string()));
        self.came = Some(asked.map_or_else(Came::Failed, Came::Waiting));
    }

    fn why_not(&self, bus: &TileBus) -> Option<String> {
        self.busy(bus).or_else(|| self.transaction(bus).err())
    }

    /// Follows the picked chip, the bus's limits and the answer to the last send.
    fn follow(&mut self, bus: &mut TileBus) {
        if bus.picked() != self.followed {
            self.followed = bus.picked();
            if let Some(address) = self.followed {
                self.draft.address = address.text();
            }
        }
        if !self.is_asked && bus.capabilities().is_none() && bus.state().is_on() {
            self.is_asked = bus.ask(BusRequest::Capabilities).is_ok();
        }
        if let Some(Came::Waiting(ticket)) = &self.came
            && let Some(answered) = bus.answer(*ticket)
        {
            self.came = Some(match &answered.answer {
                Ok(BusAnswer::Reply(reply)) => Came::Replied(reply.clone()),
                Ok(other) => Came::Failed(format!("the bus gave another answer: {other:?}")),
                Err(refusal) => Came::Failed(refusal.text.clone()),
            });
        }
    }

    fn chip_and_kind(&mut self, ui: &mut Ui) {
        let about = "The chip to talk to: two hex digits for 7 bits, three for 10. 0x00 to 0x07 and 0x78 to 0x7F are reserved, and few chips use them. It follows the chip you pick.";
        field(ui, &mut self.draft.address, ("Address", "0x68", about), ADDRESS_WIDTH, None);
        Segmented::new(&mut self.draft.kind)
            .id_salt("i2c-line-kind")
            .item(Kind::Register, "register", "Writes the register's address, then reads from it")
            .item(Kind::Read, "read", "Reads without naming a register")
            .item(Kind::Write, "write", "Writes the bytes, the register's address first")
            .show(ui);
    }

    fn bytes_and_length(&mut self, ui: &mut Ui, bus: &TileBus) {
        let kind = self.draft.kind;
        let why = (!kind.writes()).then_some("a plain read writes no bytes. Choose register or write.");
        let about = "The bytes written, in hex, for example 6b 01";
        field(ui, &mut self.draft.bytes, ("Bytes", "bytes, in hex", about), BYTES_WIDTH, why);
        let why = (!kind.reads()).then_some("a write reads nothing. Choose register or read.");
        let about = format!("How many bytes to read, 1 to {}", Limits::of(bus.capabilities()).read.get());
        field(ui, &mut self.draft.len, ("Length", "1", &about), LEN_WIDTH, why);
        ui.muted_label("bytes");
    }

    /// What the last send came to; nothing before the first.
    fn answer(&self, ui: &mut Ui) {
        let colors = ui.tokens().colors.clone();
        let (text, color, about) = match &self.came {
            None => return,
            Some(Came::Waiting(_)) => {
                Tip::new("Answer").text("Waiting for the chip's answer").show(ui.spinner());
                return;
            }
            Some(Came::Replied(reply)) => {
                let is_done = matches!(reply, Reply::Done(_));
                let about = if is_done {
                    "The bytes read, in hex; done for a write"
                } else {
                    "The chip or the bus refused it"
                };
                (reply_text(reply), if is_done { colors.good } else { colors.crit }, about)
            }
            Some(Came::Failed(why)) => (why.clone(), colors.crit, "It did not get to the chip"),
        };
        let label = ui.colored_label(color, &text);
        named::name(&label, WidgetType::Label, &format!("Answer: {text}"));
        Tip::new("Answer").text(about).show(label);
    }
}

/// The text field `name` of the line, off while `why` says why.
fn field(ui: &mut Ui, text: &mut String, (name, hint, about): (&str, &str, &str), width: f32, why: Option<&str>) {
    let edit = TextEdit::singleline(text).hint_text(hint).min_size(vec2(width, 0.0)).desired_width(width);
    let edit = ui.add_enabled(why.is_none(), edit);
    named::name(&edit, WidgetType::TextEdit, &format!("{name} of the transaction"));
    Tip::new(name).text(about).off_because(why).show(edit);
}

/// `reply` as a person reads it.
pub(crate) fn reply_text(reply: &Reply) -> String {
    match reply {
        Reply::Done(read) if read.is_empty() => "done".to_owned(),
        Reply::Done(read) => bytes_text(read),
        Reply::Nack { byte: Some(0), .. } => "NACK on the address".to_owned(),
        Reply::Nack { byte: Some(byte), .. } => format!("NACK on byte {byte}"),
        Reply::Nack { byte: None, .. } => "NACK".to_owned(),
        Reply::Failed(error) => error.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_reads_as_the_bytes_read_or_where_the_chip_refused() {
        assert_eq!(reply_text(&Reply::Done(vec![0x71, 0x02])), "71 02");
        assert_eq!(reply_text(&Reply::Done(Vec::new())), "done");
        assert_eq!(reply_text(&Reply::Nack { part: 0, byte: Some(0) }), "NACK on the address");
        assert_eq!(reply_text(&Reply::Nack { part: 0, byte: Some(2) }), "NACK on byte 2");
    }
}
