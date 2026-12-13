//! The roles: binding, pins, labels, and how roles find their devices again; and the port to a real hub.

mod ww_hub;

use sw_devices::{Bound, Found, Presence, ROLES_MAX, Roles, RolesError};

fn portwright(serial: &str) -> Found {
    Found {
        key: format!("usb:1209:0001:{serial}"),
        product: "portwright".to_owned(),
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
    roles.bind("PW-1", &portwright("A")).expect("a new role");
    roles.bind("PW-2", &portwright("A")).expect("a second role");
    assert_eq!(roles.device("PW-1"), Err(RolesError::Unbound), "the device left PW-1");
    assert_eq!(roles.role_of(&key("A")), Some("PW-2"));
}

#[test]
fn a_role_takes_one_product() {
    let mut roles = Roles::default();
    roles.bind("PW-1", &portwright("A")).expect("a new role");
    let mut other = portwright("B");
    other.product = "probe".to_owned();
    assert_eq!(roles.bind("PW-1", &other), Err(RolesError::WrongProduct));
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
    roles.bind("PW-1", &portwright("A")).expect("a new role");
    let mut a = portwright("A");
    a.presence = Presence::Gone;
    roles.resolve(&[a.clone(), portwright("B")]);
    assert_eq!(device_of(&roles, "PW-1"), Some(key("B")), "A is gone, B takes its place");
    roles.resolve(&[portwright("A"), portwright("B")]);
    assert_eq!(device_of(&roles, "PW-1"), Some(key("B")), "the role keeps B while it stays");
}

#[test]
fn a_pinned_role_waits_for_its_device() {
    let mut roles = Roles::default();
    roles.bind("PW-1", &portwright("A")).expect("a new role");
    roles.pin("PW-1", true).expect("bound, so it pins");
    roles.resolve(&[portwright("B")]);
    assert_eq!(roles.device("PW-1"), Err(RolesError::Unbound), "B is not its device");
    roles.resolve(&[portwright("B"), portwright("A")]);
    let a = Bound { key: key("A"), serial: "A".to_owned() };
    assert_eq!(roles.device("PW-1"), Ok(&a));
}

#[test]
fn a_pinned_role_takes_its_device_from_an_unpinned_one() {
    let mut roles = Roles::default();
    roles.bind("PW-1", &portwright("A")).expect("a new role");
    roles.pin("PW-1", true).expect("bound, so it pins");
    roles.bind("PW-2", &portwright("A")).expect("A moves to PW-2");
    roles.resolve(&[portwright("A"), portwright("B")]);
    assert_eq!(device_of(&roles, "PW-1"), Some(key("A")), "the pin wins");
    assert_eq!(device_of(&roles, "PW-2"), Some(key("B")));
}

#[test]
fn a_pin_needs_a_device() {
    let mut roles = Roles::default();
    assert_eq!(roles.pin("PW-1", true), Err(RolesError::UnknownRole));
    roles.bind("PW-1", &portwright("A")).expect("a new role");
    roles.resolve(&[]);
    assert_eq!(roles.pin("PW-1", true), Err(RolesError::Unbound));
    assert_eq!(roles.pin("PW-1", false), Ok(()));
}

#[test]
fn a_label_is_set_and_removed() {
    let mut roles = Roles::default();
    roles.set_label(&key("A"), Some("left bench".to_owned())).expect("room for a label");
    assert_eq!(roles.label(&key("A")), Some("left bench"));
    roles.set_label(&key("A"), None).expect("removing always works");
    assert_eq!(roles.label(&key("A")), None);
}
