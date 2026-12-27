//! The wider map: the app's maps carried over whole, and what only a wider one can say.

use sw_regmap::addresses::{USUAL_CHIPS, chips_at};
use sw_regmap::{
    Access, AddressStep, AddressWidth, BQ769X2, ByteOrder, ChipCheck, ChipField, ChipMap, ChipRegister, ChipScale, ChipValue, ExpectedByte,
    MAPS, MapError, MapFault, MapPlace, RegisterWidth,
};

/// A number of `width`, unscaled.
fn number(name: &'static str, address: u16, width: RegisterWidth) -> ChipRegister {
    let scale = ChipScale {
        signed: true,
        times: 1,
        divide: 1,
        plus: 0,
        decimals: 0,
        unit: "".into(),
    };
    ChipRegister {
        name: name.into(),
        address,
        width,
        order: ByteOrder::HighFirst,
        access: Access::Read,
        description: "".into(),
        value: ChipValue::Number(scale),
    }
}

/// A map of `registers` with nothing else to it.
fn map(registers: Vec<ChipRegister>) -> ChipMap {
    ChipMap {
        id: "own".into(),
        chip: "a chip".into(),
        description: "".into(),
        address: None,
        register_address: AddressWidth::One,
        step: AddressStep::Byte,
        check: None,
        registers,
        groups: Vec::new(),
    }
}

fn scaled(register: &mut ChipRegister, change: impl FnOnce(&mut ChipScale)) {
    if let ChipValue::Number(scale) = &mut register.value {
        change(scale);
    }
}

#[test]
fn the_maps_of_the_app_are_carried_over_whole() {
    for &fixed in MAPS {
        let wide = ChipMap::from(fixed);
        wide.check_limits().expect("a map of the app keeps the limits");
        assert_eq!((&*wide.id, wide.address), (fixed.id, Some(fixed.address)));
        assert_eq!(wide.registers.len(), fixed.registers.len());
        assert_eq!(wide.ungrouped().count(), 0);
        for (wide, fixed) in wide.registers.iter().zip(fixed.registers) {
            assert_eq!((&*wide.name, wide.address), (fixed.name, u16::from(fixed.address)));
            assert_eq!(wide.known_bits(), u32::from(fixed.known_bits()), "{}", fixed.name);
            for raw in [0, 1, 0x55, 0x84, 0xff, 0x0301, 0x7fff, 0x8000, 0xffff].map(|raw: u16| raw & fixed.highest()) {
                let bytes = fixed.to_bus(raw);
                assert_eq!(wide.to_bus(raw.into()), bytes, "{}", fixed.name);
                assert_eq!(wide.from_bus(&bytes), Some(raw.into()), "{}", fixed.name);
                assert_eq!(wide.text(raw.into()), fixed.text(raw), "{} holds {raw:#x}", fixed.name);
            }
        }
    }
}

#[test]
fn a_register_of_three_bytes_reads_in_either_order_with_its_sign() {
    let mut register = number("Shunt", 0x04, RegisterWidth::Three);
    assert_eq!(register.from_bus(&[0xff, 0xff, 0xfe]), Some(0xff_fffe));
    assert_eq!(register.text(0xff_fffe), "-2");
    assert_eq!(register.to_bus(0x01_0203), [1, 2, 3]);
    register.order = ByteOrder::LowFirst;
    assert_eq!(register.from_bus(&[0xfe, 0xff, 0xff]), Some(0xff_fffe));
    assert_eq!(register.to_bus(0x01_0203), [3, 2, 1]);
    assert_eq!(register.from_bus(&[0, 0]), None, "a part of a register is no value");
}

#[test]
fn a_number_is_divided_and_rounded() {
    let mut register = number("Temperature", 0x00, RegisterWidth::Two);
    // 1/128 of a degree
    scaled(&mut register, |scale| {
        (scale.times, scale.divide, scale.decimals, scale.unit) = (100, 128, 2, "°C".into())
    });
    assert_eq!(register.text(0x0c80), "25.00 °C");
    assert_eq!(register.text(1), "0.01 °C", "0.78 hundredths");
    assert_eq!(register.text(0xffff), "-0.01 °C");
}

