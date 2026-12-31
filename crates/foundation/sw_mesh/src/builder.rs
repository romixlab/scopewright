//! Fills a mesh from a file within the limits.

use crate::mesh::{Colour, Mesh, Note, Unit, UpAxis, kept};
use crate::place::{Vector, direction, dot, facing, sum};
use crate::{Format, Limits, MeshError};
use exact_units::Count;

/// Fills a mesh. A part is started, then gets its triangles.
pub(crate) struct Builder {
    limits: Limits,
    mesh: Mesh,
    /// The name and colour of the part that is being filled.
    open: (String, Option<Colour>),
    /// Parts started, those that stayed empty among them.
    started: u32,
    /// Triangles without an area.
    no_area: u32,
}

impl Builder {
    pub(crate) const fn new(limits: Limits, unit: Option<Unit>, up: Option<UpAxis>) -> Self {
        Self {
            limits,
            mesh: Mesh::new(unit, up),
            open: (String::new(), None),
            started: 0,
            no_area: 0,
        }
    }

    pub(crate) fn note(&mut self, note: Note) {
        self.mesh.note(note);
    }

    /// Starts a part; the triangles from here on are its own.
    pub(crate) fn part(&mut self, name: &str, colour: Option<Colour>) -> Result<(), MeshError> {
        let most = self.limits.parts_max.get();
        if self.started >= most {
            return Err(MeshError::TooMany { what: "parts", most });
        }
        self.started += 1;
        self.mesh.end_part(&self.open.0, self.open.1);
        self.open = (crate::error::shown(name), colour);
        Ok(())
    }

    /// Whether so many more triangles still fit: asked before the memory for them is taken.
    pub(crate) fn room_for(&self, triangles: u64) -> Result<(), MeshError> {
        let most = self.limits.triangles_max.get();
        let seen = self.mesh.triangles.len() as u64 + u64::from(self.no_area);
        if seen.saturating_add(triangles) > u64::from(most) {
            return Err(MeshError::TooMany { what: "triangles", most });
        }
        Ok(())
    }

    fn room_for_vertices(&self, vertices: usize) -> Result<(), MeshError> {
        let most = self.limits.vertices_max.get();
        if self.mesh.positions.len() + vertices > most as usize {
            return Err(MeshError::TooMany { what: "corners", most });
        }
        Ok(())
    }

    /// Adds a corner that triangles share. One without a normal gets it from its triangles.
    pub(crate) fn vertex(&mut self, at: Vector, normal: Option<Vector>) -> Result<u32, MeshError> {
        self.room_for_vertices(1)?;
        let vertex = self.mesh.positions.len() as u32;
        self.mesh.positions.push(kept(at)?);
        let normal = normal.and_then(direction).unwrap_or_default();
        self.mesh.normals.push(normal.map(|x| x as f32));
        Ok(vertex)
    }

    /// Adds a triangle between corners of [`Self::vertex`].
    pub(crate) fn triangle(&mut self, triangle: [u32; 3]) -> Result<(), MeshError> {
        self.room_for(1)?;
        let corners = self.mesh.corners(triangle).ok_or(MeshError::missing("the corner of a triangle"))?;
        if direction(facing(corners)).is_some() {
            self.mesh.triangles.push(triangle);
        } else {
            self.no_area += 1;
        }
        Ok(())
    }

    /// Adds a triangle with corners of its own, which face as it does.
    pub(crate) fn flat(&mut self, [a, b, c]: [Vector; 3]) -> Result<(), MeshError> {
        self.room_for(1)?;
        self.room_for_vertices(3)?;
        if !self.mesh.add_flat([kept(a)?, kept(b)?, kept(c)?]) {
            self.no_area += 1;
        }
        Ok(())
    }

    /// The mesh; `format` says what the file was.
    pub(crate) fn finish(mut self, format: Format) -> Result<Mesh, MeshError> {
        self.mesh.end_part(&self.open.0, self.open.1);
        if self.mesh.triangles.is_empty() {
            return Err(MeshError::Empty(format));
        }
        if self.no_area > 0 {
            self.mesh.note(Note::NoArea(Count::new(self.no_area)));
        }
        fill_normals(&mut self.mesh);
        Ok(self.mesh)
    }
}

