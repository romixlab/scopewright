//! Paths by name, forms and the walk, on the fake device's model alone.

use crate::model;
use sw_tree::form::Field;
use sw_tree::value::{self, Style};
use sw_tree::{Form, Path, PathError, TraitRef, walk};
use wire_weaver::by_path::item_at;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, TypeOwned};

#[test]
fn a_path_reads_and_writes_as_names() {
    let model = model();
    let threshold = Path::parse("bank[1].threshold", &model).expect("a property of a bank");
    assert_eq!(threshold.wire(), [1, 1, 1]);
    assert_eq!(threshold.named(&model).expect("in the model"), "bank[1].threshold");
    assert_eq!(Path::parse("", &model), Ok(Path::root()));
    assert_eq!(Path::parse("plug.vbus_cycle", &model).map(|p| p.wire()), Ok(vec![0, 0]));

    assert_eq!(Path::parse("nope", &model), Err(PathError::NoItem("nope".to_owned())));
    assert_eq!(Path::parse("plug[0]", &model), Err(PathError::NotArray("plug".to_owned())));
    assert_eq!(Path::parse("bank[x]", &model), Err(PathError::BadIndex("bank[x]".to_owned())));
    assert_eq!(Path::parse("set_mode.x", &model), Err(PathError::NotTrait("x".to_owned())));
}

#[test]
fn a_form_holds_the_defaults_and_takes_what_is_filled_in() {
    let model = model();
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

#[test]
fn an_answer_reads_as_rust_or_debug_and_a_user_error_is_told_apart() {
    let model = model();
    let set_mode = model.root.items.iter().find(|item| item.ident == "set_mode").expect("a method");
    let ApiItemKindOwned::Method { return_ty, .. } = &set_mode.kind else {
        panic!("a method");
    };
    let ty = return_ty.as_ref().expect("it returns its result");
    let ok = value::parse("Ok(Mode::Power)", ty, &model).expect("a result");
    let bytes = value::encode(&ok, ty, &model).expect("a value of its type");
    let shown = value::show(&bytes, Some(ty), &model, Style::Rust).expect("its bytes");
    assert_eq!((shown.text.as_str(), shown.user_error), ("Ok(Mode::Power)", false));
    let debug = value::show(&bytes, Some(ty), &model, Style::Debug).expect("its bytes");
    assert!(debug.text.starts_with("Result(Ok("), "{}", debug.text);

    let err = value::parse("Err(FakeError::ZeroLimit)", ty, &model).expect("a result");
    let bytes = value::encode(&err, ty, &model).expect("a value of its type");
    assert!(value::show(&bytes, Some(ty), &model, Style::Rust).expect("its bytes").user_error);
    assert!(value::show(&[0xFF; 3], Some(ty), &model, Style::Rust).is_err(), "no value of the type");
    assert_eq!(value::show(&[], None, &model, Style::Rust).expect("nothing").text, "done");
    assert_eq!(value::hex(&[0x0A, 0x1B]), "[0A, 1B]");
}

#[test]
fn the_walk_opens_each_known_trait_once_its_array_is_read() {
    let model = model();
    let bank = |t: &TraitRef| t.name == "BankApi";
    let first = walk(&model, &bank, &|_| None).expect("the model holds its traits");
    let arrays = [
        Path::root().item(1),
        Path::root().item(4),
        Path::root().item(6),
        Path::root().item(7),
        Path::root().item(8),
    ];
    assert_eq!(
        first.unread, arrays,
        "the banks, the consoles, the I2C buses, the UARTs and the CAN buses, not yet read"
    );
    assert!(first.open.is_empty());

    let valid = [0, 1];
    let second = walk(&model, &bank, &|path| (path == &Path::root().item(1)).then_some(&valid[..])).expect("as before");
    let opened: Vec<String> = second.open.iter().map(|(path, _)| path.named(&model).expect("in the model")).collect();
    assert_eq!(opened, ["bank[0]", "bank[1]"]);
    assert_eq!(second.unread, arrays[1..], "the consoles, the I2C buses, the UARTs and the CAN buses, not yet read");
    assert_eq!(second.open[0].1.krate, "sw_fake_device");

    let none = walk(&model, &|_| false, &|_| Some(&valid[..])).expect("as before");
    assert!(none.open.is_empty() && none.unread.is_empty(), "known traits only");
}

#[test]
fn a_known_root_opens_as_the_whole_device() {
    let model = model();
    let root = walk(&model, &|t: &TraitRef| t.name == "FakePortwrightApi", &|_| None).expect("in the model");
    let opened: Vec<String> = root.open.iter().map(|(path, _)| path.named(&model).expect("in the model")).collect();
    assert_eq!(opened, [""], "the root, and nothing walked into");
    assert!(root.unread.is_empty());
}

#[test]
fn a_hole_closes_only_its_own_branch() {
    let mut model = (*model()).clone();
    sw_fake_device::leave_out(&mut model, "bank");
    let bank = Path::parse("bank[1]", &model).expect("a path may end at a hole");
    assert_eq!(bank.named(&model).expect("in the model"), "bank[1]");
    assert!(Path::parse("plug.vbus_cycle", &model).is_ok(), "the rest is there");
    let inside = Path::parse("bank[1].threshold", &model).expect_err("nothing is known inside").to_string();
    assert!(inside.contains("does not know the definition of acme_api::BankApi of acme_api 0.3.1"), "{inside}");

    let is_known = |name: &TraitRef| name.name == "PlugApi" || name.name == "BankApi";
    let found = walk(&model, &is_known, &|_| None).expect("a hole is passed over");
    assert_eq!(found.open.iter().map(|(_, name)| name.name.as_str()).collect::<Vec<_>>(), ["PlugApi"]);
}

/// The type of the items of the sink, or of the value of the property, at `path`.
fn type_at(model: &ApiBundleOwned, path: &str) -> TypeOwned {
    let path = Path::parse(path, model).expect("an item of the fake device");
    match &item_at(model, &path.wire()).expect("in the model").kind {
        ApiItemKindOwned::FlowSink { ty, .. } | ApiItemKindOwned::Stream { ty, is_up: false } | ApiItemKindOwned::Property { ty, .. } => {
            ty.clone()
        }
        other => panic!("neither a sink nor a property: {other:?}"),
    }
}

#[test]
fn an_item_of_a_sink_of_bytes_has_no_length_behind_it() {
    let model = model();
    let ty = type_at(&model, "uart[1].tx");
    let parsed = |text: &str| value::parse(text, &ty, &model).expect("bytes");
    let item = |text: &str| value::encode_item(&parsed(text), &ty, &model);
    assert_eq!(item("0x68656c6c6f0a").expect("it fits"), b"hello\n");
    assert_eq!(item("[]").expect("no bytes fit"), b"");
    assert_eq!(item("[7; 256]").expect("the most the sink takes"), [7; 256]);
    assert!(item("[7; 257]").is_err(), "one byte more than the sink takes");
    assert_eq!(value::encode(&parsed("0x6869"), &ty, &model).expect("it fits"), b"hi\x02", "a write has the length");
}

#[test]
fn an_item_that_is_no_bytes_is_encoded_as_a_write() {
    let model = model();
    let ty = type_at(&model, "bank[0].threshold");
    let number = value::parse("700", &ty, &model).expect("a number");
    let written = value::encode(&number, &ty, &model).expect("it fits");
    assert_eq!(value::encode_item(&number, &ty, &model).expect("it fits"), written);
}
