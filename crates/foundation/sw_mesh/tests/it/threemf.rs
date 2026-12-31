//! 3MF packages.

use crate::made::{self, package, relation, threemf_mesh, threemf_model};
use crate::{cut_everywhere, parts, read, solid, volume};
use exact_units::Bytes;
use sw_mesh::{Colour, Format, Limits, MemoryFolder, Mesh, MeshError, Note, Unit, UpAxis};
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

fn packed() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)
}

/// Reads a package with this model file.
fn model(text: &str) -> Result<Mesh, MeshError> {
    read(Format::ThreeMf, &package(&[("3D/3dmodel.model", text)], packed()))
}

/// An object of the box with this number.
fn object(id: u32) -> String {
    format!("<object id=\"{id}\">{}</object>", threemf_mesh().replace(" pid=\"1\" p1=\"1\"", ""))
}

#[test]
fn a_box_has_its_unit_and_its_colours() {
    let mesh = read(Format::ThreeMf, &made::threemf()).expect("a box");
    assert_eq!((mesh.unit(), mesh.up()), (Some(Unit::INCH), Some(UpAxis::Z)));
    assert_eq!(mesh.size_text(), "84 x 20 x 5 in");
    assert_eq!(volume(&mesh), 8400.0);
    let blue = Some(Colour { r: 0, g: 0, b: 255, a: 128 });
    assert_eq!(parts(&mesh), [("box", blue, 2), ("box", solid(0, 255, 0), 10)]);
}

#[test]
fn a_file_without_a_unit_is_in_millimetres_as_the_standard_says() {
    let mesh = model(&threemf_model("", &object(1), "<item objectid=\"1\"/>")).expect("a box");
    assert_eq!(mesh.size_text(), "84 x 20 x 5 mm");
}

#[test]
fn a_long_package_is_read_too() {
    // the lengths in fields of 64 bits, as lib3mf writes them
    let long = package(&[("3D/3dmodel.model", &made::threemf_box())], packed().large_file(true));
    let plain = package(
        &[("3D/3dmodel.model", &made::threemf_box())],
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    );
    let mesh = read(Format::ThreeMf, &made::threemf()).expect("a box");
    assert_eq!(read(Format::ThreeMf, &long).expect("a box"), mesh);
    assert_eq!(read(Format::ThreeMf, &plain).expect("a box"), mesh);
}

#[test]
fn objects_stand_in_other_files_and_in_each_other() {
    let part = threemf_model("unit=\"centimeter\"", &object(7), "");
    let whole = "<object id=\"1\" name=\"two\"><components>\
        <component p:path=\"/3D/Objects/part.model\" objectid=\"7\"/>\
        <component p:path=\"/3D/Objects/part.model\" objectid=\"7\" transform=\"-1 0 0 0 1 0 0 0 1 0 0 50\"/></components></object>";
    let root = threemf_model(
        "unit=\"millimeter\" requiredextensions=\"p\"",
        whole,
        "<item objectid=\"1\" transform=\"1 0 0 0 1 0 0 0 1 5 5 5\"/>",
    );
    let files = [
        ("_rels/.rels", relation("/3D/3dmodel.model")),
        ("3D/3dmodel.model", root),
        ("3D/Objects/part.model", part),
    ];
    let files: Vec<(&str, &str)> = files.iter().map(|(name, text)| (*name, text.as_str())).collect();
    let mesh = read(Format::ThreeMf, &package(&files, packed())).expect("two boxes");
    // 840 mm each way from zero, and 50 mm up from the second one's 0 to the top of its 50 mm
    assert_eq!(mesh.size_text(), "1680 x 200 x 100 mm");
    assert!((volume(&mesh) - 2.0 * 8.4e6).abs() < 1.0, "{}", volume(&mesh));
    assert_eq!(mesh.extent().least, [-835.0, 5.0, 5.0]);
    assert_eq!(parts(&mesh), [("two", None, 12), ("two", None, 12)]);
}

#[test]
fn an_object_in_itself_is_refused() {
    let own = "<object id=\"1\"><components><component objectid=\"1\"/></components></object>";
    let read = model(&threemf_model("", own, "<item objectid=\"1\"/>"));
    assert!(matches!(read, Err(MeshError::TooMany { what: "objects inside of each other", .. })), "{read:?}");
    // each object holds the next twice
    let twice = |k: u32| {
        format!(
            "<object id=\"{k}\"><components><component objectid=\"{0}\"/><component objectid=\"{0}\"/></components></object>",
            k + 1
        )
    };
    let many: String = (1..30).map(twice).chain([object(30)]).collect();
    let read = model(&threemf_model("", &many, "<item objectid=\"1\"/>"));
    assert!(matches!(read, Err(MeshError::TooMany { .. })), "{read:?}");
}

