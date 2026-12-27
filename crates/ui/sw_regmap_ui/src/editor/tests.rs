//! The editor without its drawing: what it asks for, and what it makes of each answer.

use super::{Reach, RegisterEditor, RegisterRequest};
use std::sync::Arc;
use sw_regmap::{
    Access, AddressStep, AddressWidth, BQ769X2, ByteOrder, ChipField, ChipMap, ChipRegister, ChipScale, ChipValue, RegisterGroup,
    RegisterWidth,
};
use ve_device::State;

/// The battery monitor of the app's maps.
fn monitor() -> RegisterEditor {
    RegisterEditor::new(Arc::new(ChipMap::from(&BQ769X2)))
}

/// The register at `address` of the editor's map.
fn register(editor: &RegisterEditor, address: u16) -> ChipRegister {
    editor.map().register(address).expect("a register of the map").clone()
}

/// Reads the register at `address`, which answers `data`.
fn read(editor: &mut RegisterEditor, address: u16, data: &[u8]) {
    editor.read(&register(editor, address));
    let request = editor.take_request().expect("a read");
    editor.answered(request.ticket, Ok(data.to_vec()));
}

/// A number at `address`, `width` wide and `order` on the bus, that a host may write.
fn number(address: u16, width: RegisterWidth, order: ByteOrder) -> ChipRegister {
    let scale = ChipScale {
        signed: false,
        times: 1,
        divide: 1,
        plus: 0,
        decimals: 0,
        unit: "".into(),
    };
    ChipRegister {
        name: format!("R{address}").into(),
        address,
        width,
        order,
        access: Access::ReadWrite,
        description: "A number".into(),
        value: ChipValue::Number(scale),
    }
}

/// A chip of `registers`, whose next address stands for `step`.
fn chip(registers: Vec<ChipRegister>, step: AddressStep) -> ChipMap {
    let map = ChipMap {
        id: "made-up".into(),
        chip: "Made up".into(),
        description: "A chip for tests".into(),
        address: None,
        register_address: AddressWidth::One,
        step,
        check: None,
        registers,
        groups: Vec::new(),
    };
    map.check_limits().expect("a map the app takes");
    map
}

/// What the editor asks for from its next request on, each answered with zeros.
fn all_requests(editor: &mut RegisterEditor) -> Vec<(Vec<u8>, Option<usize>)> {
    let mut asked = Vec::new();
    while let Some(RegisterRequest { ticket, write, read }) = editor.take_request() {
        editor.answered(ticket, Ok(vec![0; read.unwrap_or(0)]));
        asked.push((write, read));
    }
    asked
}

#[test]
fn it_starts_without_a_register_and_asks_for_nothing() {
    let mut editor = monitor();
    assert_eq!(editor.picked(), None);
    assert_eq!(editor.take_request(), None);
    assert_eq!(editor.left(), 0);
    let cell = register(&editor, 0x14);
    editor.pick(&cell);
    assert_eq!(editor.picked(), Some(&cell));
    assert_eq!(editor.take_request(), None, "a pick reads nothing");
}

#[test]
fn a_read_shows_its_value_only_once_answered() {
    let mut editor = monitor();
    let cell = register(&editor, 0x14);
    assert!(matches!(editor.value_state(&cell), State::Unread(_)));
    editor.read(&cell);
    let request = editor.take_request().expect("a read");
    assert_eq!((request.write, request.read), (vec![0x14], Some(2)));
    assert!(matches!(editor.value_state(&cell), State::Busy { .. }));
    assert_eq!(editor.raw(&cell), None);
    editor.answered(request.ticket, Ok(vec![0x74, 0x0e]));
    assert_eq!(editor.raw(&cell), Some(0x0e74));
    assert_eq!(editor.value_state(&cell), State::Ready);
}

#[test]
fn one_request_is_under_way_at_a_time() {
    let mut editor = monitor();
    editor.read_all();
    editor.read_all();
    assert_eq!(editor.left(), BQ769X2.registers.len(), "each register waits once");
    let first = editor.take_request().expect("the first");
    assert_eq!(editor.take_request(), None);
    assert_eq!(editor.left(), BQ769X2.registers.len(), "what is under way counts as well");
    editor.answered(first.ticket, Ok(vec![0; first.read.expect("a read")]));
    assert!(editor.take_request().is_some());
}

