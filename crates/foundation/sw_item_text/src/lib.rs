//! The items of tracks told as text, the same wherever a person or an agent reads them: an act of the Who track, an I2C
//! transaction, a USB PD message. The types are those of `sw_items`; no text of here is stored.
//!
//! [ItemText] gives the one line and the facts of an item. An SPI transfer tells itself, in `sw_items::spi`: its text
//! and its words are made alike.

mod act;
mod i2c;
mod pd;

pub use i2c::{address_text, bytes_text, i2c_outcome_text};

/// An item as text.
pub trait ItemText {
    /// The item in one line, with how it ended when that is not as it should be.
    #[must_use]
    fn line(&self) -> String;

    /// What the item's details show below its line, by name.
    #[must_use]
    fn facts(&self) -> Vec<(&'static str, String)>;
}
