//! The frame of the tile: the shared bus and its pieces, each in a file of its own, drawn from the wires down.

use crate::bus::TileBus;
use crate::chart::Chart;
use crate::chips::Chips;
use crate::grid::Grid;
use crate::last::LastSent;
use crate::line::OneLine;
use crate::naming::Naming;
use crate::pick::Pick;
use crate::power::Power;
use crate::saved::SavedList;
use crate::wires::Wires;
use egui::Ui;
use sw_i2c::BadBus;
use sw_panels::{Api, PanelApi};

/// The tile of one bus of the device of one role.
pub struct BusTile {
    bus: TileBus,
    wires: Wires,
    power: Power,
    chips: Chips,
    pick: Pick,
    grid: Grid,
    naming: Naming,
    chart: Chart,
    line: OneLine,
    last: LastSent,
    saved: SavedList,
}

impl BusTile {
    /// The tile of the bus at the path `bus` of the device of `role`, over `api`; `pins_api` serves the pins.
    ///
    /// # Errors
    ///
    /// [BadBus] for a role or a path that names no bus.
    pub fn new(api: Api, pins_api: PanelApi, role: &str, bus: &str) -> Result<Self, BadBus> {
        Ok(Self {
            bus: TileBus::new(api, pins_api, role, bus)?,
            wires: Wires::default(),
            power: Power::default(),
            chips: Chips::default(),
            pick: Pick::default(),
            grid: Grid::default(),
            naming: Naming::default(),
            chart: Chart::default(),
            line: OneLine::default(),
            last: LastSent::default(),
            saved: SavedList::default(),
        })
    }

    /// The bus the pieces share.
    pub const fn bus(&self) -> &TileBus {
        &self.bus
    }

    /// The bus the pieces share, to ask it for something.
    pub const fn bus_mut(&mut self) -> &mut TileBus {
        &mut self.bus
    }

    /// A frame: takes what came, then draws each piece, which asks the bus for what the person clicked.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.bus.poll(ui.ctx());
        self.wires.ui(ui, &mut self.bus);
        self.power.ui(ui, &mut self.bus);
        self.chips.ui(ui, &mut self.bus);
        self.pick.ui(ui, &mut self.bus);
        self.grid.ui(ui, &mut self.bus);
        self.naming.ui(ui, &mut self.bus, &mut self.grid);
        self.chart.ui(ui, &mut self.bus);
        self.line.ui(ui, &mut self.bus);
        self.last.ui(ui, &mut self.bus, &mut self.line);
        self.saved.ui(ui, &mut self.bus, &mut self.line);
    }
}
