//! What must hold for any bytes, shared by the fuzz targets `mesh_*` and the tests.

use exact_units::{Bytes, Count};
use std::io::{Cursor, Write as _};
use sw_mesh::{COARSE_TRIANGLES_MAX, COORDINATE_MAX, Format, Limits, MemoryFolder, Mesh, read};

/// Limits small enough for a fuzzer to reach, and large enough for a coarse copy to differ.
pub fn limits() -> Limits {
    Limits {
        file_max: Bytes::new(1 << 20),
        unpacked_max: Bytes::new(1 << 20),
        triangles_max: Count::new(20_000),
        vertices_max: Count::new(60_000),
        parts_max: Count::new(200),
        depth_max: Count::new(8),
    }
}

/// Reads bytes as a file of `format`. A text as 3MF is the model file of a package, so that a change in it is no wrong
/// checksum; the files beside a glTF or OBJ file are `box.bin` and `box.mtl`, with what stands after the first byte 0.
///
/// # Panics
///
/// When a mesh breaks a promise of [`Mesh`]: what the fuzzer looks for.
pub fn check(format: Format, data: &[u8]) -> Option<Mesh> {
    let mut folder = MemoryFolder::default();
    let packed;
    let bytes = match format {
        Format::ThreeMf if data.starts_with(b"<") => {
            packed = package(data);
            &packed
        }
        Format::Obj | Format::Gltf if !data.starts_with(b"glTF") => {
            let (text, beside) = data.split_at(data.iter().position(|byte| *byte == 0).unwrap_or(data.len()));
            let beside = beside.get(1..).unwrap_or_default();
            folder.files.insert("box.bin".to_owned(), beside.to_vec());
            folder.files.insert("box.mtl".to_owned(), beside.to_vec());
            text
        }
        _ => data,
    };
    let mesh = read(format, bytes, &folder, &limits()).map_err(|why| why.to_string()).ok()?;
    promises(&mesh);
    assert!(mesh.triangles().len() <= limits().triangles_max.get() as usize, "more triangles than allowed");
    let coarse = mesh.coarse();
    promises(&coarse);
    assert!(
        coarse.triangles().len() <= COARSE_TRIANGLES_MAX,
        "a coarse copy of {} triangles",
        coarse.triangles().len()
    );
    assert!(!mesh.size_text().is_empty(), "no size");
    Some(mesh)
}

/// A package with this model file, not packed.
fn package(model: &[u8]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    writer.start_file("3D/3dmodel.model", options).expect("a file of the package");
    writer.write_all(model).expect("memory writes");
    writer.finish().expect("memory writes").into_inner()
}

/// Checks what the docs of [`Mesh`] promise.
fn promises(mesh: &Mesh) {
    let far = COORDINATE_MAX as f32;
    assert!(mesh.positions().iter().flatten().all(|x| x.abs() <= far), "a corner at no place");
    assert_eq!(mesh.positions().len(), mesh.normals().len(), "a corner without a normal");
    for [x, y, z] in mesh.normals() {
        let length = (x * x + y * y + z * z).sqrt();
        assert!((length - 1.0).abs() < 1e-3, "a normal of length {length}");
    }
    assert!(!mesh.triangles().is_empty(), "a mesh of nothing");
    let corners = mesh.positions().len();
    assert!(
        mesh.triangles().iter().flatten().all(|corner| (*corner as usize) < corners),
        "a corner that is not there"
    );
    let mut end = 0;
    for part in mesh.parts() {
        assert_eq!(part.triangles.start, end, "a gap between parts");
        assert!(part.triangles.end > end, "a part of nothing");
        end = part.triangles.end;
    }
    assert_eq!(end, mesh.triangles().len(), "triangles without a part");
}