#[test]
fn every_width_and_order_is_read_and_written_as_the_chip_has_it() {
    let widths = [
        (RegisterWidth::One, 0x12, vec![0x12]),
        (RegisterWidth::Two, 0x1234, vec![0x12, 0x34]),
        (RegisterWidth::Three, 0x12_3456, vec![0x12, 0x34, 0x56]),
        (RegisterWidth::Four, 0x1234_5678, vec![0x12, 0x34, 0x56, 0x78]),
    ];
    for (width, value, high_first) in widths {
        let low_first: Vec<u8> = high_first.iter().rev().copied().collect();
        for (order, data) in [(ByteOrder::HighFirst, high_first), (ByteOrder::LowFirst, low_first)] {
            let one = number(0x10, width, order);
            let mut editor = RegisterEditor::new(Arc::new(chip(vec![one.clone()], AddressStep::Byte)));
            read(&mut editor, 0x10, &data);
            assert_eq!(editor.raw(&one), Some(value), "{width:?} {order:?}");
            editor.write(&one, value);
            let write = editor.take_request().expect("the write");
            assert_eq!(write.write, [&[0x10][..], &data].concat(), "{width:?} {order:?}");
            assert_eq!(write.read, None);
        }
    }
}

#[test]
fn a_register_address_of_two_bytes_goes_out_high_byte_first() {
    let mut map = chip(vec![number(0x01, RegisterWidth::One, ByteOrder::HighFirst)], AddressStep::Byte);
    map.register_address = AddressWidth::Two;
    map.registers.push(number(0x1234, RegisterWidth::One, ByteOrder::HighFirst));
    let mut editor = RegisterEditor::new(Arc::new(map));
    editor.read_all();
    assert_eq!(all_requests(&mut editor), [(vec![0x00, 0x01], Some(1)), (vec![0x12, 0x34], Some(1))]);
}

#[test]
fn neighbours_go_out_as_one_read_and_a_gap_ends_it() {
    let (one, two) = (RegisterWidth::One, RegisterWidth::Two);
    let registers = |second, third| {
        vec![
            number(0, two, ByteOrder::HighFirst),
            number(second, two, ByteOrder::HighFirst),
            number(third, one, ByteOrder::HighFirst),
        ]
    };

    let mut by_byte = RegisterEditor::new(Arc::new(chip(registers(2, 5), AddressStep::Byte)));
    by_byte.read_all();
    assert_eq!(all_requests(&mut by_byte), [(vec![0], Some(4)), (vec![5], Some(1))], "4 belongs to no register");
}

#[test]
fn neighbours_are_read_alone_where_the_next_address_is_the_next_register() {
    let registers = (0..3).map(|address| number(address, RegisterWidth::Two, ByteOrder::HighFirst)).collect();
    let mut editor = RegisterEditor::new(Arc::new(chip(registers, AddressStep::Register)));
    editor.read_all();
    let alone = [(vec![0], Some(2)), (vec![1], Some(2)), (vec![2], Some(2))];
    assert_eq!(all_requests(&mut editor), alone, "a chip that stays at its register would answer a run wrongly");
}

#[test]
fn a_run_gives_each_register_its_own_bytes() {
    let registers = vec![
        number(0, RegisterWidth::Two, ByteOrder::HighFirst),
        number(2, RegisterWidth::One, ByteOrder::HighFirst),
    ];
    let mut editor = RegisterEditor::new(Arc::new(chip(registers.clone(), AddressStep::Byte)));
    editor.read_all();
    let request = editor.take_request().expect("the run");
    editor.answered(request.ticket, Ok(vec![0x12, 0x34, 0x56]));
    let values: Vec<_> = registers.iter().map(|register| editor.raw(register)).collect();
    assert_eq!(values, [Some(0x1234), Some(0x56)]);
}

#[test]
fn a_run_is_no_longer_than_an_adapter_takes() {
    let registers = (0..40).map(|address| number(address, RegisterWidth::One, ByteOrder::HighFirst)).collect();
    let mut editor = RegisterEditor::new(Arc::new(chip(registers, AddressStep::Byte)));
    editor.read_all();
    assert_eq!(all_requests(&mut editor), [(vec![0], Some(32)), (vec![32], Some(8))]);
}

