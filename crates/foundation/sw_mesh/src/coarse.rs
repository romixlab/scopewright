//! The coarse copy of a mesh: corners in one cell of a grid become one.

use crate::mesh::Mesh;
use crate::place::{Vector, difference, dot, facing, scaled, sum, wide};
use std::collections::{HashMap, HashSet};

/// Most triangles of a coarse copy.
pub const COARSE_TRIANGLES_MAX: usize = 5_000;

/// Cells along the longest side that are tried, finest first. Two cells a side have 8 corners in all, and those have at
/// most 112 triangles between them, so the last always fits.
const CELLS: [u32; 17] = [256, 192, 144, 108, 81, 61, 46, 34, 26, 19, 14, 11, 8, 6, 4, 3, 2];

impl Mesh {
    /// A copy of at most [`COARSE_TRIANGLES_MAX`] triangles, for small pictures.
    ///
    /// Corners near each other become one. A mesh that is small enough is copied as it is.
    #[must_use]
    pub fn coarse(&self) -> Self {
        of(self)
    }
}

/// The coarse copy of `mesh`.
fn of(mesh: &Mesh) -> Mesh {
    if mesh.triangles.len() <= COARSE_TRIANGLES_MAX {
        return mesh.clone();
    }
    let merged = CELLS.iter().find_map(|cells| merged(mesh, *cells));
    // tiny things far apart: every one of them falls into one cell
    merged.filter(|coarse| !coarse.triangles.is_empty()).unwrap_or_else(|| largest(mesh))
}

/// A mesh like `mesh` in what the file said, without a triangle.
fn empty(mesh: &Mesh) -> Mesh {
    Mesh::new(mesh.unit, mesh.up)
}

/// `mesh` with one corner in each cell; none for too many triangles.
fn merged(mesh: &Mesh, cells: u32) -> Option<Mesh> {
    let grid = Grid::new(mesh, cells);
    let mut seen = HashSet::new();
    let mut coarse = empty(mesh);
    for part in &mesh.parts {
        for triangle in mesh.triangles.get(part.triangles.clone()).unwrap_or_default() {
            let Some(corners) = grid.corners(*triangle) else { continue };
            if !seen.insert(from_least(corners)) {
                continue;
            }
            if coarse.triangles.len() == COARSE_TRIANGLES_MAX {
                return None;
            }
            let [a, b, c] = corners.map(|corner| grid.places.get(corner as usize).copied().unwrap_or_default());
            coarse.add_flat([a, b, c]);
        }
        coarse.end_part(&part.name, part.colour);
    }
    Some(coarse)
}

/// The same triangle with its least corner first: the back of a sheet stays another triangle than its front.
fn from_least([a, b, c]: [u32; 3]) -> [u32; 3] {
    if a < b && a < c {
        [a, b, c]
    } else if b < c {
        [b, c, a]
    } else {
        [c, a, b]
    }
}

/// The corners of a mesh sorted into cells.
struct Grid {
    /// The cell in use that each corner of the mesh lies in.
    cells: Vec<u32>,
    /// The middle of the corners in each cell in use.
    places: Vec<[f32; 3]>,
}

/// A corner that no triangle uses.
const UNUSED: u32 = u32::MAX;

impl Grid {
    fn new(mesh: &Mesh, along: u32) -> Self {
        let extent = mesh.extent();
        let longest = extent.sides().into_iter().fold(0.0, f64::max);
        let edge = longest / f64::from(along);
        let of = |at: Vector| difference(at, wide(extent.least)).map(|x| ((x / edge) as u32).min(along - 1));
        let mut cells = vec![UNUSED; mesh.positions.len()];
        let mut sums: Vec<(Vector, f64)> = Vec::new();
        let mut known: HashMap<[u32; 3], u32> = HashMap::new();
        for corner in mesh.triangles.iter().flatten().map(|corner| *corner as usize) {
            let (Some(cell), Some(at)) = (cells.get_mut(corner), mesh.positions.get(corner)) else {
                continue;
            };
            if *cell != UNUSED {
                continue;
            }
            *cell = *known.entry(of(wide(*at))).or_insert(sums.len() as u32);
            if *cell as usize == sums.len() {
                sums.push(([0.0; 3], 0.0));
            }
            if let Some((total, corners)) = sums.get_mut(*cell as usize) {
                *total = sum(*total, wide(*at));
                *corners += 1.0;
            }
        }
        let places = sums.into_iter().map(|(total, corners)| scaled(total, 1.0 / corners).map(|x| x as f32));
        Self { cells, places: places.collect() }
    }

    /// The cells of a triangle; none where two are the same.
    fn corners(&self, triangle: [u32; 3]) -> Option<[u32; 3]> {
        let [a, b, c] = triangle.map(|corner| self.cells.get(corner as usize).copied());
        let [a, b, c] = [a?, b?, c?];
        (a != b && b != c && c != a).then_some([a, b, c])
    }
}

/// The largest triangles of `mesh`, as many as a coarse copy may have.
fn largest(mesh: &Mesh) -> Mesh {
    let area = |triangle: &[u32; 3]| mesh.corners(*triangle).map_or(0.0, |corners| dot(facing(corners), facing(corners)));
    let mut order: Vec<usize> = (0..mesh.triangles.len()).collect();
    let at = |k: &usize| mesh.triangles.get(*k).map_or(0.0, area);
    order.sort_by(|a, b| at(b).total_cmp(&at(a)));
    order.truncate(COARSE_TRIANGLES_MAX);
    order.sort_unstable();
    let mut order = order.into_iter().peekable();
    let mut coarse = empty(mesh);
    for part in &mesh.parts {
        while let Some(k) = order.next_if(|k| part.triangles.contains(k)) {
            let corners = mesh
                .triangles
                .get(k)
                .map(|t| t.map(|corner| mesh.positions.get(corner as usize).copied().unwrap_or_default()));
            coarse.add_flat(corners.unwrap_or_default());
        }
        coarse.end_part(&part.name, part.colour);
    }
    coarse
}
