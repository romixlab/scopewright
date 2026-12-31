//! The text of a link and the way back.

use crate::{PROJECT, WHOLE, span, whole};
use sw_address::{ADDRESS_MAX, AddressError, Clock, NAME_MAX, Place, Time, is_address, read};
use sw_api_types::ProjectId;

#[test]
fn a_place_is_written_as_a_person_can_read_it_and_read_back() {
    assert_eq!(whole().text(), WHOLE);
    let back = read(WHOLE).expect("a link");
    assert_eq!(back.place, whole());
    assert_eq!(back.notes, []);
}

#[test]
fn a_project_alone_is_a_link() {
    let place = Place::of(ProjectId([0x0f; 16]), "");
    assert_eq!(place.text(), PROJECT);
    assert_eq!(read(PROJECT).expect("a link").place, place);
}

#[test]
fn moments_on_utc_are_written_as_the_calendar_has_them() {
    let time = Time {
        clock: Clock::Utc,
        at: Some(span(1_798_711_200_500_000_000, 1_798_711_200_500_000_000)),
        view: None,
    };
    let place = Place { time: Some(time), ..Place::of(ProjectId([0x0f; 16]), "") };
    assert_eq!(place.text(), format!("{PROJECT}&clock=utc&at=2026-12-31T10:00:00.5Z"));
    assert_eq!(read(&place.text()).expect("a link").place, place);
}

#[test]
fn the_ends_of_a_clock_are_kept() {
    for clock in [Clock::Utc, whole().time.expect("a time").clock] {
        let time = Time {
            clock,
            at: Some(span(i64::MIN, i64::MAX)),
            view: Some(span(-1, 0)),
        };
        let place = Place { time: Some(time), ..whole() };
        assert_eq!(read(&place.text()).expect("a link").place, place);
    }
}

#[test]
fn names_in_any_language_are_kept() {
    let place = Place::of(ProjectId([1; 16]), "Спад 3,3 В & 50 % + ?#=");
    let text = place.text();
    assert!(text.is_ascii(), "{text}");
    assert_eq!(read(&text).expect("a link").place, place);
}

#[test]
fn a_name_too_long_is_cut_and_a_path_too_long_left_out() {
    let mut place = Place::of(ProjectId([1; 16]), &"й".repeat(NAME_MAX));
    assert_eq!(place.name.len(), NAME_MAX);
    place.path = Some(format!("/{}.wwt", "й".repeat(1024)));
    place.layout = Some("й".repeat(33));
    let text = place.text();
    assert!(text.len() <= ADDRESS_MAX, "{} bytes", text.len());
    let back = read(&text).expect("a link").place;
    assert_eq!((back.name, back.path, back.layout), (place.name, None, None));
}

#[test]
fn characters_that_are_not_seen_do_not_get_into_a_link() {
    let place = Place::of(ProjectId([1; 16]), "boot\u{202e}\n\u{200b}gnp.exe");
    assert_eq!(place.name, "bootgnp.exe");
}

#[test]
fn what_programs_make_of_a_link_is_read() {
    for text in [
        PROJECT.replace("scopewright:place", "Scopewright:Place"),
        PROJECT.replace(":place", "://place"),
        PROJECT.replace(":place", "://place/"),
        format!("  {PROJECT}\r\n"),
    ] {
        assert_eq!(read(&text).expect("a link").place.project, ProjectId([0x0f; 16]), "{text}");
    }
}

#[test]
fn a_text_that_is_no_link_to_a_place_says_why() {
    let of = |text: &str| read(text).expect_err("no link");
    assert_eq!(of("https://example.org/place?v=1"), AddressError::OtherScheme);
    assert_eq!(of(""), AddressError::OtherScheme);
    assert_eq!(of("scopewright:run?cmd=calc"), AddressError::OtherKind);
    assert_eq!(of("scopewright:12"), AddressError::OtherKind);
    assert_eq!(of("scopewright:place?v=1&name=bench"), AddressError::NoProject);
    assert_eq!(of("scopewright:place?project=0f0f"), AddressError::NoProject);
    assert_eq!(of("scopewright:place?project=+f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f"), AddressError::NoProject);
    assert_eq!(of(&format!("{PROJECT}&name={}", "a".repeat(ADDRESS_MAX))), AddressError::TooLong);
}

#[test]
fn a_link_is_told_from_a_file() {
    assert!(is_address("SCOPEWRIGHT:anything"));
    assert!(!is_address("bench.wwt"));
    assert!(!is_address("C:\\scopewright\\bench.wwt"));
}
