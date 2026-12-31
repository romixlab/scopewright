//! What a link has that is not used is told, and the rest is used.

use crate::{PROJECT, WHOLE, whole};
use sw_address::{NOTES_MAX, Note, Place, Read, read};

fn of(more: &str) -> Read {
    read(&format!("{PROJECT}{more}")).expect("the project is there")
}

#[test]
fn the_link_of_a_newer_version_opens_with_what_is_known() {
    let text = WHOLE.replace("v=1&", "v=2&").replace("&item", "&zoom-y=3&item");
    let newer = read(&text).expect("a link");
    assert_eq!(newer.place, whole());
    assert_eq!(newer.notes, [Note::Unknown("zoom-y".to_owned()), Note::Newer(2)]);
}

#[test]
fn a_value_that_cannot_be_read_is_told_and_left_out() {
    for (part, key) in [
        ("&name=%zz", "name"),
        ("&name=%ff", "name"),
        ("&name=a%0Ab", "name"),
        ("&name=a%E2%80%AEb", "name"),
        ("&name=%", "name"),
        ("&track=", "track"),
        ("&track-id=12.3.4", "track-id"),
        ("&item=-1", "item"),
        ("&clock=boot", "clock"),
    ] {
        let read = of(part);
        assert_eq!(read.notes, [Note::Unreadable(key)], "{part}");
        assert_eq!(read.place, of("").place, "{part}");
    }
}

#[test]
fn a_time_that_is_none_is_told() {
    for at in [
        "",
        "..",
        "2..1",
        "1.2.3",
        "1e9",
        "0.1234567891",
        "9223372037",
        "99999999999999999999",
        "-",
        "1..",
        "+1",
        "NaN",
    ] {
        let read = of(&format!("&clock=00000000000000c1&at={at}"));
        assert_eq!(read.notes, [Note::Unreadable("at")], "{at}");
        assert_eq!(read.place.time, None, "{at}");
    }
    assert_eq!(of("&clock=utc&at=12.4").notes, [Note::Unreadable("at")]);
}

#[test]
fn a_time_without_its_clock_and_an_item_without_its_track_are_told() {
    assert_eq!(of("&at=12.4").notes, [Note::NoClock]);
    assert_eq!(of("&track=I2C1&item=3").notes, [Note::NoTrack]);
}

#[test]
fn the_first_of_two_counts() {
    let read = of("&name=a&name=b");
    assert_eq!(read.place.name, "a");
    assert_eq!(read.notes, [Note::Twice("name")]);
}

#[test]
fn notes_are_bounded_and_say_so() {
    let many: String = (0..100).map(|n| format!("&key{n}=1")).collect();
    let notes = of(&many).notes;
    assert_eq!(notes.len(), NOTES_MAX);
    assert_eq!(notes.last(), Some(&Note::More));
}
