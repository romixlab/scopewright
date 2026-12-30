//! The roles: binding, pins, labels, and how roles find their devices again; the streams of a device; and the port to
//! a real hub.

mod armed;
mod demo;
mod kept;
mod listen;
mod older;
mod one_stream;
mod page;
mod shared;
mod slots;
mod sound;
mod stream_readings;
mod streams;
mod ww_hub;

use sw_devices::{Bound, Found, Presence, ROLES_MAX, Roles, RolesError, Wanted};

fn portwright(serial: &str) -> Found {
    Found {
        key: format!("usb:1209:0001:{serial}"),
        product: "portwright".to_owned(),
        short_name: Some("pw".to_owned()),
        board: None,
        serial: serial.to_owned(),
        api: None,
        presence: Presence::Present,
        location: None,
        firmware: None,
        route: None,
        holder: None,
    }
}

fn key(serial: &str) -> String {
    format!("usb:1209:0001:{serial}")
}

fn device_of(roles: &Roles, role: &str) -> Option<String> {
    roles.device(role).ok().map(|bound| bound.key.clone())
}

#[test]
fn a_device_has_one_role() {
    let mut roles = Roles::default();
    roles.bind("pw0", &portwright("A")).expect("a new role");
    roles.bind("pw1", &portwright("A")).expect("a second role");
    assert_eq!(roles.device("pw0"), Err(RolesError::Unbound), "the device left pw0");
    assert_eq!(roles.role_of(&key("A")), Some("pw1"));
}

#[test]
fn a_role_takes_one_product() {
    let mut roles = Roles::default();
    roles.bind("pw0", &portwright("A")).expect("a new role");
    let mut other = portwright("B");
    other.product = "probe".to_owned();
    assert_eq!(roles.bind("pw0", &other), Err(RolesError::WrongProduct));
    assert_eq!(roles.bind("PW 1", &portwright("B")), Err(RolesError::BadRole));
}

#[test]
fn roles_stop_at_their_limit() {
    let mut roles = Roles::default();
    for at in 0..ROLES_MAX {
        roles.bind(&format!("R-{at}"), &portwright(&at.to_string())).expect("within the limit");
    }
    assert_eq!(roles.bind("R-last", &portwright("last")), Err(RolesError::TooMany { max: ROLES_MAX }));
}

#[test]
fn an_unpinned_role_takes_any_device_of_its_product() {
    let mut roles = Roles::default();
    roles.bind("pw0", &portwright("A")).expect("a new role");
    let mut a = portwright("A");
    a.presence = Presence::Gone;
    roles.resolve(&[a.clone(), portwright("B")]);
    assert_eq!(device_of(&roles, "pw0"), Some(key("B")), "A is gone, B takes its place");
    roles.resolve(&[portwright("A"), portwright("B")]);
    assert_eq!(device_of(&roles, "pw0"), Some(key("B")), "the role keeps B while it stays");
}

#[test]
fn a_role_kept_for_its_device_takes_no_other_until_it_is_bound() {
    let mut roles = Roles::default();
    roles.bind("pw0", &portwright("A")).expect("a new role");
    let kept = std::collections::BTreeMap::from([("pw0".to_owned(), key("A"))]);
    roles.resolve_keeping(&[portwright("B")], &kept);
    assert_eq!(roles.device("pw0"), Err(RolesError::Unbound), "it waits for A");
    assert_eq!(roles.role_of(&key("B")), Some("pw1"), "B is a new device");
    roles.resolve_keeping(&[portwright("A"), portwright("B")], &kept);
    assert_eq!(device_of(&roles, "pw0"), Some(key("A")));

    roles.bind("pw0", &portwright("B")).expect("of its product");
    let kept = std::collections::BTreeMap::from([("pw0".to_owned(), key("B"))]);
    roles.resolve_keeping(&[portwright("B")], &kept);
    assert_eq!(device_of(&roles, "pw0"), Some(key("B")), "a person gave it B");
    assert_eq!(roles.bindings().len(), 1, "the name B arrived with went");
}

