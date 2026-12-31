//! How the bus is read and how it runs: the settings a person chooses, and what the bus answered when it was set up.
//!
//! Choosing changes nothing on the device. Watch takes the mode, the bit order and the word from here, and the button "Set up
//! the bus" sends all of it.

use crate::line::BYTE;
use crate::named::name;
use egui::{Button, Checkbox, DragValue, Role, Ui};
use sw_api::sw_items::spi::SPI_WORD_BITS_MAX;
use ve_theme::props::Segmented;
use ve_theme::{Tip, UiExt as _};
use ww_si::prefix::{Kilo, Milli};
use ww_si::units::{Bit, Hertz as HertzUnit, Volt};
use ww_si::{Count, Fixed, Hertz, Overflow, Prefix, Rounding};
use ww_spi::{BitOrder, CsMode, SpiCapabilitiesOwned, SpiConfig, SpiMode, SpiMonitorConfig, SpiRole};

/// A level of the lines.
type Level = Fixed<Volt, Milli, u16>;
/// A clock in whole kilohertz.
type Clock = Fixed<HertzUnit, Kilo, u32>;

/// What the person chose.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Setup {
    mode: SpiMode,
    bit_order: BitOrder,
    word: Count<Bit, u8>,
    role: SpiRole,
    clock: Clock,
    cs: CsMode,
    /// The level of the lines; `None` leaves it as it is.
    level: Option<Level>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            mode: SpiMode::Mode0,
            bit_order: BitOrder::MsbFirst,
            word: BYTE,
            role: SpiRole::Master,
            clock: Clock::new(1_000),
            cs: CsMode::Auto,
            level: None,
        }
    }
}

impl Setup {
    /// What the monitor reads the bus by. The level of the lines stays as it is.
    pub(crate) const fn monitor(&self) -> SpiMonitorConfig {
        SpiMonitorConfig {
            mode: self.mode,
            bit_order: self.bit_order,
            word: self.word,
            io_level: None,
        }
    }

    /// What the bus is asked to run as.
    pub(crate) fn config(&self) -> SpiConfig {
        SpiConfig {
            role: self.role,
            freq: Hertz::kilo(self.clock.get()),
            mode: self.mode,
            bit_order: self.bit_order,
            word: self.word,
            cs: self.cs,
            io_level: self.level,
        }
    }

    /// Draws the mode, the bit order and the word. `limits` is what the bus supports, where the device tells it.
    pub(crate) fn words_ui(&mut self, ui: &mut Ui, limits: Option<&SpiCapabilitiesOwned>) {
        ui.horizontal_wrapped(|ui| {
            Segmented::new(&mut self.mode)
                .id_salt("sw_spi_ui.mode")
                .item(SpiMode::Mode0, "Mode 0", "The clock idles low, data is read at its rising edge")
                .item(SpiMode::Mode1, "Mode 1", "The clock idles low, data is read at its falling edge")
                .item(SpiMode::Mode2, "Mode 2", "The clock idles high, data is read at its falling edge")
                .item(SpiMode::Mode3, "Mode 3", "The clock idles high, data is read at its rising edge")
                .show(ui);
            Segmented::new(&mut self.bit_order)
                .id_salt("sw_spi_ui.bit_order")
                .item(BitOrder::MsbFirst, "MSB first", "The highest bit of a word goes first, as most chips have it")
                .item(BitOrder::LsbFirst, "LSB first", "The lowest bit of a word goes first")
                .show(ui);
            let (least, most) = limits.map_or((Count::new(1), SPI_WORD_BITS_MAX), |limits| (limits.min_word, limits.max_word));
            let mut bits = self.word.get();
            let range = least.get().max(1)..=most.get().min(SPI_WORD_BITS_MAX.get());
            let word = ui.add(DragValue::new(&mut bits).range(range).suffix(" bits"));
            self.word = Count::new(bits);
            name(&word, Role::SpinButton, "Word");
            Tip::new("Word").text("The bits of one word").show(word);
        });
    }

    /// Draws what only a bus that is set up has, and the button that does it. True when it was clicked; `off` says why the bus
    /// cannot be set up now.
    pub(crate) fn config_ui(&mut self, ui: &mut Ui, limits: Option<&SpiCapabilitiesOwned>, off: Option<&str>) -> bool {
        let no_master = limits.is_some_and(|limits| !limits.master).then_some("The device does not drive this bus");
        let clicked = ui.horizontal_wrapped(|ui| {
            Segmented::new(&mut self.role)
                .id_salt("sw_spi_ui.role")
                .item_if(SpiRole::Master, "Controller", "The device drives the clock and the bus can send", no_master)
                .item(SpiRole::Disabled, "Off", "The bus lets go of its pins")
                .show(ui);
            self.clock_ui(ui, limits);
            Segmented::new(&mut self.cs)
                .id_salt("sw_spi_ui.cs")
                .item(CsMode::Auto, "CS by itself", "Chip select is held for each transfer and released after it")
                .item(
                    CsMode::Manual,
                    "CS by hand",
                    "Chip select stays as it is until the device's command set_cs changes it",
                )
                .item(CsMode::None, "No CS", "The device does not drive chip select")
                .show(ui);
            self.level_ui(ui, limits);
            let button = ui.add_enabled(off.is_none(), Button::new("Set up the bus"));
            let about = "Changes how the bus runs on the device to what is chosen here. Nothing else in this panel does";
            Tip::new("Set up the bus").text(about).off_because(off).show(button).clicked()
        });
        clicked.inner
    }

