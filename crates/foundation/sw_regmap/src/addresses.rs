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

/// A chip of the app's list that has no map in the app.
const fn known(chip: &'static str, addresses: (u8, u8), source: &'static str) -> UsualChip {
    UsualChip { chip, addresses, map: None, source }
}

impl UsualChip {
    /// The chip with `map`, the id of a map in the app.
    const fn with_map(mut self, map: &'static str) -> Self {
        self.map = Some(map);
        self
    }
}

/// The chips the app knows an address of, by chip whatever the case of its maker's name. A chip whose addresses do not
/// follow each other has an entry for each stretch.
///
/// Each address was read in the document `source` names; the page is that of the PDF.
pub static USUAL_CHIPS: &[UsualChip] = &[
    known("ams AS5048B", (0x40, 0x43), "AS5048A/AS5048B datasheet v1-09, figure 32, page 26"),
    known("ams iAQ-Core", (0x5a, 0x5a), "iAQ-Core datasheet, section \"I²C Interface\", page 5"),
    known("Analog Devices ADXL345", (0x1d, 0x1d), "ADXL345 data sheet Rev. 0, section \"I2C\", page 10"),
    known("Analog Devices ADXL345", (0x53, 0x53), "ADXL345 data sheet Rev. 0, section \"I2C\", page 10"),
    known("Aosong AHT20", (0x38, 0x38), "AHT20 product manual, section 5.3, page 8"),
    known("Bosch BME280", (0x76, 0x77), "BST-BME280-DS001-23, section 6.2, page 32"),
    known("Bosch BMP280", (0x76, 0x77), "BST-BMP280-DS001-26, section 5.2, page 28"),
    known("Bosch BNO055", (0x28, 0x29), "BST-BNO055-DS000-18, section 4.6, page 100"),
    known("Diodes PI4IOE5V6408", (0x43, 0x44), "PI4IOE5V6408 datasheet Rev 3, table 1, page 8"),
    known("InvenSense MPU-6050", (0x68, 0x69), "RM-MPU-6000A-00 revision 4.0, section 4.34, page 46"),
    known(
        "Maxim DS1307",
        (0x68, 0x68),
        "DS1307 datasheet REV 100208, section \"Slave Receiver Mode\", page 12",
    ),
    known("Maxim DS2484", (0x18, 0x18), "19-6701 Rev 3, figure 8, page 19"),
    known("Microchip 24xx256", (0x50, 0x57), "DS20001203W, section 5.0, page 10"),
    known("Microchip MCP23017", (0x20, 0x27), "DS20001952C, section 3.3, page 15"),
    known("Microchip MCP4725", (0x60, 0x67), "DS22039D, section 7.2, page 27"),
    known("Microchip MCP9808", (0x18, 0x1f), "DS25095A, section 4.1.4, page 14"),
    known("Microchip PAC195x", (0x10, 0x1f), "DS20006539E, table 6-1, page 34"),
    known("NXP PCA9685", (0x40, 0x77), "PCA9685 data sheet Rev. 4, section 7.1.1, page 7"),
    known("NXP PCAL6408A", (0x20, 0x21), "PCAL6408A data sheet Rev. 3.5, section 7.1, page 9"),
    known("onsemi FUSB302B", (0x22, 0x25), "FUSB302B/D, table 15, page 18"),
    known("onsemi FUSB303B", (0x42, 0x42), "FUSB303B/D Rev. 2, pin ADDR/ORIENT, page 4"),
    known("onsemi FUSB303B", (0x62, 0x62), "FUSB303B/D Rev. 2, pin ADDR/ORIENT, page 4"),
    known("Sensirion SGP30", (0x58, 0x58), "SGP30 datasheet version 0.9, table 8, page 7"),
    known("Sensirion SHT3x", (0x44, 0x45), "SHT3x-DIS datasheet version 0.93, section 3.4, page 8"),
    known("Solomon SSD1306", (0x3c, 0x3d), "SSD1306 Rev 1.0, section 8.1.5, page 19"),
    known("ST L3GD20", (0x6a, 0x6b), "DocID022116 Rev 2, section 5.1.1, page 23"),
    known("ST LIS3DH", (0x18, 0x19), "DocID17530 Rev 2, section 6.1.1, page 25"),
    known("ST LPS22HB", (0x5c, 0x5d), "DocID027083 Rev 6, section 7.2.1, page 26"),
    known("ST LSM303D", (0x1d, 0x1e), "DocID023312 Rev 2, section 6.1.1, page 22"),
    known("ST LSM6DSO", (0x6a, 0x6b), "DS12140 Rev 3, section 5.1.1, page 17"),
    known("ST M24C64", (0x50, 0x57), "M24C64 datasheet Rev 38, section 4.5, page 10"),
    known("ST VL53L0X", (0x29, 0x29), "DS11555 Rev 6, section 4, page 15"),
    known("TE MS5611", (0x76, 0x77), "DA5611-01BA03_011, section \"I2C mode\", page 11"),
    known("TI ADS111x", (0x48, 0x4b), "SBAS444E, section 7.5.1.1, page 20"),
    known("TI BQ34Z100-G1", (0x55, 0x55), "SLUSBZ5B, section 7.3.15.5, page 41"),
    known("TI BQ76920", (0x08, 0x08), "SLUSBK2G, section 4, page 5"),
    known("TI BQ76920", (0x18, 0x18), "SLUSBK2G, section 4, page 5"),
    known("TI BQ76942", (0x08, 0x08), "SLUSE14B, section 14.2, page 53"),
    known("TI BQ76952", (0x08, 0x08), "SLUUBY2B, section 9.2, page 74").with_map("bq769x2"),
    known("TI DRV2605L", (0x5a, 0x5a), "SLOS854D, section 8.5.3.1, page 25"),
    known("TI HDC1080", (0x40, 0x40), "SNAS672A, section 8.5.1.1, page 10"),
    known("TI HDC2080", (0x40, 0x41), "SNAS678C, section 8.5.1, page 16"),
    known("TI INA219", (0x40, 0x4f), "SBOS448G, section 8.5.5.1, page 14"),
    known("TI INA226", (0x40, 0x4f), "SBOS547C, section 6.5.5.1, page 18"),
    known("TI INA228", (0x40, 0x4f), "SLYS021A, section 7.5.1, page 19"),
    known("TI INA260", (0x40, 0x4f), "SBOS656C, section 8.5.3.1, page 18"),
    known("TI INA3221", (0x40, 0x43), "SBOS576C, section 7.5.1.1, page 20"),
    known("TI LDC1612", (0x2a, 0x2b), "SNOSCY9A, section 7.5.1, page 13"),
    known("TI LM75B", (0x48, 0x4f), "SNIS153D, section 7.5.1, page 13"),
    known("TI OPT3001", (0x44, 0x47), "SBOS681C, section 7.3.4.1, page 12"),
    known("TI OPT4048", (0x44, 0x47), "SBOSA84, section 8.3.4.7.1.1, page 20"),
    known("TI OPT4060", (0x44, 0x47), "SBASA67, section 8.5.1.1, page 19"),
    known("TI PCA9555", (0x20, 0x27), "SCPS131J, section 8.5.2.1, page 19"),
    known("TI PCF8574", (0x20, 0x27), "SCPS068K, section 7.3.2, page 13"),
    known("TI TCA6408A", (0x20, 0x21), "SCPS192E, section 8.6.1, page 25"),
    known("TI TCA9535", (0x20, 0x27), "SCPS201F, section 6.5.2, page 23"),
    known("TI TCA9539", (0x74, 0x77), "SCPS202C, section 8.6.1, page 21"),
    known("TI TCA9548A", (0x70, 0x77), "SCPS207H, section 7.5.2, page 15"),
    known("TI TMP102", (0x48, 0x4b), "SBOS397I, section 6.3.4, page 11"),
    known("TI TMP117", (0x48, 0x4b), "SNOSD82D, section 7.5.3.1.2, page 21"),
    known("TI TPS55288", (0x74, 0x75), "SLVSF01B, section 7.3.2, page 16"),
    known("Toshiba TCA62724FMG", (0x55, 0x55), "TCA62724FMG datasheet, section \"Slave address\", page 6"),
    known("Vishay VEML3328", (0x10, 0x10), "document 84968 Rev. 1.3, page 7"),
    known("Vishay VEML6040", (0x10, 0x10), "document 84276 Rev. 1.7, page 7"),
];

