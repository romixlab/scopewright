//! Mesh files made by code: one box, 84 by 20 by 5, in every format.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use zip::write::SimpleFileOptions;

/// The corners of the box.
pub const CORNERS: [[f32; 3]; 8] = [
    [0.0, 0.0, 0.0],
    [84.0, 0.0, 0.0],
    [84.0, 20.0, 0.0],
    [0.0, 20.0, 0.0],
    [0.0, 0.0, 5.0],
    [84.0, 0.0, 5.0],
    [84.0, 20.0, 5.0],
    [0.0, 20.0, 5.0],
];

/// Its triangles, counterclockwise from outside; two for each side, the bottom first and then the top.
pub const TRIANGLES: [[u32; 3]; 12] = [
    [0, 2, 1],
    [0, 3, 2],
    [4, 5, 6],
    [4, 6, 7],
    [0, 1, 5],
    [0, 5, 4],
    [1, 2, 6],
    [1, 6, 5],
    [2, 3, 7],
    [2, 7, 6],
    [3, 0, 4],
    [3, 4, 7],
];

/// The box as binary STL, its normals zero as many programs write them.
pub fn stl() -> Vec<u8> {
    let mut bytes = b"made by a test".to_vec();
    bytes.resize(80, 0);
    bytes.extend((TRIANGLES.len() as u32).to_le_bytes());
    for triangle in TRIANGLES {
        bytes.extend([0; 12]);
        for corner in triangle {
            bytes.extend(CORNERS[corner as usize].iter().flat_map(|x| x.to_le_bytes()));
        }
        bytes.extend([0; 2]);
    }
    bytes
}

/// The box as STL in text, in two solids: the bottom, and the rest.
pub fn stl_text() -> String {
    let mut text = String::new();
    for (name, triangles) in [("bottom", &TRIANGLES[..2]), ("the rest", &TRIANGLES[2..])] {
        writeln!(text, "solid {name}").expect("a text grows");
        for triangle in triangles {
            text += " facet normal 0 0 0\n  outer loop\n";
            for [x, y, z] in triangle.map(|corner| CORNERS[corner as usize]) {
                writeln!(text, "   vertex {x:e} {y} {z}").expect("a text grows");
            }
            text += "  endloop\n endfacet\n";
        }
        writeln!(text, "endsolid {name}").expect("a text grows");
    }
    text
}

/// The box as OBJ, of faces with four corners. The bottom is red, the top half as solid, the sides have no colour.
pub const OBJ: &str = "\
# a box
mtllib box.mtl
o box
v 0 0 0
v 84 0 0
v 84 20 0
v 0 20 0
v 0 0 5
v 84 0 5
v 84 20 5
v 0 20 5
vn 0 0 -1
vn 0 0 1
usemtl red
f 1//1 4//1 3//1 2//1
usemtl glass
f 5//2 6//2 \\
  7//2 8//2
usemtl
f 1 2 6 5
f 2/1 3/1 7/1 6/1
f -6 -5 -1 -2
f 4 1 5 8
";

/// The materials of [`OBJ`].
pub const MTL: &str = "newmtl red\nKd 1 0 0\nnewmtl glass\nKd 0 0.5 1\nd 0.5\n";

/// The numbers of the box for glTF: its corners, then the corners of its triangles in 16 bits.
pub fn gltf_buffer() -> Vec<u8> {
    let corners = CORNERS.iter().flatten().flat_map(|x| x.to_le_bytes());
    corners
        .chain(TRIANGLES.iter().flatten().flat_map(|corner| (*corner as u16).to_le_bytes()))
        .collect()
}

/// The JSON of a glTF file with the box, in millimetres scaled to metres by its node. `buffer` is what stands before the
/// length of the buffer: empty, or its address.
pub fn gltf_json(buffer: &str) -> String {
    format!(
        r#"{{
"asset": {{"version": "2.0"}},
"scene": 0,
"scenes": [{{"nodes": [0]}}],
"nodes": [{{"name": "bench", "children": [1]}}, {{"name": "box", "mesh": 0, "scale": [0.001, 0.001, 0.001]}}],
"meshes": [{{"primitives": [{{"attributes": {{"POSITION": 0}}, "indices": 1, "material": 0}}]}}],
"materials": [{{"pbrMetallicRoughness": {{"baseColorFactor": [1, 0, 0, 1]}}}}],
"accessors": [
{{"bufferView": 0, "componentType": 5126, "count": 8, "type": "VEC3", "min": [0, 0, 0], "max": [84, 20, 5]}},
{{"bufferView": 1, "componentType": 5123, "count": 36, "type": "SCALAR"}}],
"bufferViews": [{{"buffer": 0, "byteLength": 96}}, {{"buffer": 0, "byteOffset": 96, "byteLength": 72}}],
"buffers": [{{{buffer}"byteLength": 168}}]}}"#
    )
}

/// A GLB file of this JSON and this buffer.
pub fn glb(json: &str, buffer: &[u8]) -> Vec<u8> {
    let padded = |bytes: &[u8], with: u8| {
        let mut bytes = bytes.to_vec();
        bytes.resize(bytes.len().next_multiple_of(4), with);
        bytes
    };
    let (json, buffer) = (padded(json.as_bytes(), b' '), padded(buffer, 0));
    let len = 12 + 8 + json.len() + 8 + buffer.len();
    let mut bytes = b"glTF".to_vec();
    bytes.extend([2, len as u32, json.len() as u32].iter().flat_map(|number| number.to_le_bytes()));
    bytes.extend(b"JSON");
    bytes.extend(json);
    bytes.extend((buffer.len() as u32).to_le_bytes());
    bytes.extend(b"BIN\0");
    bytes.extend(buffer);
    bytes
}

