//! The registers of the picked chip, where it has a register map (I2C-3): the editor of `sw_regmap_ui`, its reads and
//! writes sent as transactions through the bus's queue. A chip without a map shows the grid instead.

use crate::bus::{Ticket, TileBus};
use crate::chart::Chart;
use crate::line::reply_text;
use crate::state::BusState;
use egui::Ui;
use std::sync::Arc;
use sw_api::sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
use sw_i2c::control::{BusAnswer, BusRequest};
use sw_i2c::{ChipAddress, Reply};
use sw_regmap::ChipMap;
use sw_regmap_ui::{Reach, RegisterEditor, RegisterRequest, read_all_off};
use ve_theme::props::notice;
use ve_theme::{Tone, UiExt as _};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// What the tile keeps between frames for it.
#[derive(Default)]
pub(crate) struct Registers {
    open: Option<Open>,
}

/// The registers of one chip.
struct Open {
    address: ChipAddress,
    editor: RegisterEditor,
    /// The request on its way: its ticket at the bus, and the editor's.
    sent: Option<(Ticket, u64)>,
}

impl Registers {
    /// Takes the answers of this frame and draws the registers; where the list stands beside the register picked, both
    /// get at most `height` points. `chart` draws how often that register is read. Nothing for a chip without a map.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus, chart: &mut Chart, height: f32) {
        let Some((address, id)) = mapped(bus) else {
            return self.close(bus);
        };
        let map = match bus.map(&id) {
            Some(Ok(map)) => map,
            Some(Err(why)) => {
                self.close(bus);
                notice(ui, Tone::Crit, format!("The register map {id} cannot be read: {why}. Choose another with Map."));
                return;
            }
            None => {
                self.close(bus);
                ui.muted_label("Reading the register map.");
                return;
            }
        };
        if !self.open.as_ref().is_some_and(|open| open.is_of(address, &map)) {
            self.close(bus);
        }
        let open = self.open.get_or_insert_with(|| {
            // Read all stands above, in the row of the chip, from the next frame on
            ui.ctx().request_repaint();
            Open { address, editor: RegisterEditor::new(map), sent: None }
        });
        open.follow(bus);
        ui.push_id(("sw_i2c_ui.registers", address), |ui| {
            if ui.available_width() >= RegisterEditor::WIDE_MIN {
                ui.set_max_height(height);
            }
            open.editor.body_with(ui, &mut |ui, register| chart.again(ui, bus, register));
        });
        open.send(bus);
        if open.sent.is_some() {
            // the answer comes in the frame after it, and the next request goes out with it
            ui.ctx().request_repaint();
        }
    }

    /// Read all, for the row of the picked chip; nothing for a chip without a map. It is off while the map is read, so
    /// that it takes its place at once and a click on the button beside it does not go astray.
    pub(crate) fn read_all_button(&mut self, ui: &mut Ui, bus: &TileBus) {
        let Some((address, _)) = mapped(bus) else { return };
        match self.open.as_mut().filter(|open| open.address == address) {
            Some(open) => open.editor.read_all_button(ui),
            None => read_all_off(ui, "The register map of this chip is not read"),
        }
    }

    /// Forgets the chip that showed. A request of it that was not sent yet is taken back.
    fn close(&mut self, bus: &mut TileBus) {
        if let Some((ticket, _)) = self.open.take().and_then(|open| open.sent) {
            bus.take_back(ticket);
        }
    }
}

/// The picked chip and the id of its map; `None` without one of them.
fn mapped(bus: &TileBus) -> Option<(ChipAddress, String)> {
    let address = bus.picked()?;
    Some((address, bus.file()?.chip(address)?.map.clone()?))
}

impl Open {
    fn is_of(&self, address: ChipAddress, map: &Arc<ChipMap>) -> bool {
        self.address == address && **self.editor.map() == **map
    }

    /// Hands the editor the answer that came, and says whether the chip can be asked.
    fn follow(&mut self, bus: &TileBus) {
        if let Some((ticket, of)) = self.sent
            && let Some(answered) = bus.answer(ticket)
        {
            self.sent = None;
            self.editor.answered(
                of,
                match &answered.answer {
                    Ok(BusAnswer::Reply(Reply::Done(data))) => Ok(data.clone()),
                    Ok(BusAnswer::Reply(refused)) => Err(reply_text(refused)),
                    Ok(other) => Err(format!("the bus gave another answer: {other:?}")),
                    Err(refusal) => Err(refusal.text.clone()),
                },
            );
        }
        let state = bus.state();
        self.editor.set_reach(match state.why_not() {
            None => Reach::Ready,
            Some(why) if matches!(state, BusState::Away { .. }) => Reach::Gone(why),
            Some(why) => Reach::NotNow(why),
        });
    }

    /// Asks the bus for what the editor wants next.
    fn send(&mut self, bus: &mut TileBus) {
        if self.sent.is_some() {
            return;
        }
        let Some(request) = self.editor.take_request() else { return };
        let asked =
            transaction(self.address, &request).and_then(|transaction| bus.ask(BusRequest::Send(transaction)).map_err(|e| e.to_string()));
        match asked {
            Ok(ticket) => self.sent = Some((ticket, request.ticket)),
            Err(why) => self.editor.answered(request.ticket, Err(why)),
        }
    }
}

/// `request` as a transaction with the chip at `address`.
fn transaction(address: ChipAddress, request: &RegisterRequest) -> Result<I2cTransactionOwned, String> {
    let bytes = request.write.clone();
    let kind = match request.read {
        None => I2cTransactionKindOwned::Write { data: MaxLen::new(bytes).map_err(|e| format!("bytes: {e}"))? },
        Some(wide) => {
            let len = u16::try_from(wide).map_err(|e| format!("length: {e}"))?;
            let write = MaxLen::new(bytes).map_err(|e| format!("bytes: {e}"))?;
            I2cTransactionKindOwned::WriteRead { write, len: Bytes::new(len) }
        }
    };
    Ok(I2cTransactionOwned { name: MaxLen::default(), addr: address.on_bus(), kind })
}