/// The chips that may sit at the 7-bit address `address`.
pub fn chips_at(address: u8) -> impl Iterator<Item = &'static UsualChip> {
    USUAL_CHIPS.iter().filter(move |usual| (usual.addresses.0..=usual.addresses.1).contains(&address))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn each_chip_has_free_addresses_and_a_source_with_its_page() {
        for usual in USUAL_CHIPS {
            let (first, last) = usual.addresses;
            assert!(ADDRESS_MIN <= first, "{}", usual.chip);
            assert!(first <= last, "{}", usual.chip);
            assert!(last <= ADDRESS_MAX, "{}", usual.chip);
            assert!(usual.source.contains(", page "), "{}: {}", usual.chip, usual.source);
        }
    }

    #[test]
    fn the_chips_are_in_order_and_none_is_there_twice() {
        let keys: Vec<_> = USUAL_CHIPS.iter().map(|usual| (usual.chip.to_ascii_lowercase(), usual.addresses)).collect();
        assert!(keys.is_sorted_by(|one, next| one < next), "{keys:?}");
    }

    #[test]
    fn a_map_named_here_is_in_the_app_and_is_of_the_chip() {
        for usual in USUAL_CHIPS {
            let Some(id) = usual.map else { continue };
            let map = crate::MAPS.iter().find(|map| map.id == id);
            assert_eq!(map.map(|map| map.chip), Some(usual.chip), "{id}");
        }
    }

    #[test]
    fn an_address_tells_the_chips_that_may_sit_there() {
        let names = |address: u8| chips_at(address).map(|usual| usual.chip).collect::<Vec<_>>();
        assert_eq!(names(0x68), ["InvenSense MPU-6050", "Maxim DS1307", "NXP PCA9685"]);
        assert_eq!(names(0x08), ["TI BQ76920", "TI BQ76942", "TI BQ76952"]);
        assert!(names(0x0f).is_empty());
        // a page of the library holds 32
        for address in ADDRESS_MIN..=ADDRESS_MAX {
            assert!(names(address).len() <= 32, "{address:#04x}");
        }
    }
}
