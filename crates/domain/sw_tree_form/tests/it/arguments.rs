//! The form of a method's arguments, on the fake device's model.

use sw_fake_device::FakePortwright;
use sw_tree::value;
use sw_tree_form::{Field, Form};
use wire_weaver::by_path::ByPath as _;
use ww_self::ApiItemKindOwned;

#[test]
fn a_form_holds_the_defaults_and_takes_what_is_filled_in() {
    let model = FakePortwright::new().api().expect("the fake device has a model");
    let set_mode = model.root.items.iter().find(|item| item.ident == "set_mode").expect("a method of the root");
    let ApiItemKindOwned::Method { args, .. } = &set_mode.kind else {
        panic!("set_mode is a method");
    };
    let mut form = Form::of_args(args, &model).expect("each argument has a default");
    let [(mode, Field::Choice(choice)), (limit, maybe @ Field::Maybe { .. })] = form.fields.as_mut_slice() else {
        panic!("a choice of the mode and an optional limit: {:?}", form.fields);
    };
    assert_eq!((mode.as_str(), limit.as_str()), ("mode", "limit"));
    assert_eq!(choice.variants().collect::<Vec<_>>(), ["Off", "Power", "Data"]);
    assert_eq!(choice.variant, "Off", "the first variant");
    choice.choose("Data", &model).expect("a variant of Mode");
    maybe.set_some(true, &model).expect("u16 has a default");
    let Field::Maybe { inner: Some(inner), .. } = maybe else {
        panic!("switched on");
    };
    let Field::Text { text, .. } = inner.as_mut() else {
        panic!("a number is text");
    };
    assert_eq!(text, "0");
    *text = "500".to_owned();

    let ApiItemKindOwned::Method { args, .. } = &set_mode.kind else {
        panic!("set_mode is a method");
    };
    let filled = form.fields[1].1.value(&model).expect("a number");
    assert_eq!(value::text_of(&filled, &args[1].ty, &model).expect("an expression"), "Some(500)");
    assert!(form.encode(args, &model).is_ok_and(|bytes| !bytes.is_empty()));
    assert_eq!(form.text(args, &model).expect("each field holds a value"), "mode: Mode::Data, limit: Some(500)");

    let Field::Maybe { inner: Some(inner), .. } = &mut form.fields[1].1 else {
        panic!("still on");
    };
    let Field::Text { text, .. } = inner.as_mut() else {
        panic!("a number is text");
    };
    *text = "-1".to_owned();
    let refused = form.encode(args, &model).expect_err("no u16");
    assert!(refused.to_string().contains("u16"), "{refused}");
}
