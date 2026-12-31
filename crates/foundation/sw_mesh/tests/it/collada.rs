//! COLLADA files.

use crate::{cut_everywhere, made, parts, read, volume};
use exact_units::Bytes;
use sw_mesh::{Colour, Format, Limits, MemoryFolder, Mesh, MeshError, Note, Unit, UpAxis};

const ORANGE: Option<Colour> = Some(Colour { r: 255, g: 128, b: 0, a: 255 });

fn dae(text: &str) -> Result<Mesh, MeshError> {
    read(Format::Collada, text.as_bytes())
}

/// The box of triangles with `old` in its text made `new`.
fn changed(old: &str, new: &str) -> Result<Mesh, MeshError> {
    let text = made::collada(&made::collada_triangles());
    assert!(text.contains(old), "{old} is not in the file");
    dae(&text.replacen(old, new, 1))
}

/// Whether the mesh is the box, turned and moved into its place.
fn is_box(mesh: &Mesh) {
    assert_eq!(mesh.size_text(), "20 x 84 x 5 mm");
    assert!((volume(mesh) - 8400.0).abs() < 0.1, "{}", volume(mesh));
    let [x, y, z] = mesh.extent().least;
    assert!((x - 80.0).abs() < 1e-4 && y.abs() < 1e-4 && z.abs() < 1e-4, "{x} {y} {z}");
}

#[test]
fn a_box_has_its_place_its_unit_and_its_colour() {
    let mesh = dae(&made::collada(&made::collada_triangles())).expect("a box");
    assert_eq!((mesh.unit(), mesh.up()), (Some(Unit::MILLIMETRE), Some(UpAxis::Z)));
    is_box(&mesh);
    assert_eq!(parts(&mesh), [("box", ORANGE, 12)]);
    assert_eq!(mesh.notes(), []);
}

#[test]
fn polygons_strips_and_fans_make_the_same_box() {
    let mesh = dae(&made::collada(made::COLLADA_POLYGONS)).expect("a box");
    is_box(&mesh);
    assert_eq!(parts(&mesh), [("box", ORANGE, 4), ("box", None, 8)]);
    // the bottom and the top share their corners, which have normals of the file
    assert_eq!(mesh.positions().len(), 8 + 24);
    let mesh = dae(&made::collada(made::COLLADA_STRIPS)).expect("a box");
    is_box(&mesh);
    assert_eq!(parts(&mesh), [("box", None, 4), ("box", None, 8)]);
}

#[test]
fn a_file_without_unit_and_axis_has_those_of_its_standard() {
    let mesh = changed("<unit name=\"millimeter\" meter=\"0.001\"/><up_axis>Z_UP</up_axis>", "").expect("a box");
    assert_eq!((mesh.unit(), mesh.up()), (Some(Unit::METRE), Some(UpAxis::Y)));
}

#[test]
fn a_mirror_keeps_the_outside_out() {
    let mesh = changed("<rotate>0 0 1 90</rotate>", "<scale>-1 1 1</scale>").expect("a box");
    assert!((volume(&mesh) - 8400.0).abs() < 0.1, "{}", volume(&mesh));
    let matrix = "<matrix>0 -1 0 0  1 0 0 0  0 0 1 0  0 0 0 1</matrix>";
    is_box(&changed("<rotate>0 0 1 90</rotate>", matrix).expect("a box"));
}

#[test]
fn a_shape_with_bones_is_shown_at_rest() {
    let skin = "<library_controllers><controller id=\"bones\"><skin source=\"#shape\"><bind_shape_matrix>1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1\
        </bind_shape_matrix></skin></controller></library_controllers><library_visual_scenes>";
    let text = made::collada(&made::collada_triangles())
        .replacen("<library_visual_scenes>", skin, 1)
        .replacen("<instance_geometry url=\"#shape\">", "<instance_controller url=\"#bones\">", 1)
        .replacen("</instance_geometry>", "</instance_controller>", 1);
    let mesh = dae(&text).expect("a box");
    is_box(&mesh);
    assert_eq!(mesh.notes(), [Note::AtRest]);
}

#[test]
fn what_is_left_out_is_told() {
    let notes = |old, new| changed(old, new).expect("a box").notes().to_vec();
    assert_eq!(notes("target=\"#orange\"", "target=\"#red\""), [Note::NoMaterial("paint-symbol".to_owned())]);
    assert_eq!(notes("<color sid=\"diffuse\">1 0.5 0 1</color>", "<texture texture=\"wood\"/>"), [Note::Pictures]);
    assert_eq!(notes("<triangles", "<lines count=\"1\"/><triangles"), [Note::PointsAndLines]);
}

