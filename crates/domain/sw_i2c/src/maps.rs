//! A register map as the library tells it, page by page, made whole again.

use sw_library_api::{ChipCheckOwned, RegisterAccess, RegisterInfoOwned, RegisterOrder, RegisterValueOwned, RegmapPageOwned};
use sw_regmap::{
    Access, AddressStep, AddressWidth, ByteOrder, ChipCheck, ChipField, ChipMap, ChipRegister, ChipScale, ChipValue, ExpectedByte,
    MapError, MapFault, MapPlace, RegisterGroup, RegisterWidth,
};

/// The map whose pages `library.regmap` gave, in order. Registers that follow each other in one group are one stretch
/// of it.
///
/// # Errors
///
/// [MapError] for no pages, or for a map that is not within the limits, as a newer app may tell it.
pub fn chip_map(pages: &[RegmapPageOwned]) -> Result<ChipMap, MapError> {
    let info = &pages.first().ok_or(MapError { place: MapPlace::Map, fault: MapFault::Count })?.map;
    let mut map = ChipMap {
        id: info.id.to_string().into(),
        chip: info.chip.to_string().into(),
        description: info.description.to_string().into(),
        address: info.address,
        register_address: if info.register_address.get() == 2 {
            AddressWidth::Two
        } else {
            AddressWidth::One
        },
        step: if info.is_address_a_register {
            AddressStep::Register
        } else {
            AddressStep::Byte
        },
        check: info.check.as_ref().map(map_check),
        registers: Vec::new(),
        groups: Vec::new(),
    };
    let mut last_group = "";
    for (at, told) in pages.iter().flat_map(|page| page.registers.iter()).enumerate() {
        let register = register(told).map_err(|fault| MapError { place: MapPlace::Register(at), fault })?;
        group(&mut map.groups, told.group.as_str(), last_group == told.group.as_str(), register.address);
        last_group = told.group.as_str();
        map.registers.push(register);
    }
    map.check_limits()?;
    Ok(map)
}

/// Puts the register at `address` into the group `name` of `groups`, to its last stretch when it `follows` one of it.
fn group(groups: &mut Vec<RegisterGroup>, name: &str, follows: bool, address: u16) {
    if name.is_empty() {
        return;
    }
    let at = groups.iter().position(|group| group.name == name).unwrap_or_else(|| {
        groups.push(RegisterGroup { name: name.to_owned().into(), stretches: Vec::new() });
        groups.len() - 1
    });
    let stretches = &mut groups[at].stretches;
    match stretches.last_mut() {
        Some(last) if follows => last.1 = address,
        _ => stretches.push((address, address)),
    }
}

/// The check of a map as the library tells it.
pub fn map_check(told: &ChipCheckOwned) -> ChipCheck {
    let expect = told.expect.iter().zip(told.mask.iter());
    ChipCheck {
        ask: told.ask.to_vec(),
        from: told.from.to_vec(),
        expect: expect.map(|(&value, &mask)| ExpectedByte { mask, value }).collect(),
    }
}

fn register(told: &RegisterInfoOwned) -> Result<ChipRegister, MapFault> {
    // the address and each fault a newer app may tell are refused, never cut
    let address = u16::try_from(told.address).map_err(|_too_high| MapFault::Address)?;
    let order = match told.order {
        RegisterOrder::LowFirst => ByteOrder::LowFirst,
        RegisterOrder::HighFirst => ByteOrder::HighFirst,
        RegisterOrder::Unknown(_) => return Err(MapFault::Unknown),
    };
    let access = match told.access {
        RegisterAccess::Read => Access::Read,
        RegisterAccess::ReadWrite => Access::ReadWrite,
        RegisterAccess::ClearBits => Access::ClearBits,
        RegisterAccess::Unknown(_) => return Err(MapFault::Unknown),
    };
    let value = match &told.value {
        RegisterValueOwned::Number { signed, times, divide, plus, decimals, unit } => ChipValue::Number(ChipScale {
            signed: *signed,
            times: *times,
            divide: *divide,
            plus: *plus,
            decimals: *decimals,
            unit: unit.to_string().into(),
        }),
        RegisterValueOwned::Bits { fields } => {
            let field = |field: &sw_library_api::RegisterFieldOwned| ChipField {
                name: field.name.to_string().into(),
                high: field.high,
                low: field.low,
                description: field.description.to_string().into(),
                values: field.values.iter().map(|value| value.to_string().into()).collect(),
            };
            ChipValue::Bits(fields.iter().map(field).collect())
        }
        RegisterValueOwned::Unknown(_) => return Err(MapFault::Unknown),
    };
    Ok(ChipRegister {
        name: told.name.to_string().into(),
        address,
        width: RegisterWidth::of(told.width.get().into()).ok_or(MapFault::Bits)?,
        order,
        access,
        description: told.description.to_string().into(),
        value,
    })
}
