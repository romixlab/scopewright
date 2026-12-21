//! An enum carrying a quantity, filled in on the form: the whole number goes as the typed client writes it, in the
//! narrowest type, so firmware built without `i32` reads it (the B135B's `set_termination` refused `I32(120)`).

use crate::{ROLE, bench, model};
use futures_lite::future::block_on;
use sw_fake_device::Termination;
use sw_tree::form::Field;
use sw_tree::{Form, Path, device};
use wire_weaver::by_path::PathOp;
use ww_self::ApiItemKindOwned;
use ww_si::Ohm;

/// Calls `can[0].set_termination(On(text))` through the form and answers what the fake bus holds then.
fn terminate_with(text: Option<&str>) -> Termination {
    let model = model();
    let path = Path::parse("can[0].set_termination", &model).expect("a method");
    let item = model.get_item(&path.ids()).expect("in the model");
    let ApiItemKindOwned::Method { args, .. } = &item.kind else {
        panic!("set_termination is a method");
    };
    let (api, device) = bench(true);
    let mut form = Form::of_args(args, &model).expect("defaults");
    let Field::Choice(choice) = &mut form.fields[0].1 else {
        panic!("termination is a choice");
    };
    choice.choose("On", &model).expect("On is a variant");
    if let (Some(text), Field::Text { text: field, .. }) = (text, &mut choice.fields[0].1) {
        text.clone_into(field);
    }
    let bytes = form.encode(args, &model).expect("the form encodes");
    block_on(device::request(api, ROLE.to_owned(), path.wire(), PathOp::Call(bytes))).expect("the fake answers");
    device.cans()[0].termination()
}

#[test]
fn a_whole_quantity_goes_in_the_narrowest_type() {
    assert_eq!(terminate_with(Some("q!(120 Ω)")), Termination::On(Ohm::base(120u8)));
    assert_eq!(terminate_with(Some("120")), Termination::On(Ohm::base(120u8)));
}

#[test]
fn the_default_quantity_is_a_u8_zero() {
    assert_eq!(terminate_with(None), Termination::On(Ohm::base(0u8)));
}

#[test]
fn arguments_the_device_cannot_read_are_told_in_words() {
    let model = model();
    let path = Path::parse("can[0].set_termination", &model).expect("a method");
    let (api, _device) = bench(true);
    let error = block_on(device::request(api, ROLE.to_owned(), path.wire(), PathOp::Call(vec![0xFF])))
        .expect_err("no termination in one byte");
    let text = error.to_string();
    assert!(text.contains("could not read the arguments"), "{text}");
}

#[test]
fn a_struct_has_a_field_per_field_and_a_quantity_is_one_field() {
    let model = model();
    let path = Path::parse("can[0].configure", &model).expect("a method");
    let item = model.get_item(&path.ids()).expect("in the model");
    let ApiItemKindOwned::Method { args, .. } = &item.kind else {
        panic!("configure is a method");
    };
    let (api, device) = bench(true);
    let mut form = Form::of_args(args, &model).expect("defaults");
    let Field::Group(group) = &mut form.fields[0].1 else {
        panic!("a struct is a group: {:?}", form.fields[0].1);
    };
    let names: Vec<&str> = group.fields.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["termination", "listen_only"]);
    let [(_, Field::Choice(termination)), (_, Field::Bool(listen_only))] = group.fields.as_mut_slice() else {
        panic!("an enum and a bool: {:?}", group.fields);
    };
    termination.choose("On", &model).expect("On is a variant");
    let Field::Text { text, .. } = &mut termination.fields[0].1 else {
        panic!("a quantity is written whole");
    };
    "q!(0.12 kΩ)".clone_into(text);
    *listen_only = true;
    let bytes = form.encode(args, &model).expect("the form encodes");
    block_on(device::request(api, ROLE.to_owned(), path.wire(), PathOp::Call(bytes))).expect("the fake answers");
    assert!(device.cans()[0].listen_only());
    assert!(matches!(device.cans()[0].termination(), Termination::On(ohm) if ohm.to_string() == "0.12 kΩ"));
}