#[test]
fn a_package_unpacks_no_further_than_the_limit() {
    // 64 MB of blanks pack to 64 kB
    let bomb = package(&[("3D/3dmodel.model", &" ".repeat(64 << 20))], packed());
    assert!(bomb.len() < 100_000, "{} bytes", bomb.len());
    let limits = Limits { unpacked_max: Bytes::new(1 << 20), ..Limits::default() };
    let unpack = |bytes: &[u8]| sw_mesh::read(Format::ThreeMf, bytes, &MemoryFolder::default(), &limits);
    assert!(matches!(unpack(&bomb), Err(MeshError::TooLong { .. })));
    // the same with a stated length of 10 bytes, which is a lie
    let mut lie = bomb;
    let entry = lie.windows(4).rposition(|mark| mark == b"PK\x01\x02").expect("the entry");
    lie[entry + 24..entry + 28].copy_from_slice(&10_u32.to_le_bytes());
    assert!(matches!(unpack(&lie), Err(MeshError::TooLong { .. })));
}

#[test]
fn a_package_that_says_it_has_many_files_is_refused() {
    let mut bytes = made::threemf();
    let end = bytes.len() - 22;
    bytes[end + 10..end + 12].copy_from_slice(&60_000_u16.to_le_bytes());
    assert!(matches!(
        read(Format::ThreeMf, &bytes),
        Err(MeshError::TooMany { what: "files in the package", .. })
    ));
}

#[test]
fn damage_is_refused() {
    let whole = made::threemf_box();
    let damages = [
        ("unit=\"inch\"", "unit=\"parsec\""),
        ("unit=\"inch\"", "requiredextensions=\"b\""),
        ("<model", "<!DOCTYPE a [<!ENTITY b \"c\">]><model"),
        ("<model", "<other"),
        ("v1=\"0\"", "v1=\"8\""),
        ("v1=\"0\"", "v1=\"-1\""),
        ("v1=\"0\"", ""),
        ("x=\"84\"", "x=\"nan\""),
        ("x=\"84\"", "x=\"1e300\""),
        ("x=\"84\"", ""),
        ("objectid=\"2\"", "objectid=\"3\""),
        ("#00FF00", "green"),
        ("</build>", ""),
        ("</model>", ""),
    ];
    for (old, new) in damages {
        assert!(whole.contains(old), "{old} is not in the file");
        let read = model(&whole.replacen(old, new, 1));
        assert!(read.is_err(), "{new:?} for {old:?}: {read:?}");
    }
    let mut bytes = made::threemf();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    assert!(read(Format::ThreeMf, &bytes).is_err(), "a wrong checksum");
    cut_everywhere(Format::ThreeMf, &made::threemf());
}

#[test]
fn colours_that_are_left_out_are_told() {
    let whole = made::threemf_box();
    let notes = |text: &str| model(text).expect("a box").notes().to_vec();
    assert_eq!(notes(&whole.replacen("p1=\"1\"", "p1=\"1\" p2=\"0\"", 1)), [Note::FineColours]);
    assert_eq!(notes(&whole.replacen("<triangle ", "<triangle paint_color=\"8\" ", 1)), [Note::FineColours]);
    assert_eq!(
        notes(&whole.replacen("pid=\"1\" pindex", "pid=\"9\" pindex", 1)),
        [Note::NoMaterial("9".to_owned())]
    );
}

#[test]
fn a_long_path_of_a_model_file_is_refused() {
    // slashes in front do not count for the name, but would be read at every place of the object
    let read = |slashes: usize| {
        let path = format!("p:path=\"{}3D/3dmodel.model\" objectid=\"2\"", "/".repeat(slashes));
        model(&made::threemf_box().replacen("objectid=\"2\"", &path, 1))
    };
    assert!(read(1).is_ok(), "{:?}", read(1));
    let long = read(2000);
    assert!(matches!(long, Err(MeshError::TooLong { what: "the path of a model file", .. })), "{long:?}");
}
