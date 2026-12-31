//! The coarse copy for small pictures.

use crate::{made, read, volume};
use sw_mesh::{COARSE_TRIANGLES_MAX, Format, Mesh};

/// A binary STL file of these triangles.
fn stl(triangles: &[[[f32; 3]; 3]]) -> Vec<u8> {
    let mut bytes = vec![0; 80];
    bytes.extend((triangles.len() as u32).to_le_bytes());
    for triangle in triangles {
        bytes.extend([0; 12]);
        bytes.extend(triangle.iter().flatten().flat_map(|x| x.to_le_bytes()));
        bytes.extend([0; 2]);
    }
    bytes
}

/// A ball of radius 10 in `rings` rings of twice as many squares.
fn ball(rings: usize) -> Mesh {
    use std::f32::consts::PI;
    let at = |ring: usize, step: usize| {
        let (down, round) = (PI * ring as f32 / rings as f32, PI * (step % (2 * rings)) as f32 / rings as f32);
        [10.0 * down.sin() * round.cos(), 10.0 * down.sin() * round.sin(), 10.0 * down.cos()]
    };
    let square = |k: usize| {
        let (ring, step) = (k / (2 * rings), k % (2 * rings));
        let [a, b, c, d] = [at(ring, step), at(ring + 1, step), at(ring + 1, step + 1), at(ring, step + 1)];
        [[a, b, c], [a, c, d]]
    };
    let triangles: Vec<_> = (0..2 * rings * rings).flat_map(square).collect();
    read(Format::Stl, &stl(&triangles)).expect("a ball")
}

#[test]
fn a_small_mesh_stays_as_it_is() {
    let mesh = read(Format::Stl, &made::stl()).expect("a box");
    assert_eq!(mesh.coarse(), mesh);
}

#[test]
fn a_ball_of_many_triangles_stays_a_ball() {
    let mesh = ball(100);
    assert!(mesh.triangles().len() > 30_000);
    let coarse = mesh.coarse();
    let triangles = coarse.triangles().len();
    assert!((1_000..=COARSE_TRIANGLES_MAX).contains(&triangles), "{triangles} triangles");
    let whole = 4.0 / 3.0 * std::f64::consts::PI * 1000.0;
    assert!((volume(&coarse) - whole).abs() < whole * 0.05, "{} instead of {whole}", volume(&coarse));
    assert_eq!((coarse.unit(), coarse.up()), (mesh.unit(), mesh.up()));
}

#[test]
fn tiny_things_far_apart_do_not_vanish() {
    let tiny = |k: usize| {
        let x = (k % 100) as f32 * 1000.0;
        let y = (k / 100) as f32 * 1000.0;
        [[x, y, 0.0], [x + 0.1, y, 0.0], [x, y + 0.1, 0.0]]
    };
    let triangles: Vec<_> = (0..6000).map(tiny).collect();
    let coarse = read(Format::Stl, &stl(&triangles)).expect("tiny triangles").coarse();
    assert_eq!(coarse.triangles().len(), COARSE_TRIANGLES_MAX);
}