#[test]
fn a_run_the_chip_refuses_is_read_register_by_register() {
    let registers = vec![
        number(0, RegisterWidth::One, ByteOrder::HighFirst),
        number(1, RegisterWidth::One, ByteOrder::HighFirst),
    ];
    let mut editor = RegisterEditor::new(Arc::new(chip(registers.clone(), AddressStep::Byte)));
    let answers: [Result<Vec<u8>, String>; 2] = [Err("NACK on byte 1".to_owned()), Ok(vec![1, 2, 3])];
    for wrong in answers {
        editor.read_all();
        let run = editor.take_request().expect("the run");
        assert_eq!(run.read, Some(2));
        editor.answered(run.ticket, wrong);
        assert_eq!(editor.left(), 2, "both are still wanted");
        let first = editor.take_request().expect("the first alone");
        assert_eq!((first.write, first.read), (vec![0], Some(1)));
        editor.answered(first.ticket, Ok(vec![7]));
        let second = editor.take_request().expect("the second alone");
        assert_eq!((second.write, second.read), (vec![1], Some(1)));
        editor.answered(second.ticket, Err("NACK on byte 1".to_owned()));
        assert_eq!(editor.raw(&registers[0]), Some(7));
        assert_eq!(editor.refused(&registers[1]), Some("not read: NACK on byte 1"));
        assert_eq!(editor.left(), 0);
    }
}

#[test]
fn a_write_is_read_back_before_it_shows() {
    let mut editor = monitor();
    let enable = register(&editor, 0x66);
    read(&mut editor, 0x66, &[0x00, 0xf8]);
    editor.write(&enable, 0xf804);
    let write = editor.take_request().expect("the write");
    assert_eq!((write.write, write.read), (vec![0x66, 0x04, 0xf8], None));
    editor.answered(write.ticket, Ok(Vec::new()));
    assert_eq!(editor.raw(&enable), Some(0xf800), "the chip has not said the new value");
    let back = editor.take_request().expect("the read back");
    assert_eq!((back.write, back.read), (vec![0x66], Some(2)));
    editor.answered(back.ticket, Ok(vec![0x04, 0xf8]));
    assert_eq!(editor.raw(&enable), Some(0xf804));
}

#[test]
fn a_refused_write_keeps_the_change_and_says_why() {
    let mut editor = monitor();
    let enable = register(&editor, 0x66);
    read(&mut editor, 0x66, &[0x00, 0xf8]);
    editor.pick(&enable);
    editor.edit(Some(4));
    editor.write(&enable, 4);
    let write = editor.take_request().expect("the write");
    editor.answered(write.ticket, Err("NACK on byte 1".to_owned()));
    assert_eq!(editor.refused(&enable), Some("not written: NACK on byte 1"));
    assert_eq!(editor.draft, Some(4));
    assert_eq!(editor.take_request(), None, "nothing to read back");
    assert_eq!(editor.write_state(&enable), State::not_now("Read the register first"));
}

#[test]
fn a_request_without_an_answer_fails() {
    let mut editor = monitor();
    let cell = register(&editor, 0x14);
    editor.read(&cell);
    assert!(editor.take_request().is_some());
    editor.lost();
    assert_eq!(editor.refused(&cell), Some("not read: no answer came"));
    assert_eq!(editor.left(), 0);
}

#[test]
fn a_run_without_an_answer_fails_whole_and_is_not_sent_again() {
    let registers = vec![
        number(0, RegisterWidth::One, ByteOrder::HighFirst),
        number(1, RegisterWidth::One, ByteOrder::HighFirst),
    ];
    let mut editor = RegisterEditor::new(Arc::new(chip(registers.clone(), AddressStep::Byte)));
    editor.read_all();
    assert!(editor.take_request().is_some());
    editor.lost();
    assert!(registers.iter().all(|register| editor.refused(register) == Some("not read: no answer came")));
    assert_eq!(editor.take_request(), None);
}

#[test]
fn a_bus_that_left_keeps_the_values_grey_until_read_again() {
    let mut editor = monitor();
    let cell = register(&editor, 0x14);
    read(&mut editor, 0x14, &[0x74, 0x0e]);
    editor.read_all();
    editor.set_reach(Reach::Gone("No device is connected".to_owned()));
    assert_eq!(editor.left(), 0, "nothing waits for a bus that is away");
    assert_eq!(editor.value_state(&cell), State::gone("No device is connected"));
    editor.set_reach(Reach::Ready);
    assert!(matches!(editor.value_state(&cell), State::Gone(_)), "the chip may have restarted");
    read(&mut editor, 0x14, &[0x75, 0x0e]);
    assert_eq!(editor.value_state(&cell), State::Ready);
}