#[test]
fn a_pinned_role_waits_for_its_device() {
    let mut roles = Roles::default();
    roles.bind("pw0", &portwright("A")).expect("a new role");
    roles.pin("pw0", true).expect("bound, so it pins");
    roles.resolve(&[portwright("B")]);
    assert_eq!(roles.device("pw0"), Err(RolesError::Unbound), "B is not its device");
    roles.resolve(&[portwright("B"), portwright("A")]);
    let a = Bound { key: key("A"), serial: "A".to_owned() };
    assert_eq!(roles.device("pw0"), Ok(&a));
}

#[test]
fn a_pinned_role_takes_its_device_from_an_unpinned_one() {
    let mut roles = Roles::default();
    roles.bind("pw0", &portwright("A")).expect("a new role");
    roles.pin("pw0", true).expect("bound, so it pins");
    roles.bind("pw1", &portwright("A")).expect("A moves to pw1");
    roles.resolve(&[portwright("A"), portwright("B")]);
    assert_eq!(device_of(&roles, "pw0"), Some(key("A")), "the pin wins");
    assert_eq!(device_of(&roles, "pw1"), Some(key("B")));
}

#[test]
fn a_pin_needs_a_device() {
    let mut roles = Roles::default();
    assert_eq!(roles.pin("pw0", true), Err(RolesError::UnknownRole));
    roles.bind("pw0", &portwright("A")).expect("a new role");
    roles.resolve(&[]);
    assert_eq!(roles.pin("pw0", true), Err(RolesError::Unbound));
    assert_eq!(roles.pin("pw0", false), Ok(()));
}

fn wanted(role: &str, pin: Option<&str>) -> Wanted {
    Wanted {
        role: role.to_owned(),
        product: "portwright".to_owned(),
        pin: pin.map(str::to_owned),
    }
}

#[test]
fn a_wanted_pin_waits_for_its_device() {
    let mut roles = Roles::default();
    roles.resolve(&[portwright("A")]);
    assert_eq!(roles.named(), Vec::new(), "a role named on arrival is not kept");
    roles.want(&[wanted("bench-left", Some("B")), wanted("bench-right", None)]).expect("two new roles");
    roles.resolve(&[portwright("A")]);
    assert_eq!(roles.device("bench-left"), Err(RolesError::Unbound), "A is not its device");
    roles.resolve(&[portwright("A"), portwright("B")]);
    assert_eq!(device_of(&roles, "bench-left"), Some(key("B")), "the pin takes B on arrival");
    let named = roles.named();
    assert_eq!(named, vec![wanted("bench-left", Some("B")), wanted("bench-right", None)], "kept as wanted");
}

#[test]
fn a_wanted_pin_moves_its_role_off_another_device() {
    let mut roles = Roles::default();
    roles.bind("bench", &portwright("A")).expect("a new role");
    roles.want(&[wanted("bench", Some("B"))]).expect("an existing role");
    assert_eq!(roles.device("bench"), Err(RolesError::Unbound), "A is not the pinned device");
    roles.resolve(&[portwright("A"), portwright("B")]);
    assert_eq!(device_of(&roles, "bench"), Some(key("B")));
    roles.want(&[wanted("bench", None)]).expect("an existing role");
    assert_eq!(device_of(&roles, "bench"), Some(key("B")), "unpinned, it keeps its device");
}

#[test]
fn wanted_roles_are_taken_all_or_none() {
    let mut roles = Roles::default();
    assert_eq!(roles.want(&[wanted("good", None), wanted("bad role", None)]), Err(RolesError::BadRole));
    assert_eq!(roles.bindings().len(), 0, "none taken");
    let many: Vec<Wanted> = (0..=ROLES_MAX).map(|at| wanted(&format!("R-{at}"), None)).collect();
    assert_eq!(roles.want(&many), Err(RolesError::TooMany { max: ROLES_MAX }));
    assert_eq!(roles.bindings().len(), 0, "none taken");
    roles.want(&many[..ROLES_MAX]).expect("as many as fit");
}

