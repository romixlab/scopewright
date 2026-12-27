//! The commander's register view: the chip the person chooses and its address, the register editor, and its requests
//! as I2C transactions, so each stands on the bus's track as a row's does.

use crate::request::Bus;
use crate::rows::{Kind, bounded, reply_text};
use crate::table;
use egui::{TextEdit, Ui, WidgetType, vec2};
use std::sync::Arc;
use sw_api::sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
use sw_i2c::Reply;
use sw_i2c::text::parse_address;
use sw_regmap::ChipMap;
use sw_regmap_ui::{Reach, RegisterEditor, RegisterRequest, chip_choice};
use ve_theme::{Tip, UiExt as _};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// Width of the address field, in points.
const ADDR_WIDTH: f32 = 48.0;

/// The registers of one chip on the bus.
#[derive(Default)]
pub(crate) struct Registers {
    /// The editor of the chip the person chose; none before.
    editor: Option<RegisterEditor>,
    /// The chip's address as the person edits it.
    address: String,
}

impl Registers {
    /// Tells the editor whether the chip can be asked: the bus as `reached`, and an address that is one.
    pub(crate) fn follow(&mut self, reached: Option<&Result<Bus, String>>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        editor.set_reach(match (reached, parse_address(&self.address)) {
            (None, _) => Reach::NotNow("The bus is not reached yet".to_owned()),
            (Some(Err(why)), _) => Reach::Gone(format!("The bus cannot be reached: {why}")),
            (Some(Ok(Bus::Absent)), _) => Reach::Gone("No device is connected".to_owned()),
            (Some(Ok(Bus::Up(_))), Err(why)) => Reach::NotNow(format!("The address names no chip: {why}")),
            (Some(Ok(Bus::Up(_))), Ok(_)) => Reach::Ready,
        });
    }

    /// The choice of the chip and the field of its address; another address forgets what was read.
    pub(crate) fn bar(&mut self, ui: &mut Ui) {
        if let Some(map) = chip_choice(ui, self.editor.as_ref().map(|editor| &**editor.map())) {
            self.choose(RegisterEditor::new(Arc::new(ChipMap::from(map))));
        }
        Tip::new("Chip at").text("Which chip on this bus the registers belong to").show(ui.label("Chip at"));
        let edit = TextEdit::singleline(&mut self.address).min_size(vec2(ADDR_WIDTH, 0.0)).desired_width(ADDR_WIDTH);
        let edit = ui.add(edit);
        table::name(&edit, WidgetType::TextEdit, "Address of the chip");
        let about = "The chip's I2C address in hex: 0x08";
        if Tip::new("Address of the chip").text(about).show(edit).changed()
            && let Some(editor) = &mut self.editor
        {
            editor.forget();
        }
    }

    /// Shows the registers of another chip. Its factory address fills the field, unless the person typed one.
    fn choose(&mut self, editor: RegisterEditor) {
        let factory = |editor: &RegisterEditor| editor.address().map(|address| format!("0x{address:02x}"));
        let before = self.editor.as_ref().and_then(factory);
        if let Some(address) = factory(&editor)
            && (self.address.is_empty() || before.is_some_and(|before| before == self.address))
        {
            self.address = address;
        }
        self.editor = Some(editor);
    }

    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        match &mut self.editor {
            Some(editor) => editor.ui(ui),
            None => {
                ui.muted_label("No chip chosen: choose the chip whose registers to show.");
            }
        }
    }

    /// The next transaction the editor asks for, with its ticket.
    pub(crate) fn take(&mut self) -> Option<(u64, I2cTransactionOwned)> {
        let editor = self.editor.as_mut()?;
        let request = editor.take_request()?;
        match transaction(&self.address, &request) {
            Ok(transaction) => Some((request.ticket, transaction)),
            Err(why) => {
                editor.answered(request.ticket, Err(why));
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
        if let Some(editor) = &mut self.editor {
            editor.answered(ticket, answer);
        }
    }

    /// No request waits for an answer any more.
    pub(crate) fn lost(&mut self) {
        if let Some(editor) = &mut self.editor {
            editor.lost();
        }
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
