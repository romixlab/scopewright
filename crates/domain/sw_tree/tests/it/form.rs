//! What a form takes from the model of a module it has never seen: names, texts, units, ranges and defaults, and the
//! limits of a model from outside.

use eventfull_module_trial_api::SETTINGS_MODEL;
use sw_tree::form::{DEPTH_MAX, DOCS_MAX, FIELDS_MAX, Hint, NAME_MAX, docs, label, words};
use sw_tree::{Field, Group};
use wire_weaver::shrink_wrap::UNib32;
use ww_self::{ApiBundleOwned, FieldsOwned, ItemStructOwned, Length, TypeLocationOwned, TypeOwned, ValueOwned};

/// The settings of the trial module and the model they are read with.
fn trial() -> (Group, ApiBundleOwned) {
    Group::described(SETTINGS_MODEL).expect("the model of the trial module's settings has a form")
}

/// The field `name` of `group`.
fn field(group: &Group, name: &str) -> Field {
    let (_, field) = group.fields.iter().find(|(field, _)| field == name).expect("a field of the settings");
    field.clone()
}

/// The struct the model `bundle` describes.
fn described(bundle: &mut ApiBundleOwned) -> &mut ItemStructOwned {
    let named = bundle.types.iter_mut().find_map(|location| match location {
        TypeLocationOwned::InLine { ty: TypeOwned::Struct(item), .. } if item.ident.starts_with("TrialSettings") => Some(item),
        _ => None,
    });
    named.expect("the model holds the struct it describes")
}

/// Why the model of the trial module, changed by `change`, has no form.
fn refused(change: impl FnOnce(&mut ApiBundleOwned)) -> String {
    let mut bundle = ww_self::snapshot::decode(SETTINGS_MODEL).expect("the model reads");
    change(&mut bundle);
    let bytes = ww_self::snapshot::encode(&bundle).expect("the changed model has bytes");
    Group::described(&bytes).expect_err("the model is past a limit").to_string()
}

#[test]
fn a_name_reads_as_words() {
    assert_eq!(words("decimal_mark"), "Decimal mark");
    assert_eq!(words("r#type"), "Type");
    assert_eq!(words("units"), "Units");
    assert_eq!(words(""), "");
}

#[test]
fn a_variant_reads_as_words_and_abbreviations() {
    let names = ["Lf", "CrLf", "Comma", "Off", "NoParity", "UsbTcp", "LF", "PhaseA", "Utf8"];
    let labels = ["LF", "CRLF", "Comma", "Off", "No parity", "Usb TCP", "LF", "Phase A", "Utf8"];
    assert_eq!(names.map(label), labels);
    let (group, model) = trial();
    assert_eq!(field(&group, "ending").brief(&model), "LF");
}

#[test]
fn a_text_with_a_limit_says_it() {
    let mut bundle = ww_self::snapshot::decode(SETTINGS_MODEL).expect("the model reads");
    let FieldsOwned::Named(fields) = &mut described(&mut bundle).fields else {
        panic!("the settings have names")
    };
    fields.first_mut().expect("a field").ty = TypeOwned::MaxLen {
        max_len: Length::Fixed(UNib32(4)),
        ty: Box::new(TypeOwned::String),
    };
    let bytes = ww_self::snapshot::encode(&bundle).expect("the changed model has bytes");
    let (group, _) = Group::described(&bytes).expect("a text with a limit has a form");
    let Field::Text { hint, .. } = field(&group, "separator") else {
        panic!("a text is written")
    };
    assert_eq!(hint.range, "up to 4 bytes");
}

#[test]
fn a_doc_comment_reads_as_paragraphs() {
    let lines = [" How a time", " is written.", "", " - as a date", " - as ticks\u{202e}"].map(ToOwned::to_owned);
    assert_eq!(docs(&lines), "How a time is written.\n\n- as a date\n- as ticks");
}

#[test]
fn the_fields_of_an_unknown_module_have_names_and_texts() {
    let (group, _) = trial();
    let names: Vec<String> = group.fields.iter().map(|(name, _)| words(name)).collect();
    assert_eq!(names, ["Separator", "Digits", "Header", "Ending", "Pause"]);
    let texts: Vec<String> = group.defs().map(|(_, docs)| docs).collect();
    assert_eq!(texts.first().map(String::as_str), Some("What stands between two values."));
    let Field::Choice(ending) = field(&group, "ending") else {
        panic!("an enum is a choice")
    };
    let about: Vec<String> = ending.item.variants.iter().map(|variant| docs(&variant.docs)).collect();
    assert_eq!(about, ["A line feed.", "A carriage return and a line feed."]);
}

#[test]
fn a_number_says_its_unit_and_its_range() {
    let (group, model) = trial();
    let Field::Text { hint, .. } = field(&group, "pause") else {
        panic!("a quantity is written whole")
    };
    assert_eq!(hint, Hint { unit: "s".to_owned(), range: String::new() });
    let mut digits = field(&group, "digits");
    digits.set_some(true, &model).expect("a number has a default");
    let Field::Maybe { inner: Some(inner), .. } = digits else {
        panic!("it was switched on")
    };
    let Field::Text { hint, .. } = *inner else {
        panic!("a number is a text")
    };
    assert_eq!(hint.range, "0 to 255");
}