/// Gives each corner without a normal the mean of what its triangles face, larger ones counting more.
fn fill_normals(mesh: &mut Mesh) {
    let is_missing = |normal: &[f32; 3]| *normal == [0.0; 3];
    if !mesh.normals.iter().any(is_missing) {
        return;
    }
    let mut sums = vec![[0.0; 3]; mesh.normals.len()];
    for triangle in &mesh.triangles {
        let Some(faced) = mesh.corners(*triangle).map(facing) else {
            continue;
        };
        for corner in triangle {
            if let Some(total) = sums.get_mut(*corner as usize) {
                *total = sum(*total, faced);
            }
        }
    }
    for (normal, faced) in mesh.normals.iter_mut().zip(sums) {
        if is_missing(normal) {
            // the sides of a thin sheet cancel out, and a corner no triangle uses has none: any direction will do
            *normal = direction(faced).unwrap_or([0.0, 0.0, 1.0]).map(|x| x as f32);
        }
    }
}

/// Splits a flat face of many corners into triangles, each three places in `corners`.
///
/// They go out from the first corner from which all of them face as the face does; false where there is no such corner
/// among the first [`STARTS_MAX`], and the first is taken.
pub(crate) fn fan(corners: &[Vector], out: &mut Vec<[usize; 3]>) -> bool {
    out.clear();
    let many = corners.len();
    let place = |k: usize| corners.get(k % many.max(1)).copied().unwrap_or_default();
    let faced = (1..many).fold([0.0; 3], |total, k| sum(total, facing([place(0), place(k), place(k + 1)])));
    let faced = direction(faced).unwrap_or_default();
    let is_whole = |start: usize| {
        (1..many.saturating_sub(1)).all(|k| {
            let one = direction(facing([place(start), place(start + k), place(start + k + 1)])).unwrap_or_default();
            dot(one, faced) >= 0.0
        })
    };
    let start = (0..many.min(STARTS_MAX)).find(|start| is_whole(*start));
    let from = start.unwrap_or(0);
    out.extend((1..many.saturating_sub(1)).map(|k| [from, (from + k) % many, (from + k + 1) % many]));
    start.is_some()
}

/// Most corners of a face that [fan] tries as the one all triangles share.
const STARTS_MAX: usize = 32;

/// Runs of triangles in one colour, `None` for triangles without one: a part for each colour, in the order of the colours.
pub(crate) fn by_colour(colours: &[Option<Colour>]) -> Vec<(Option<Colour>, Vec<u32>)> {
    let mut order: Vec<u32> = (0..colours.len() as u32).collect();
    let colour = |k: &u32| colours.get(*k as usize).copied().flatten();
    order.sort_by_key(colour);
    order
        .chunk_by(|a, b| colour(a) == colour(b))
        .map(|run| (run.first().and_then(colour), run.to_vec()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dent_is_filled_from_the_corner_that_sees_all() {
        // an arrow head: only its tip and its dent see every corner
        let head = [[0.0, 0.0, 0.0], [-2.0, -2.0, 0.0], [0.0, 3.0, 0.0], [2.0, -2.0, 0.0]].map(|[x, y, z]: Vector| [x, -y, z]);
        let mut triangles = Vec::new();
        assert!(fan(&head, &mut triangles));
        let area = |t: &[usize; 3]| facing(t.map(|k| head.get(k).copied().unwrap_or_default()))[2] / 2.0;
        assert_eq!(triangles.iter().map(area).sum::<f64>().abs(), 6.0);
        assert!(triangles.iter().all(|t| area(t) > 0.0) || triangles.iter().all(|t| area(t) < 0.0));
    }

    #[test]
    fn a_face_of_few_corners_is_no_triangle() {
        let mut triangles = Vec::new();
        for corners in [&[][..], &[[0.0; 3]], &[[0.0; 3], [1.0; 3]]] {
            fan(corners, &mut triangles);
            assert_eq!(triangles, [[0; 3]; 0]);
        }
    }

    #[test]
    fn a_corner_without_a_normal_gets_one() {
        let mut builder = Builder::new(Limits::default(), None, None);
        let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let given = [None, Some([0.0; 3]), Some([0.0, 0.0, -5.0])];
        for (at, normal) in corners.iter().zip(given) {
            builder.vertex(*at, normal).expect("a corner");
        }
        builder.triangle([0, 1, 2]).expect("a triangle");
        let mesh = builder.finish(Format::Stl).expect("a mesh");
        assert_eq!(mesh.normals(), [[0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]]);
        assert_eq!(mesh.parts().iter().map(|part| part.triangles.len()).collect::<Vec<_>>(), [1]);
    }
}
