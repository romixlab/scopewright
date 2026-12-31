//! The tag as it is read from made bytes.

use sw_packet_socket::VlanTag;

/// What the kernel tells: its marks, the tag's number, and its kind.
fn told(marks: u32, tag: u16, kind: u16) -> Vec<u8> {
    let mut told = marks.to_ne_bytes().to_vec();
    told.extend([0; 12]);
    told.extend(tag.to_ne_bytes());
    told.extend(kind.to_ne_bytes());
    told
}

#[test]
fn a_tag_is_read_as_it_was_on_the_wire() {
    assert_eq!(VlanTag::read(&told(0x51, 0x6007, 0x88a8)), Some(VlanTag([0x88, 0xa8, 0x60, 7])));
    assert_eq!(VlanTag::read(&told(0x11, 7, 0)), Some(VlanTag([0x81, 0, 0, 7])), "an old kernel tells no kind");
}

#[test]
fn a_packet_without_a_tag_or_too_few_bytes_have_none() {
    assert_eq!(VlanTag::read(&told(1, 7, 0x8100)), None);
    let whole = told(0x51, 7, 0x8100);
    assert!((0..whole.len()).filter_map(|len| whole.get(..len)).all(|part| VlanTag::read(part).is_none()));
}
