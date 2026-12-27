//! The frame of the tile: the shared bus and its pieces, each in a file of its own, drawn from the wires down.

use crate::bus::TileBus;
use crate::chart::Chart;
use crate::chips::Chips;
use crate::editor::Registers;
use crate::grid::Grid;
use crate::last::LastSent;
use crate::line::OneLine;
use crate::naming::Naming;
use crate::pick::Pick;
use crate::power::Power;
use crate::saved::SavedList;
use crate::wires::Wires;
use egui::{ScrollArea, Ui, vec2};
use sw_i2c::BadBus;
use sw_panels::{Api, PanelApi};

/// Under this width everything stands below each other, in points.
const NARROW: f32 = 700.0;
/// Width of the right column, in points.
const RIGHT_WIDTH: f32 = 348.0;
/// Room between the columns, in points.
const COLUMN_GAP: f32 = 20.0;
/// Least height of the registers of a chip with a map, in points.
const REGISTERS_HEIGHT_MIN: f32 = 420.0;
/// Most of the tile's height that the registers of a chip take.
const REGISTERS_SHARE: f32 = 0.7;

/// The tile of one bus of the device of one role.
pub struct BusTile {
    bus: TileBus,
    wires: Wires,
    power: Power,
    chips: Chips,
    pick: Pick,
    registers: Registers,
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
            registers: Registers::default(),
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

    /// A frame: takes what came, then draws each piece, which asks the bus for what the person clicked. The wires and
    /// their power stand over two columns: the chips with their registers, and the transactions.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.bus.poll(ui.ctx());
        let registers = (ui.available_height() * REGISTERS_SHARE).max(REGISTERS_HEIGHT_MIN);
        ScrollArea::vertical().id_salt("sw_i2c_ui.tile").auto_shrink(false).show(ui, |ui| {
            self.wires.ui(ui, &mut self.bus);
            self.power.ui(ui, &mut self.bus);
            ui.separator();
            let width = ui.available_width();
            if width < NARROW {
                self.chip(ui, registers);
                ui.separator();
                return self.transactions(ui);
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = COLUMN_GAP;
                let left = width - RIGHT_WIDTH - COLUMN_GAP;
                column(ui, left, |ui| self.chip(ui, registers));
                column(ui, RIGHT_WIDTH, |ui| self.transactions(ui));
            });
        });
    }

    /// The chips, and the registers of the one picked: by name in at most `height` points, or as a grid.
    fn chip(&mut self, ui: &mut Ui, height: f32) {
        self.chips.ui(ui, &mut self.bus);
        self.pick.ui(ui, &mut self.bus);
        self.registers.ui(ui, &mut self.bus, &mut self.chart, height);
        self.grid.ui(ui, &mut self.bus);
        self.naming.ui(ui, &mut self.bus, &mut self.grid);
        self.chart.ui(ui, &mut self.bus);
    }

    /// The line that sends one transaction, those sent and those saved.
    fn transactions(&mut self, ui: &mut Ui) {
        self.line.ui(ui, &mut self.bus);
        self.last.ui(ui, &mut self.bus, &mut self.line);
        self.saved.ui(ui, &mut self.bus, &mut self.line);
    }
}

/// Draws `content` in a column `width` points wide, with the usual spacing.
fn column(ui: &mut Ui, width: f32, content: impl FnOnce(&mut Ui)) {
    let spacing = ui.ctx().global_style().spacing.item_spacing;
    ui.allocate_ui_with_layout(vec2(width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing = spacing;
        content(ui);
    });
}