    fn clock_ui(&mut self, ui: &mut Ui, limits: Option<&SpiCapabilitiesOwned>) {
        let whole = |of: &Hertz, rounding| of.to_in::<u32>(Prefix::Kilo, rounding, Overflow::Saturate);
        let least = limits.and_then(|limits| whole(&limits.min_freq, Rounding::Ceil)).unwrap_or(1).max(1);
        let most = limits.and_then(|limits| whole(&limits.max_freq, Rounding::Floor)).unwrap_or(u32::MAX);
        let mut typed = self.clock.get();
        let clock = ui.add(DragValue::new(&mut typed).range(least..=most.max(least)).suffix(" kHz"));
        self.clock = Clock::new(typed);
        name(&clock, Role::SpinButton, "Clock");
        Tip::new("Clock")
            .text("The most the clock may run at. The bus answers with what it really set")
            .show(clock);
    }

    /// The level of the lines: one of a list, any in a range, or none where the device has no control of it.
    fn level_ui(&mut self, ui: &mut Ui, limits: Option<&SpiCapabilitiesOwned>) {
        let Some(limits) = limits else { return };
        if !limits.io_levels.is_empty() {
            let choice = Segmented::new(&mut self.level).id_salt("sw_spi_ui.level").item(
                None,
                "Level as it is",
                "The level of the lines is not changed",
            );
            let choice = limits.io_levels.iter().fold(choice, |choice, level| {
                choice.item(Some(*level), format!("{} mV", level.get()), "The level of the lines")
            });
            choice.show(ui);
            return;
        }
        let (Some(least), Some(most)) = (limits.io_level_min, limits.io_level_max) else {
            let none = ui.muted_label("Level not adjustable");
            Tip::new("Level").text("The device cannot change the level of the lines").show(none);
            return;
        };
        let mut sets = self.level.is_some();
        let check = ui.add(Checkbox::new(&mut sets, "Set the level"));
        Tip::new("Set the level").text("Unticked, the level of the lines is not changed").show(check);
        let mut typed = self.level.unwrap_or(least).get();
        let why = (!sets).then_some("the level is left as it is. Tick \"Set the level\" first");
        let level = ui.add_enabled(sets, DragValue::new(&mut typed).range(least.get()..=most.get()).suffix(" mV"));
        self.level = sets.then_some(Level::new(typed));
        name(&level, Role::SpinButton, "Level");
        Tip::new("Level").text("The level of the lines").off_because(why).show(level);
    }
}

/// The configuration the bus answered, in a line; `None` before this panel set it up.
pub(crate) fn told_ui(ui: &mut Ui, config: Option<&SpiConfig>) {
    let Some(config) = config else {
        let unknown = ui.muted_label("The bus does not tell how it is set up");
        Tip::new("Configuration")
            .text("A bus tells its configuration only as the answer to a change. It shows here once this panel set the bus up")
            .show(unknown);
        return;
    };
    Tip::new("Configuration")
        .text("What the bus answered when this panel set it up. Another program may have changed it since")
        .show(ui.label(format!("Set up as {}", told(config))));
}

/// `config` in words: "controller, 1000 kHz, mode 0, MSB first, words of 8 bits, CS by itself".
fn told(config: &SpiConfig) -> String {
    let role = match config.role {
        SpiRole::Master => "controller",
        SpiRole::Disabled => return "off, its pins released".to_owned(),
        SpiRole::Unknown(_) => "a role of a later version",
    };
    let mode = match config.mode {
        SpiMode::Mode0 => "mode 0",
        SpiMode::Mode1 => "mode 1",
        SpiMode::Mode2 => "mode 2",
        SpiMode::Mode3 => "mode 3",
    };
    let order = match config.bit_order {
        BitOrder::MsbFirst => "MSB first",
        BitOrder::LsbFirst => "LSB first",
    };
    let cs = match config.cs {
        CsMode::Auto => "CS by itself",
        CsMode::Manual => "CS by hand",
        CsMode::None => "no CS",
        CsMode::Unknown(_) => "CS in a way of a later version",
    };
    let level = config.io_level.map(|level| format!(", {} mV", level.get())).unwrap_or_default();
    format!("{role}, {}, {mode}, {order}, words of {} bits, {cs}{level}", config.freq, config.word.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_chosen_is_what_is_asked_for() {
        let setup = Setup {
            mode: SpiMode::Mode3,
            word: Count::new(12),
            level: Some(Level::new(1_800)),
            ..Setup::default()
        };
        let config = setup.config();
        assert_eq!((config.mode, config.word.get(), config.role), (SpiMode::Mode3, 12, SpiRole::Master));
        assert_eq!(config.freq, Hertz::mega(1_u32));
        assert_eq!(config.io_level.map(|level| level.get()), Some(1_800));
        let monitor = setup.monitor();
        assert_eq!((monitor.mode, monitor.word.get()), (SpiMode::Mode3, 12));
        assert!(monitor.io_level.is_none(), "a watch leaves the level of the lines alone");
    }

    #[test]
    fn a_configuration_is_told_in_words() {
        let told = told(&Setup::default().config());
        assert!(told.starts_with("controller, "), "{told}");
        assert!(told.ends_with(", mode 0, MSB first, words of 8 bits, CS by itself"), "{told}");
        let off = Setup { role: SpiRole::Disabled, ..Setup::default() };
        assert_eq!(super::told(&off.config()), "off, its pins released");
    }
}