#[test]
fn a_role_is_removed() {
    let mut roles = Roles::default();
    assert_eq!(roles.remove("pw0"), Err(RolesError::UnknownRole));
    roles.bind("pw0", &portwright("A")).expect("a new role");
    roles.remove("pw0").expect("a role of that name");
    assert_eq!(roles.bindings().len(), 0);
    assert_eq!(roles.remove("pw0"), Err(RolesError::UnknownRole), "gone already");
}

#[test]
fn a_renamed_roles_old_name_stays_until_removed() {
    let mut roles = Roles::default();
    roles.bind("dut", &portwright("A")).expect("a new name");
    roles.bind("dut2", &portwright("A")).expect("renamed again");
    let left: Vec<_> = roles.bindings().iter().map(|binding| binding.role.as_str()).collect();
    assert_eq!(left, ["dut", "dut2"], "dut stays, without A");
    assert_eq!(roles.device("dut"), Err(RolesError::Unbound));

    roles.remove("dut").expect("a role of that name");
    let left: Vec<_> = roles.bindings().iter().map(|binding| binding.role.as_str()).collect();
    assert_eq!(left, ["dut2"]);
}

#[test]
fn a_label_is_set_and_removed() {
    let mut roles = Roles::default();
    roles.set_label(&key("A"), Some("left bench".to_owned())).expect("room for a label");
    assert_eq!(roles.label(&key("A")), Some("left bench"));
    roles.set_label(&key("A"), None).expect("removing always works");
    assert_eq!(roles.label(&key("A")), None);
}

fn of_product(product: &str, serial: &str) -> Found {
    Found {
        product: product.to_owned(),
        short_name: None,
        ..portwright(serial)
    }
}

/// The role of each serial once `found` arrived.
fn names(roles: &mut Roles, found: &[Found]) -> Vec<Option<String>> {
    roles.resolve(found);
    found.iter().map(|device| roles.role_of(&device.key).map(str::to_owned)).collect()
}

#[test]
fn a_device_gets_the_first_free_role_of_its_product_on_arrival() {
    let mut roles = Roles::default();
    roles.bind("pw1", &portwright("A")).expect("a new role");
    let found = [
        portwright("A"),
        portwright("B"),
        portwright("C"),
        of_product("Thermo meter", "D"),
        of_product("", "E"),
    ];
    let named = names(&mut roles, &found);
    let named: Vec<_> = named.iter().map(Option::as_deref).collect();
    assert_eq!(named, [Some("pw1"), Some("pw0"), Some("pw2"), Some("thermometer0"), None]);
    assert_eq!(names(&mut roles, &found).len(), 5);
    assert_eq!(roles.bindings().len(), 4, "a role is given once");
}

#[test]
fn a_device_that_matches_a_pinned_role_takes_it_on_arrival() {
    let mut roles = Roles::default();
    roles.bind("left", &portwright("A")).expect("a new role");
    roles.pin("left", true).expect("bound, so it pins");
    roles.resolve(&[]);
    let named = names(&mut roles, &[portwright("B"), portwright("A")]);
    assert_eq!(named, [Some("pw0".to_owned()), Some("left".to_owned())]);
}

#[test]
fn a_new_name_replaces_the_one_given_on_arrival() {
    let mut roles = Roles::default();
    roles.resolve(&[portwright("A")]);
    roles.bind("dut", &portwright("A")).expect("a new name");
    let left: Vec<_> = roles.bindings().iter().map(|binding| binding.role.as_str()).collect();
    assert_eq!(left, ["dut"]);

    roles.resolve(&[portwright("A"), portwright("B")]);
    roles.pin("pw0", true).expect("B has it");
    roles.bind("spare", &portwright("B")).expect("a new name");
    assert_eq!(roles.device("pw0"), Err(RolesError::Unbound), "a person pinned pw0, so it stays");
}