#[test]
fn a_register_of_four_bytes_holds_its_largest_value() {
    let mut register = number("Energy", 0x00, RegisterWidth::Four);
    assert_eq!(register.text(u32::MAX), "-1");
    scaled(&mut register, |scale| scale.signed = false);
    assert_eq!(register.text(u32::MAX), "4294967295");
}

#[test]
fn a_register_is_named_by_one_byte_or_two() {
    let mut map = map(vec![number("ID", 0x010f, RegisterWidth::One)]);
    assert_eq!(map.check_limits(), Err(MapError { place: MapPlace::Register(0), fault: MapFault::Address }));
    map.register_address = AddressWidth::Two;
    map.check_limits().expect("two bytes name it");
    assert_eq!(map.pointer(&map.registers[0]), [0x01, 0x0f]);
}

#[test]
fn registers_overlap_only_where_an_address_is_a_byte() {
    let mut map = map(vec![number("A", 0, RegisterWidth::Two), number("B", 1, RegisterWidth::Two)]);
    assert_eq!(map.check_limits(), Err(MapError { place: MapPlace::Register(1), fault: MapFault::Overlap }));
    map.step = AddressStep::Register;
    map.check_limits().expect("each address is a register");
}

#[test]
fn what_no_map_may_say_is_refused_with_its_place() {
    let fault = |change: fn(&mut ChipMap)| {
        let mut map = map(vec![number("A", 0, RegisterWidth::One), number("B", 1, RegisterWidth::One)]);
        change(&mut map);
        map.check_limits().expect_err("it is wrong")
    };
    let second = |fault| MapError { place: MapPlace::Register(1), fault };
    assert_eq!(fault(|map| scaled(&mut map.registers[1], |scale| scale.divide = 0)), second(MapFault::DivideByZero));
    assert_eq!(fault(|map| map.registers[1].name = "A".into()), second(MapFault::SameName));
    assert_eq!(fault(|map| map.registers[1].name = "".into()), second(MapFault::NoName));
    assert_eq!(fault(|map| map.registers.clear()), MapError { place: MapPlace::Map, fault: MapFault::Count });
    let outside = fault(|map| {
        let field = ChipField {
            name: "F".into(),
            high: 8,
            low: 8,
            description: "".into(),
            values: Vec::new(),
        };
        map.registers[1].value = ChipValue::Bits(vec![field]);
    });
    assert_eq!(outside, MapError { place: MapPlace::Field(1, 0), fault: MapFault::Bits });
    assert_eq!(
        outside.to_string(),
        "field 1 of register 2: a field lies outside the register or overlaps the one before it"
    );
}

#[test]
fn a_chip_is_told_by_the_bits_that_count() {
    let expect = vec![ExpectedByte { mask: 0xff, value: 0x22 }, ExpectedByte { mask: 0xf0, value: 0x80 }];
    let check = ChipCheck { ask: Vec::new(), from: vec![0x3f], expect };
    assert!(check.is_met(&[0x22, 0x81]), "the revision does not count");
    assert!(!check.is_met(&[0x22, 0x91]));
    assert!(!check.is_met(&[0x22]), "a part of the answer is none");
    assert!(ChipMap::from(&BQ769X2).check.expect("a check").is_met(&[0x95, 0x76]));
}

#[test]
fn the_usual_chips_have_addresses_and_maps_that_exist() {
    for usual in USUAL_CHIPS {
        let (first, last) = usual.addresses;
        assert!((0x08..=0x77).contains(&first) && first <= last && last <= 0x77, "{}", usual.chip);
        assert!(!usual.source.is_empty(), "{}", usual.chip);
        assert!(usual.map.is_none_or(|id| MAPS.iter().any(|map| map.id == id)), "{}", usual.chip);
    }
    assert_eq!(
        chips_at(0x08).map(|usual| usual.chip).collect::<Vec<_>>(),
        ["TI BQ76920", "TI BQ76942", "TI BQ76952"]
    );
    assert_eq!(chips_at(0x09).count(), 0);
}
