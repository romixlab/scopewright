//! What `library` answers of the register maps there are (DEC-2, I2C-3) and of the chips of usual addresses (I2C-4).

use sw_library_api::{
    ChipCheckOwned, LibraryError, REGISTERS_PAGE_MAX, RegisterAccess, RegisterFieldOwned, RegisterInfoOwned, RegisterOrder,
    RegisterValueOwned, RegmapInfoOwned, RegmapOrigin, RegmapPageOwned, UsualChipOwned,
};
use sw_regmap::addresses::{self, ADDRESS_MAX, ADDRESS_MIN};
use sw_regmap::{Access, AddressStep, AddressWidth, ByteOrder, ChipField, ChipMap, ChipRegister, ChipValue, MAPS};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::{MaxLen, ShrinkWrapError};
use ww_si::Bytes;

/// What an answer about the maps is.
type Reply<T> = Result<T, CallError<LibraryError>>;

/// The register maps, by their ids.
pub(crate) fn list() -> Reply<Vec<RegmapInfoOwned>> {
    MAPS.iter().map(|&map| info(&ChipMap::from(map), RegmapOrigin::App)).collect()
}

/// The registers of the map `id` from the register `from` on, or from the first.
pub(crate) fn page(id: &str, from: Option<&str>) -> Reply<RegmapPageOwned> {
    let &map = MAPS.iter().find(|map| map.id == id).ok_or(CallError::Api(LibraryError::UnknownRegmap))?;
    page_of((&ChipMap::from(map), RegmapOrigin::App), from, REGISTERS_PAGE_MAX)
}

/// The chips that may sit at the 7-bit address `address`.
pub(crate) fn chips_at(address: u8) -> Reply<Vec<UsualChipOwned>> {
    if !(ADDRESS_MIN..=ADDRESS_MAX).contains(&address) {
        return Err(CallError::Api(LibraryError::BadAddress));
    }
    let told = |usual: &addresses::UsualChip| Ok(UsualChipOwned { chip: text(usual.chip)?, map: usual.map.map(text).transpose()? });
    addresses::chips_at(address).map(told).collect()
}

/// At most `most` registers of `map`, from the register `from` on, or from the first.
fn page_of((map, origin): (&ChipMap, RegmapOrigin), from: Option<&str>, most: usize) -> Reply<RegmapPageOwned> {
    let mut rest = map
        .registers
        .iter()
        .skip_while(|register| from.is_some_and(|from| register.name != from))
        .peekable();
    if from.is_some() && rest.peek().is_none() {
        return Err(CallError::Api(LibraryError::UnknownRegister));
    }
    let registers: Vec<RegisterInfoOwned> =
        rest.by_ref().take(most).map(|register| register_info(map, register)).collect::<Result<_, _>>()?;
    Ok(RegmapPageOwned {
        map: info(map, origin)?,
        registers: MaxLen::new(registers).map_err(too_long)?,
        next: rest.next().map(|register| text(&register.name)).transpose()?,
    })
}

/// A map as the library lists it.
fn info(map: &ChipMap, origin: RegmapOrigin) -> Reply<RegmapInfoOwned> {
    Ok(RegmapInfoOwned {
        id: text(&map.id)?,
        chip: text(&map.chip)?,
        description: text(&map.description)?,
        origin,
        address: map.address,
        check: map.check.as_ref().map(check_info).transpose()?,
        register_address: Bytes::new(match map.register_address {
            AddressWidth::One => 1,
            AddressWidth::Two => 2,
        }),
        is_address_a_register: map.step == AddressStep::Register,
    })
}

/// How a chip is told, as the library lists it.
fn check_info(check: &sw_regmap::ChipCheck) -> Reply<ChipCheckOwned> {
    let bytes = |bytes: Vec<u8>| MaxLen::new(bytes).map_err(too_long);
    Ok(ChipCheckOwned {
        ask: bytes(check.ask.clone())?,
        from: bytes(check.from.clone())?,
        expect: bytes(check.expect.iter().map(|byte| byte.value).collect())?,
        mask: bytes(check.expect.iter().map(|byte| byte.mask).collect())?,
    })
}

/// A register as the library lists it.
fn register_info(map: &ChipMap, register: &ChipRegister) -> Reply<RegisterInfoOwned> {
    Ok(RegisterInfoOwned {
        name: text(&register.name)?,
        address: u64::from(register.address),
        group: map
            .groups
            .iter()
            .find(|group| group.holds(register))
            .map_or_else(|| Ok(MaxLen::default()), |group| text(&group.name))?,
        description: text(&register.description)?,
        width: u8::try_from(register.width.bytes())
            .ok()
            .and_then(|bytes| Bytes::try_new(bytes).ok())
            .expect("a register is one to four bytes"),
        order: match register.order {
            ByteOrder::LowFirst => RegisterOrder::LowFirst,
            ByteOrder::HighFirst => RegisterOrder::HighFirst,
        },
        access: match register.access {
            Access::Read => RegisterAccess::Read,
            Access::ReadWrite => RegisterAccess::ReadWrite,
            Access::ClearBits => RegisterAccess::ClearBits,
        },
        value: value_info(&register.value)?,
    })
}