#[test]
fn a_device_that_tells_its_product_late_is_named_after_it() {
    let mut roles = Roles::default();
    assert_eq!(names(&mut roles, &[of_product("device", "A")]), [Some("device0".to_owned())]);
    assert_eq!(names(&mut roles, &[portwright("A")]), [Some("pw0".to_owned())]);
    assert_eq!(roles.bindings().len(), 1, "the first name is gone");

    roles.bind("dut", &portwright("A")).expect("a new name");
    assert_eq!(names(&mut roles, &[of_product("other", "A")]), [Some("dut".to_owned())], "a person's name stays");
}

#[test]
fn arrivals_past_the_limit_have_no_role() {
    let mut roles = Roles::default();
    let found: Vec<_> = (0..=ROLES_MAX).map(|at| portwright(&at.to_string())).collect();
    let named = names(&mut roles, &found);
    assert_eq!(named.iter().flatten().count(), ROLES_MAX);
    assert_eq!(named.last(), Some(&None));
    roles.bind("dut", &found[0]).expect("a rename needs no room");
}

#[test]
fn a_short_name_is_lower_case_letters_and_digits() {
    let declares = |short_name: &str, serial| Found { short_name: Some(short_name.to_owned()), ..portwright(serial) };
    let named = names(&mut Roles::default(), &[declares("P-W_2 ", "A"), declares("--", "B")]);
    assert_eq!(named, [Some("pw20".to_owned()), Some("portwright0".to_owned())]);
}

#[test]
fn a_long_product_name_leaves_room_for_the_number() {
    let mut roles = Roles::default();
    let named = names(&mut roles, &[of_product(&"a".repeat(32), "A")]);
    assert_eq!(named, [Some(format!("{}0", "a".repeat(29)))]);
}

fn of_board(board: Option<&str>, serial: &str) -> Found {
    Found {
        product: "B135 USB-FDCAN".to_owned(),
        short_name: None,
        board: board.map(str::to_owned),
        api: Some("b135_api@0.14.1".to_owned()),
        ..portwright(serial)
    }
}

#[test]
fn a_board_without_a_short_name_is_named_by_its_number_and_revision() {
    let mut roles = Roles::default();
    let found = [
        of_board(Some("b135b"), "A"),
        of_board(Some("b135b"), "B"),
        of_board(Some("b135b"), "C"),
    ];
    let named = names(&mut roles, &found);
    let named: Vec<_> = named.iter().map(Option::as_deref).collect();
    assert_eq!(named, [Some("b135b"), Some("b135b_2"), Some("b135b_3")]);
}

#[test]
fn a_board_not_yet_connected_is_named_by_its_api() {
    let mut roles = Roles::default();
    assert_eq!(names(&mut roles, &[of_board(None, "A")]), [Some("b135".to_owned())]);
    let told = of_board(Some("b135b"), "A");
    assert_eq!(names(&mut roles, &[told]), [Some("b135".to_owned())], "connected, it keeps its role");
}

#[test]
fn a_short_name_goes_before_the_board() {
    let device = Found { board: Some("b135b".to_owned()), ..portwright("A") };
    assert_eq!(names(&mut Roles::default(), &[device]), [Some("pw0".to_owned())]);
}

#[test]
fn boards_past_the_limit_have_no_role() {
    let mut roles = Roles::default();
    let found: Vec<_> = (0..=ROLES_MAX).map(|at| of_board(Some("b135b"), &at.to_string())).collect();
    let named = names(&mut roles, &found);
    assert_eq!(named.iter().flatten().count(), ROLES_MAX);
    assert_eq!(named.last(), Some(&None));
}