#[test]
fn an_answer_for_the_chip_before_is_dropped() {
    let mut editor = monitor();
    let cell = register(&editor, 0x14);
    editor.read(&cell);
    let request = editor.take_request().expect("a read");
    editor.forget();
    editor.answered(request.ticket, Ok(vec![0x74, 0x0e]));
    assert_eq!(editor.raw(&cell), None);
}

#[test]
fn a_change_is_marked_and_taken_back() {
    let mut editor = monitor();
    let enable = register(&editor, 0x66);
    editor.pick(&enable);
    read(&mut editor, 0x66, &[0x00, 0xf8]);
    assert_eq!(editor.take_back_state(&enable), State::not_now("Nothing was changed"));
    editor.flip(&enable, 0x0004);
    assert_eq!((editor.changed(&enable), editor.after(&enable)), (0x0004, Some(0xf804)));
    assert_eq!(editor.write_state(&enable), State::Ready);
    editor.edit(None);
    assert_eq!((editor.changed(&enable), editor.after(&enable)), (0, Some(0xf800)));
    editor.flip(&enable, 0x0004);
    editor.flip(&enable, 0x0004);
    assert_eq!(editor.write_state(&enable), State::not_now("Change the value first"), "two clicks change nothing");
}

#[test]
fn a_reserved_bit_does_not_change() {
    let mut editor = monitor();
    let enable = register(&editor, 0x66);
    editor.pick(&enable);
    read(&mut editor, 0x66, &[0x00, 0xf8]);
    assert_eq!(enable.known_bits() & 0x0100, 0, "bit 8 is reserved");
    editor.flip(&enable, 0x0100);
    assert_eq!(editor.changed(&enable), 0);
}

#[test]
fn bits_to_clear_start_from_none() {
    let mut editor = monitor();
    let status = register(&editor, 0x62);
    editor.pick(&status);
    read(&mut editor, 0x62, &[0x82, 0x00]);
    assert_eq!(editor.start(&status), Some(0));
    assert_eq!(editor.write_state(&status), State::not_now("Click the bits to clear first"));
    editor.edit(Some(0x80));
    assert_eq!(editor.write_state(&status), State::Ready);
    assert_eq!(editor.after(&status), Some(0x02), "a written 1 clears its bit");
    assert!(matches!(editor.write_state(&register(&editor, 0x14)), State::NotNow(_)), "only read");
}

#[test]
fn a_register_in_no_group_has_its_place_in_the_list() {
    let flag = ChipField {
        name: "ON".into(),
        high: 0,
        low: 0,
        description: "It is on".into(),
        values: Vec::new(),
    };
    let mut mode = number(8, RegisterWidth::One, ByteOrder::HighFirst);
    mode.value = ChipValue::Bits(vec![flag]);
    let mut map = chip(vec![number(0, RegisterWidth::Two, ByteOrder::HighFirst), mode], AddressStep::Byte);
    let stretch = |name: &'static str, first, last| RegisterGroup { name: name.into(), stretches: vec![(first, last)] };
    map.groups = vec![stretch("Readings", 0, 3), stretch("Nothing yet", 32, 40)];
    let editor = RegisterEditor::new(Arc::new(map));
    let shelves: Vec<_> = editor.shelves.iter().map(|shelf| (&*shelf.title, &*shelf.places)).collect();
    assert_eq!(shelves, [("Readings", &[0][..]), ("In no group", &[1][..])]);
}

#[test]
fn a_group_is_folded_until_something_of_it_was_read_or_picked() {
    let mut editor = monitor();
    let cell = register(&editor, 0x14);
    let of = |editor: &RegisterEditor, address: u16| {
        let holds = |shelf: &super::Shelf| shelf.places.iter().any(|&place| editor.map().registers[place].address == address);
        editor.shelves.iter().position(holds).expect("in a group")
    };
    let (cells, alarm) = (of(&editor, 0x14), of(&editor, 0x66));
    assert!(!editor.is_open(cells) && !editor.is_open(alarm), "nothing was read");
    read(&mut editor, 0x14, &[0x74, 0x0e]);
    assert!(editor.is_open(cells) && !editor.is_open(alarm));
    editor.set_open(cells, false);
    editor.pick(&cell);
    assert!(!editor.is_open(cells), "the person's own choice holds");
    editor.filter = "alarm".to_owned();
    assert!(editor.is_open(cells) && editor.is_open(alarm), "a filter looks into every group");

    let one = chip(vec![number(0, RegisterWidth::One, ByteOrder::HighFirst)], AddressStep::Byte);
    assert!(RegisterEditor::new(Arc::new(one)).is_open(0), "a chip with one group has nothing to fold");
}