#[test]
fn a_text_is_written_without_the_signs_of_rust() {
    let (group, model) = trial();
    let mut pause = field(&group, "pause");
    pause.set_plain("5 ms", &model);
    assert_eq!(pause.plain(&model).as_deref(), Some("5 ms"));
    assert!(pause.value(&model).is_ok(), "a number with a unit is a value");
    pause.set_plain("5 V", &model);
    assert_eq!(pause.plain(&model).as_deref(), Some("5 V"), "what is no value stays as it was written");
    assert!(pause.value(&model).is_err(), "volts are no time");
    let mut separator = field(&group, "separator");
    separator.set_plain("a \"b\"", &model);
    assert_eq!(separator.plain(&model).as_deref(), Some("a \"b\""));
    assert_eq!(separator.value(&model).ok(), Some(ValueOwned::String("a \"b\"".to_owned())));
}

#[test]
fn a_field_goes_back_to_its_default() {
    let (group, model) = trial();
    for (name, default) in &group.fields {
        let mut changed = default.clone();
        match &mut changed {
            Field::Bool(on) => *on = true,
            Field::Choice(choice) => choice.choose("CrLf", &model).expect("a variant of the enum"),
            Field::Maybe { .. } => changed.set_some(true, &model).expect("a number has a default"),
            Field::Text { .. } if name == "pause" => changed.set_plain("5 ms", &model),
            Field::Text { .. } => changed.set_plain(";", &model),
            Field::Group(_) => panic!("the settings hold no struct"),
        }
        assert_ne!(&changed, default, "{name} was changed");
        assert_eq!(&changed.initial(&model).expect("a default"), default, "{name}");
    }
}

#[test]
fn a_field_holds_the_value_it_is_given() {
    let (group, model) = trial();
    let given = ValueOwned::Option(Some(Box::new(field(&group, "header").value(&model).expect("a bool"))));
    let some_bool = TypeOwned::Option { some_ty: Box::new(TypeOwned::Bool) };
    let made = Field::of_value(&given, &some_bool, &model).expect("a value of its type");
    assert_eq!(made.brief(&model), "off");
    assert_eq!(made.value(&model).ok(), Some(given));
    assert!(Field::of_value(&ValueOwned::Bool(true), &TypeOwned::String, &model).is_err(), "a bool is no text");
}

#[test]
fn a_model_past_a_limit_gives_the_reason() {
    let fields = |change: fn(&mut Vec<ww_self::FieldOwned>)| {
        refused(|bundle| match &mut described(bundle).fields {
            FieldsOwned::Named(fields) => change(fields),
            _ => panic!("the settings have names"),
        })
    };
    let many = fields(|fields| {
        let first = fields.first().expect("a field").clone();
        fields.extend((0..FIELDS_MAX).map(|at| {
            let mut field = first.clone();
            field.ident = Some(format!("field_{at}"));
            field
        }));
    });
    assert!(many.contains("more than 256 fields"), "{many}");
    let long = fields(|fields| fields.first_mut().expect("a field").ident = Some("a".repeat(NAME_MAX + 1)));
    assert!(long.contains("a name longer than 128 bytes"), "{long}");
    let told = fields(|fields| fields.first_mut().expect("a field").docs = vec!["a".repeat(DOCS_MAX + 1)]);
    assert!(told.contains("longer than 8192 bytes"), "{told}");
    let hidden = fields(|fields| fields.first_mut().expect("a field").ident = Some("a\u{202e}b".to_owned()));
    assert!(hidden.contains("hidden characters"), "{hidden}");
}

#[test]
fn a_model_nested_too_deep_gives_the_reason() {
    let why = refused(|bundle| {
        let plain = described(bundle).clone();
        let mut inner = TypeOwned::Bool;
        for at in 0..=DEPTH_MAX {
            let mut item = plain.clone();
            item.ident = format!("Level{at}");
            let FieldsOwned::Named(fields) = &mut item.fields else {
                panic!("the settings have names")
            };
            fields.truncate(1);
            fields.first_mut().expect("a field").ty = inner;
            let type_idx = u32::try_from(bundle.types.len()).expect("a small model");
            bundle.types.push(TypeLocationOwned::InLine { ty: TypeOwned::Struct(item), crate_idx: UNib32(0) });
            inner = TypeOwned::OutOfLine { type_idx: UNib32(type_idx) };
        }
        let FieldsOwned::Named(fields) = &mut described(bundle).fields else {
            panic!("the settings have names")
        };
        fields.first_mut().expect("a field").ty = inner;
    });
    assert!(why.contains("nested more than 16 deep"), "{why}");
}

#[test]
fn bytes_that_are_no_model_give_the_reason() {
    assert!(Group::described(&[0xff; 8]).is_err(), "eight bytes are no model");
}
