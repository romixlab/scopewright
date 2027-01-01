//! A mesh that was read, as the 3D view draws it.

use egui::Color32;
use sw_mesh::Triangle;
use ve_view3d::Mesh;
use ve_view3d::glam::Vec3;
use ww_si::Count;

/// Most triangles of one mesh; a larger one is drawn coarse.
pub const MESH_TRIANGLES_MAX: Count<Triangle, u32> = Count::new(100_000);

/// A mesh of a file as the view takes it, each of its parts a face in its colour. One that `is_mirrored` by its scale has its
/// triangles the other way round, so that they still face outside.
#[must_use]
pub fn drawn(mesh: &sw_mesh::Mesh, colour: Color32, is_mirrored: bool) -> Mesh {
    let mut face_of_triangle = vec![0; mesh.triangles().len()];
    let mut face_colors = vec![colour];
    for part in mesh.parts() {
        if let Some(own) = part.colour
            && let Some(triangles) = face_of_triangle.get_mut(part.triangles.clone())
        {
            triangles.fill(face_colors.len() as u32);
            face_colors.push(Color32::from_rgb(own.r, own.g, own.b));
        }
    }
    let turned = |[a, b, c]: [u32; 3]| if is_mirrored { [a, c, b] } else { [a, b, c] };
    Mesh {
        positions: mesh.positions().iter().copied().map(Vec3::from_array).collect(),
        normals: mesh.normals().iter().copied().map(Vec3::from_array).collect(),
        triangles: mesh.triangles().iter().copied().map(turned).collect(),
        face_of_triangle,
        face_colors,
    }
}
