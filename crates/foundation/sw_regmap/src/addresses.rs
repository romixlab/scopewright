//! Which chips usually sit at an I2C address: a guess to look at, never proof of a chip.

/// The lowest 7-bit address a chip has: those below are reserved.
pub const ADDRESS_MIN: u8 = 0x08;
/// The highest 7-bit address a chip has: those above are reserved.
pub const ADDRESS_MAX: u8 = 0x77;

/// A chip and the addresses it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsualChip {
    /// The chip as its maker names it.
    pub chip: &'static str,
    /// The first and the last address its pins or its variants choose from.
    pub addresses: (u8, u8),
    /// The id of its map in the app, where there is one.
    pub map: Option<&'static str>,
    /// The document the addresses are from.
    pub source: &'static str,
}

/// The chips the app knows an address of, by chip.
pub static USUAL_CHIPS: &[UsualChip] = &[UsualChip {
    chip: "TI BQ76952",
    addresses: (0x08, 0x08),
    map: Some("bq769x2"),
    source: "SLUUBY2B, section 9.2, page 74",
}];

/// The chips that may sit at the 7-bit address `address`.
pub fn chips_at(address: u8) -> impl Iterator<Item = &'static UsualChip> {
    USUAL_CHIPS.iter().filter(move |usual| (usual.addresses.0..=usual.addresses.1).contains(&address))
}
