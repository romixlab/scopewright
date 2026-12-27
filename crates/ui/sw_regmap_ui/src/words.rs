//! Values and addresses of a register as the editor writes them, and a value as a person types it.

use sw_regmap::{AddressWidth, ChipField, ChipMap, ChipRegister, ChipValue};
use ve_device::Number;

/// The base of the numbers a person types.
const HEX: u32 = 16;
/// What stands for a value that was not read yet.
pub(crate) const NOTHING: &str = "–";

/// `raw` as the list shows it: a number with its unit, bits in hex; a dash before it was read.
pub(crate) fn short(register: &ChipRegister, raw: Option<u32>) -> Number {
    Number::text(digits(register, raw), unit(register))
}

/// `raw` as the list shows it, without its unit.
pub(crate) fn digits(register: &ChipRegister, raw: Option<u32>) -> Option<String> {
    let raw = raw?;
    Some(match &register.value {
        ChipValue::Number(scale) => {
            let text = register.text(raw);
            text.strip_suffix(&*scale.unit).unwrap_or(&text).trim_end().to_owned()
        }
        ChipValue::Bits(_) => hex(register, raw),
    })
}

/// The unit of `register`; empty for bits and for a number without one.
pub(crate) fn unit(register: &ChipRegister) -> &str {
    match &register.value {
        ChipValue::Number(scale) => &scale.unit,
        ChipValue::Bits(_) => "",
    }
}

/// `raw` in hex, as many digits as `register` has.
pub(crate) fn hex(register: &ChipRegister, raw: u32) -> String {
    let places = 2 * register.width.bytes();
    format!("0x{raw:0places$x}")
}

/// The address of `register` in hex, as many digits as the chip's addresses have.
pub(crate) fn address(map: &ChipMap, register: &ChipRegister) -> String {
    match map.register_address {
        AddressWidth::One => format!("0x{:02x}", register.address),
        AddressWidth::Two => format!("0x{:04x}", register.address),
    }
}

/// What `field` says in the register's value `raw`; a dash before it was read.
pub(crate) fn fact(field: &ChipField, raw: Option<u32>) -> String {
    raw.map_or_else(|| NOTHING.to_owned(), |raw| field.value_text(raw))
}

/// The value for `register` that `text` names in hex. Its reserved bits must stay 0.
pub(crate) fn parse(text: &str, register: &ChipRegister) -> Result<u32, String> {
    let (highest, known) = (register.width.highest(), register.known_bits());
    let typed = text.trim();
    let places = typed.strip_prefix("0x").or_else(|| typed.strip_prefix("0X")).unwrap_or(typed);
    match u32::from_str_radix(places, HEX) {
        Ok(raw) if raw > highest => Err(format!("{typed} is too large: at most 0x{highest:x}")),
        Ok(raw) if raw & !known != 0 => Err(format!("{typed} sets bits the chip reserves: 0x{:x}", raw & !known)),
        Ok(raw) => Ok(raw),
        Err(why) => Err(format!("{typed} is no hex number of this register: {why}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{address, digits, hex, parse, short};
    use sw_regmap::{AddressWidth, BQ769X2, ChipMap, ChipRegister, ChipScale, ChipValue, RegisterWidth};

    /// The register at `address` of the battery monitor.
    fn register(address: u16) -> ChipRegister {
        ChipMap::from(&BQ769X2).register(address).expect("a register of the map").clone()
    }

    /// A number of `width`, signed, without a unit.
    fn plain(width: RegisterWidth) -> ChipRegister {
        let scale = ChipScale {
            signed: true,
            times: 1,
            divide: 1,
            plus: 0,
            decimals: 0,
            unit: "".into(),
        };
        ChipRegister { width, value: ChipValue::Number(scale), ..register(0x14) }
    }

    #[test]
    fn a_value_is_typed_in_hex_within_the_register() {
        assert_eq!(parse("0xF804", &register(0x66)), Ok(0xf804));
        assert_eq!(parse(" 84 ", &register(0x03)), Ok(0x84));
        assert!(parse("1ff", &register(0x03)).is_err_and(|why| why.contains("at most 0xff")));
        assert!(parse("coffee", &register(0x66)).is_err());
        assert!(parse("", &register(0x66)).is_err());
    }

    #[test]
    fn a_wide_register_takes_all_its_bits_and_no_more() {
        assert_eq!(parse("ffffffff", &plain(RegisterWidth::Four)), Ok(u32::MAX));
        assert!(parse("1ffffffff", &plain(RegisterWidth::Four)).is_err());
        assert_eq!(parse("ffffff", &plain(RegisterWidth::Three)), Ok(0xff_ffff));
        assert!(parse("1000000", &plain(RegisterWidth::Three)).is_err_and(|why| why.contains("at most 0xffffff")));
    }

    #[test]
    fn a_reserved_bit_cannot_be_typed() {
        assert_eq!(parse("ff00", &register(0x66)), Err("ff00 sets bits the chip reserves: 0x100".to_owned()));
    }

    #[test]
    fn the_list_shows_numbers_with_units_and_bits_in_hex() {
        assert_eq!(short(&register(0x14), Some(3700)).to_string(), "3.700 V");
        assert_eq!(short(&register(0x14), None).to_string(), "– V");
        assert_eq!(short(&register(0x3a), Some(5)).to_string(), "5 userA");
        assert_eq!(short(&register(0x62), Some(0x82)).to_string(), "0x0082");
        assert_eq!(hex(&register(0x02), 0x4), "0x04");
        assert_eq!(hex(&plain(RegisterWidth::Three), 0x4), "0x000004");
    }

    #[test]
    fn a_number_without_a_unit_keeps_its_digits() {
        assert_eq!(digits(&plain(RegisterWidth::Three), Some(0xff_ffff)).as_deref(), Some("-1"));
    }

    #[test]
    fn an_address_has_the_digits_of_the_chip() {
        let mut map = ChipMap::from(&BQ769X2);
        assert_eq!(address(&map, &register(0x03)), "0x03");
        map.register_address = AddressWidth::Two;
        assert_eq!(address(&map, &register(0x03)), "0x0003");
    }
}
