//! The commander's register view: the chip's address, the register editor, and its requests as I2C transactions, so
//! each stands on the bus's track as a row's does.

use crate::request::Bus;
use crate::rows::{Kind, bounded, reply_text};
use crate::table;
use egui::{TextEdit, Ui, WidgetType, vec2};
use sw_api::sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
use sw_i2c::Reply;
use sw_i2c::text::parse_address;
use sw_regmap_ui::{Reach, RegisterEditor, RegisterRequest};
use ve_theme::Tip;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// Width of the address field, in points.
const ADDR_WIDTH: f32 = 48.0;

/// The registers of one chip on the bus.
pub(crate) struct Registers {
    editor: RegisterEditor,
    /// The chip's address as the person edits it.
    address: String,
}

impl Registers {
    /// The registers of the chip at the address it leaves the factory with.
    pub(crate) fn new() -> Self {
        let editor = RegisterEditor::new();
        let address = format!("0x{:02x}", editor.address());
        Self { editor, address }
    }

    /// Tells the editor whether the chip can be asked: the bus as `reached`, and an address that is one.
    pub(crate) fn follow(&mut self, reached: Option<&Result<Bus, String>>) {
        self.editor.set_reach(match (reached, parse_address(&self.address)) {
            (None, _) => Reach::NotNow("The bus is not reached yet".to_owned()),
            (Some(Err(why)), _) => Reach::Gone(format!("The bus cannot be reached: {why}")),
            (Some(Ok(Bus::Absent)), _) => Reach::Gone("No device is connected".to_owned()),
            (Some(Ok(Bus::Up(_))), Err(why)) => Reach::NotNow(format!("The address names no chip: {why}")),
            (Some(Ok(Bus::Up(_))), Ok(_)) => Reach::Ready,
        });
    }

    /// The field of the chip's address; another address forgets what was read.
    pub(crate) fn bar(&mut self, ui: &mut Ui) {
        Tip::new("Chip at").text("Which chip on this bus the registers belong to").show(ui.label("Chip at"));
        let edit = TextEdit::singleline(&mut self.address).min_size(vec2(ADDR_WIDTH, 0.0)).desired_width(ADDR_WIDTH);
        let edit = ui.add(edit);
        table::name(&edit, WidgetType::TextEdit, "Address of the chip");
        let about = "The chip's I2C address in hex; a BQ76952 leaves the factory at 0x08";
        if Tip::new("Address of the chip").text(about).show(edit).changed() {
            self.editor.forget();
        }
    }

    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        self.editor.ui(ui);
    }

    /// The next transaction the editor asks for, with its ticket.
    pub(crate) fn take(&mut self) -> Option<(u64, I2cTransactionOwned)> {
        let request = self.editor.take_request()?;
        match transaction(&self.address, &request) {
            Ok(transaction) => Some((request.ticket, transaction)),
            Err(why) => {
                self.editor.answered(request.ticket, Err(why));
                None
            }
        }
    }

    /// Hands the editor what the request `ticket` came to.
    pub(crate) fn answered(&mut self, ticket: u64, result: Result<Reply, String>) {
        let answer = result.and_then(|reply| match reply {
            Reply::Done(data) => Ok(data),
            refused => Err(reply_text(&refused, Kind::WriteRead)),
        });
        self.editor.answered(ticket, answer);
    }

    /// No request waits for an answer any more.
    pub(crate) fn lost(&mut self) {
        self.editor.lost();
    }
}

/// `request` as a transaction with the chip at `address`.
fn transaction(address: &str, request: &RegisterRequest) -> Result<I2cTransactionOwned, String> {
    let addr = parse_address(address).map_err(|e| format!("address: {e}"))?;
    let write = request.write.clone();
    let kind = match request.read {
        None => I2cTransactionKindOwned::Write { data: bounded(write)? },
        Some(wide) => {
            let len = u16::try_from(wide).map_err(|e| format!("length: {e}"))?;
            I2cTransactionKindOwned::WriteRead { write: bounded(write)?, len: Bytes::new(len) }
        }
    };
    let name = MaxLen::new(String::new()).map_err(|e| format!("name: {e}"))?;
    Ok(I2cTransactionOwned { name, addr, kind })
}
