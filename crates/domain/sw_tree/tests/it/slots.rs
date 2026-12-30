//! The mount slots of a device found in its API, with what is left out named (DEV-40).

use futures_lite::future::block_on;
use sw_fake_box::FakeBox;
use sw_fake_device::FakePortwright;
use sw_tree::slots::{DeviceSlots, LEFT_OUT_MAX, SLOT_NAME_MAX, SLOTS_MAX, device_slots};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use ww_self::ApiItemOwned;

/// The slots of `device`, its names read from it.
fn slots_of(device: &dyn ByPath) -> DeviceSlots {
    let model = device.api().expect("the fake has a model");
    let read = |path: Vec<u32>| async move {
        match device.request(&CallContext::local(), &path, PathOp::Read).await {
            Ok(PathAnswer::Bytes(bytes)) => Ok(bytes),
            Ok(_) => Err("not a value".to_owned()),
            Err(error) => Err(error.to_string()),
        }
    };
    block_on(device_slots(&model, read))
}

/// A box with a slot more for each of `names`, as `hub` is one.
fn with_slots(names: impl IntoIterator<Item = String>) -> FakeBox {
    FakeBox::with_model(|model| {
        let hub: ApiItemOwned = model.root.items.iter().find(|item| item.ident == "hub").expect("a slot").clone();
        for (name, id) in names.into_iter().zip(100..) {
            let mut slot = hub.clone();
            slot.ident = name;
            slot.id.0 = id;
            model.root.items.push(slot);
        }
    })
}

#[test]
fn a_slot_has_its_name_and_one_of_an_array_the_devices() {
    let device = FakeBox::new();
    let found = slots_of(&device);
    let names: Vec<_> = found.places.iter().map(|place| place.name.as_str()).collect();
    assert_eq!(names, ["hub", "ext.left", "ext.right"]);
    let paths: Vec<_> = found.places.iter().map(|place| place.path.clone()).collect();
    let served: Vec<_> = device.slots().into_iter().map(|(path, _)| path).collect();
    assert_eq!(paths, served);
    assert!(found.left_out.is_empty(), "{found:?}");
}

#[test]
fn a_device_without_slots_is_asked_nothing() {
    let model = FakePortwright::new().api().expect("the fake has a model");
    let read = |path: Vec<u32>| async move { Err(format!("asked for {path:?}")) };
    assert_eq!(block_on(device_slots(&model, read)), DeviceSlots::default());
}

#[test]
fn slots_past_the_limit_are_named_and_the_rest_counted() {
    let more = SLOTS_MAX + LEFT_OUT_MAX + 1;
    let found = slots_of(&with_slots((0..more).map(|at| format!("more{at}"))));
    assert_eq!(found.places.len(), SLOTS_MAX);
    assert_eq!(found.left_out.len(), LEFT_OUT_MAX);
    // the three of the box count as well
    let untold = u64::try_from(more + 3 - SLOTS_MAX - LEFT_OUT_MAX).expect("small");
    assert_eq!(found.untold.get(), untold);
    assert!(found.left_out[0].why.contains("at most"), "{:?}", found.left_out[0]);
}

#[test]
fn a_name_that_cannot_stand_in_a_path_is_left_out() {
    let long = "x".repeat(SLOT_NAME_MAX + 1);
    let found = slots_of(&with_slots([long, "a b".to_owned(), "hub".to_owned()]));
    assert_eq!(found.places.len(), 3, "those of the box: {found:?}");
    let whys: Vec<_> = found.left_out.iter().map(|slot| slot.why.as_str()).collect();
    assert_eq!(whys.len(), 3, "{whys:?}");
    assert!(whys[0].contains("longer than"), "{whys:?}");
    assert!(whys[1].contains("other signs"), "{whys:?}");
    assert!(whys[2].contains("same name"), "{whys:?}");
    assert!(found.left_out[0].name.len() <= SLOT_NAME_MAX);
}