/// The corners and triangles of the box as 3MF writes them; the first two triangles have the second colour of the list 1.
pub fn threemf_mesh() -> String {
    let mut corners = String::new();
    for [x, y, z] in CORNERS {
        write!(corners, "<vertex x=\"{x}\" y=\"{y}\" z=\"{z}\"/>").expect("a text grows");
    }
    let mut triangles = String::new();
    for (k, [a, b, c]) in TRIANGLES.iter().enumerate() {
        let colour = if k < 2 { " pid=\"1\" p1=\"1\"" } else { "" };
        write!(triangles, "<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"{colour}/>").expect("a text grows");
    }
    format!("<mesh><vertices>{corners}</vertices><triangles>{triangles}</triangles></mesh>")
}

/// A model file of 3MF with `head` in its first element, and this inside.
pub fn threemf_model(head: &str, resources: &str, build: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model {head} xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" \
         xmlns:p=\"http://schemas.microsoft.com/3dmanufacturing/production/2015/06\">\
         <resources>{resources}</resources><build>{build}</build></model>"
    )
}

/// The model file of the box in inches, named and coloured.
pub fn threemf_box() -> String {
    let colours =
        "<basematerials id=\"1\"><base name=\"a\" displaycolor=\"#00FF00\"/><base name=\"b\" displaycolor=\"#0000FF80\"/></basematerials>";
    let object = format!("<object id=\"2\" name=\"box\" type=\"model\" pid=\"1\" pindex=\"0\">{}</object>", threemf_mesh());
    threemf_model("unit=\"inch\"", &(colours.to_owned() + &object), "<item objectid=\"2\"/>")
}

/// The relation to a model file.
pub fn relation(target: &str) -> String {
    format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"r\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\" Target=\"{target}\"/></Relationships>"
    )
}

/// A package of these files, packed.
pub fn package(files: &[(&str, &str)], options: SimpleFileOptions) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        writer.start_file(*name, options).expect("a file of the package");
        writer.write_all(text.as_bytes()).expect("memory writes");
    }
    writer.finish().expect("memory writes").into_inner()
}

/// The box as a 3MF file.
pub fn threemf() -> Vec<u8> {
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    package(&[("_rels/.rels", &relation("/3D/box.model")), ("3D/box.model", &threemf_box())], options)
}

/// The box as COLLADA in millimetres with Z up, its faces as `faces`. Two nodes hold it: the outer moves it, the inner turns
/// it by a quarter about Z.
pub fn collada(faces: &str) -> String {
    let places: Vec<String> = CORNERS.iter().flatten().map(ToString::to_string).collect();
    format!(
        r##"<?xml version="1.0" encoding="utf-8"?>
<COLLADA xmlns="http://www.collada.org/2005/11/COLLADASchema" version="1.4.1">
<asset><unit name="millimeter" meter="0.001"/><up_axis>Z_UP</up_axis></asset>
<library_effects><effect id="paint"><profile_COMMON><technique sid="common"><phong>
<diffuse><color sid="diffuse">1 0.5 0 1</color></diffuse></phong></technique></profile_COMMON></effect></library_effects>
<library_materials><material id="orange"><instance_effect url="#paint"/></material></library_materials>
<library_geometries><geometry id="shape" name="shape"><mesh>
<source id="places"><float_array id="array" count="24">{}</float_array>
<technique_common><accessor source="#array" count="8" stride="3"/></technique_common></source>
<source id="directions"><float_array id="ups" count="6">0 0 -1 0 0 1</float_array>
<technique_common><accessor source="#ups" count="2" stride="3"/></technique_common></source>
<vertices id="corners"><input semantic="POSITION" source="#places"/></vertices>
{faces}
</mesh></geometry></library_geometries>
<library_visual_scenes><visual_scene id="scene"><node id="outer"><translate>100 0 0</translate>
<node id="inner" name="box"><rotate>0 0 1 90</rotate><instance_geometry url="#shape"><bind_material><technique_common>
<instance_material symbol="paint-symbol" target="#orange"/></technique_common></bind_material></instance_geometry></node></node>
</visual_scene></library_visual_scenes>
<scene><instance_visual_scene url="#scene"/></scene>
</COLLADA>
"##,
        places.join(" ")
    )
}

/// The faces of the box as triangles without normals.
pub fn collada_triangles() -> String {
    let corners: Vec<String> = TRIANGLES.iter().flatten().map(ToString::to_string).collect();
    format!(
        "<triangles count=\"12\" material=\"paint-symbol\"><input semantic=\"VERTEX\" source=\"#corners\" offset=\"0\"/><p>{}</p></triangles>",
        corners.join(" ")
    )
}

/// The faces of the box as polygons: the bottom and the top with normals, the sides without.
pub const COLLADA_POLYGONS: &str = r##"<polylist count="2" material="paint-symbol">
<input semantic="VERTEX" source="#corners" offset="0"/><input semantic="NORMAL" source="#directions" offset="1"/>
<vcount>4 4</vcount><p>0 0 3 0 2 0 1 0  4 1 5 1 6 1 7 1</p></polylist>
<polygons count="4"><input semantic="VERTEX" source="#corners" offset="0"/>
<p>0 1 5 4</p><p>1 2 6 5</p><p>2 3 7 6</p><p>3 0 4 7</p></polygons>"##;

/// The faces of the box as fans and as a strip around its sides.
pub const COLLADA_STRIPS: &str = r##"<trifans count="2"><input semantic="VERTEX" source="#corners" offset="0"/>
<p>0 3 2 1</p><p>4 5 6 7</p></trifans>
<tristrips count="1"><input semantic="VERTEX" source="#corners" offset="0"/><p>4 0 5 1 6 2 7 3 4 0</p></tristrips>"##;