#[test]
fn damage_is_refused() {
    let damages = [
        ("<COLLADA", "<!DOCTYPE a [<!ENTITY b \"c\">]><COLLADA"),
        ("meter=\"0.001\"", "meter=\"0\""),
        ("meter=\"0.001\"", "meter=\"nan\""),
        ("Z_UP", "W_UP"),
        ("url=\"#shape\"", "url=\"#other\""),
        ("url=\"#shape\"", "url=\"other.dae#shape\""),
        ("url=\"#shape\"", "url=\"#places\""),
        ("url=\"#scene\"", "url=\"#nothing\""),
        ("source=\"#places\"", "source=\"#corners\""),
        ("count=\"8\" stride=\"3\"", "count=\"9\" stride=\"3\""),
        ("count=\"8\" stride=\"3\"", "count=\"4294967295\" stride=\"3\""),
        ("count=\"8\" stride=\"3\"", "count=\"8\" stride=\"0\""),
        ("count=\"24\">0", "count=\"24\">nan"),
        ("offset=\"0\"", "offset=\"4294967295\""),
        ("<p>0 2 1", "<p>0 2 8"),
        ("<p>0 2 1", "<p>0 2 -1"),
        ("<p>0 2 1", "<p>0 2"),
        ("<rotate>0 0 1 90", "<rotate>0 0 1"),
        ("<translate>100 0 0", "<translate>1e300 0 0"),
        ("<rotate>0 0 1 90</rotate>", "<skew>0 1 0 0 0 1 0</skew>"),
        ("<rotate>0 0 1 90</rotate>", "<instance_node url=\"#outer\"/>"),
        ("</COLLADA>", ""),
    ];
    for (old, new) in damages {
        let read = changed(old, new);
        assert!(read.is_err(), "{new:?} for {old:?}: {read:?}");
    }
    let polygons = made::collada(made::COLLADA_POLYGONS);
    for (old, new) in [
        ("<vcount>4 4", "<vcount>4 5"),
        ("<vcount>4 4", "<vcount>4"),
        ("<vcount>4 4", "<vcount>0 4 4"),
        ("0 0 3 0", "0 2 3 0"),
    ] {
        assert!(dae(&polygons.replacen(old, new, 1)).is_err(), "{new}");
    }
    cut_everywhere(Format::Collada, polygons.as_bytes());
}

#[test]
fn nodes_that_hold_each_other_many_times_end() {
    let node = |k: usize| format!("<node id=\"n{k}\"><instance_node url=\"#n{0}\"/><instance_node url=\"#n{0}\"/></node>", k + 1);
    let many: String = (0..28).map(node).chain(["<node id=\"n28\"/>".to_owned()]).collect();
    let read = changed("<node id=\"outer\">", &format!("{many}<node id=\"outer\">"));
    assert!(matches!(read, Err(MeshError::TooMany { what: "nodes", .. })), "{read:?}");
}

/// Reads `text` where a file may have 1 MiB.
fn small(text: &str) -> Result<Mesh, MeshError> {
    let limits = Limits { file_max: Bytes::new(1 << 20), ..Limits::default() };
    sw_mesh::read(Format::Collada, text.as_bytes(), &MemoryFolder::default(), &limits)
}

#[test]
fn a_long_attribute_is_not_read_again_and_again() {
    // ten nodes that each hold the next one twice: the last one is visited 1,024 times
    let node = |k: usize| format!("<node id=\"n{k}\"><instance_node url=\"#n{0}\"/><instance_node url=\"#n{0}\"/></node>", k + 1);
    let file = |len: usize| {
        let last = format!(
            "<node id=\"n10\"><instance_node sid=\"{}\" url=\"#n11\"/></node><node id=\"n11\"/>",
            "a".repeat(len)
        );
        let many: String = (0..10).map(node).chain([last]).collect();
        let top = format!("{many}<node id=\"top\"><instance_node url=\"#n0\"/></node><node id=\"outer\">");
        made::collada(&made::collada_triangles()).replacen("<node id=\"outer\">", &top, 1)
    };
    is_box(&small(&file(10)).expect("a box"));
    let read = small(&file(20_000));
    assert!(matches!(read, Err(MeshError::TooLong { what: "the text that its parts share", .. })), "{read:?}");
}

#[test]
fn a_shape_may_stand_in_many_places() {
    let triangles = made::collada_triangles();
    let (head, rest) = triangles.split_once("<p>").expect("a list");
    let (corners, end) = rest.split_once("</p>").expect("its end");
    let screw = format!("{head}<p>{}</p>{end}", [corners; 20].join(" "));
    let places = "<node><instance_geometry url=\"#shape\"/></node>".repeat(500);
    let text = made::collada(&screw).replacen("<node id=\"outer\">", &format!("{places}<node id=\"outer\">"), 1);
    let mesh = small(&text).expect("501 screws");
    assert_eq!(mesh.triangles().len(), 501 * 240);
}

#[test]
fn an_element_with_a_long_name_is_refused() {
    let name = "a".repeat(300);
    let read = changed("<asset>", &format!("<{name}/><asset>"));
    assert!(matches!(read, Err(MeshError::TooLong { what: "the name of an element", .. })), "{read:?}");
}