/// What a register holds, as the library lists it.
fn value_info(value: &ChipValue) -> Reply<RegisterValueOwned> {
    Ok(match value {
        ChipValue::Number(scale) => RegisterValueOwned::Number {
            signed: scale.signed,
            times: scale.times,
            divide: scale.divide,
            plus: scale.plus,
            decimals: scale.decimals,
            unit: text(&scale.unit)?,
        },
        ChipValue::Bits(fields) => {
            let fields: Vec<_> = fields.iter().map(field_info).collect::<Result<_, _>>()?;
            RegisterValueOwned::Bits { fields: MaxLen::new(fields).map_err(too_long)? }
        }
    })
}

/// A field as the library lists it.
fn field_info(field: &ChipField) -> Reply<RegisterFieldOwned> {
    let values: Vec<_> = field.values.iter().map(|value| text(value)).collect::<Result<_, _>>()?;
    Ok(RegisterFieldOwned {
        name: text(&field.name)?,
        high: field.high,
        low: field.low,
        description: text(&field.description)?,
        values: MaxLen::new(values).map_err(too_long)?,
    })
}

/// A text of the map, which its limit in the library always holds.
fn text<const MAX: usize>(text: &str) -> Reply<MaxLen<String, MAX>> {
    MaxLen::new(text.to_owned()).map_err(too_long)
}

/// The error of a map the library has no room for.
fn too_long(error: ShrinkWrapError) -> CallError<LibraryError> {
    Error::internal(format!("a register map does not fit the library's limits: {error}")).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_regmap::BQ769X2;

    #[test]
    fn the_maps_are_listed() {
        let maps = list().expect("the maps fit");
        let ids: Vec<&str> = maps.iter().map(|map| map.id.as_str()).collect();
        assert_eq!(ids, ["bq769x2"]);
    }

    #[test]
    fn a_map_is_served_from_its_first_register() {
        let page = page("bq769x2", None).expect("a map");
        assert_eq!(page.map.chip.as_str(), "TI BQ76952");
        assert_eq!(page.registers.len(), BQ769X2.registers.len());
        assert_eq!(page.registers[0].name.as_str(), "Control Status");
        assert!(page.next.is_none());
    }

    #[test]
    fn pages_follow_each_other_without_a_hole() {
        let map = ChipMap::from(&BQ769X2);
        let mut names = Vec::new();
        let mut from = None;
        loop {
            let page = page_of((&map, RegmapOrigin::App), from.as_deref(), 10).expect("a page");
            names.extend(page.registers.iter().map(|register| register.name.as_str().to_owned()));
            from = page.next.map(MaxLen::into_inner);
            if from.is_none() {
                break;
            }
        }
        let all: Vec<&str> = BQ769X2.registers.iter().map(|register| register.name).collect();
        assert_eq!(names, all);
    }

    #[test]
    fn a_register_says_how_its_bytes_make_a_value() {
        let page = page("bq769x2", Some("Cell 1 Voltage")).expect("a map");
        assert_eq!((page.map.origin, page.map.address, page.map.check.is_some()), (RegmapOrigin::App, Some(0x08), true));
        let cell = &page.registers[0];
        assert_eq!(cell.group.as_str(), "Cells");
        assert_eq!((cell.width.get(), cell.order, cell.access), (2, RegisterOrder::LowFirst, RegisterAccess::Read));
        let RegisterValueOwned::Number { signed: true, decimals: 3, divide: 1, unit, .. } = &cell.value else {
            panic!("{:?}", cell.value);
        };
        assert_eq!(unit.as_str(), "V");
    }

    #[test]
    fn a_chip_is_guessed_by_its_address() {
        let chips = chips_at(0x08).expect("an address");
        assert!(chips.iter().any(|usual| usual.map.as_ref().is_some_and(|map| map.as_str() == "bq769x2")));
        for reserved in [0x07, 0x78, 0xff] {
            assert!(matches!(chips_at(reserved), Err(CallError::Api(LibraryError::BadAddress))));
        }
    }

    #[test]
    fn what_no_map_has_is_an_error() {
        assert!(matches!(page("ina228", None), Err(CallError::Api(LibraryError::UnknownRegmap))));
        assert!(matches!(page("bq769x2", Some("Coffee")), Err(CallError::Api(LibraryError::UnknownRegister))));
    }
}
