//! The inverse of the small matrices of a fit.
#![expect(clippy::indexing_slicing, reason = "every index runs below N, the length of the arrays")]

/// A square matrix, its rows.
pub(crate) type Square<const N: usize> = [[f64; N]; N];

/// The least pivot of a matrix with ones on its diagonal; below it the matrix has no inverse worth a number.
const PIVOT_MIN: f64 = 1e-13;

/// The inverse of `of`, a symmetric matrix with a diagonal above 0; None where it has none.
pub(crate) fn inverse<const N: usize>(of: &Square<N>) -> Option<Square<N>> {
    let scale = scales(of)?;
    let mut left = *of;
    scale_by(&mut left, &scale);
    let mut right = [[0.0; N]; N];
    for (row, cells) in right.iter_mut().enumerate() {
        cells[row] = 1.0;
    }
    for at in 0..N {
        // the matrix is positive: its own diagonal serves as the pivot
        let pivot = left[at][at];
        if !(pivot.is_finite() && pivot > PIVOT_MIN) {
            return None;
        }
        for column in 0..N {
            left[at][column] /= pivot;
            right[at][column] /= pivot;
        }
        clear(&mut left, &mut right, at);
    }
    scale_by(&mut right, &scale);
    Some(right)
}

/// What gives `of` ones on its diagonal; None where a number there is not above 0.
fn scales<const N: usize>(of: &Square<N>) -> Option<[f64; N]> {
    let mut scale = [0.0; N];
    for (at, scale) in scale.iter_mut().enumerate() {
        let own = of[at][at];
        if !(own.is_finite() && own > 0.0) {
            return None;
        }
        *scale = 1.0 / libm::sqrt(own);
    }
    Some(scale)
}

/// Multiplies each number of `matrix` by the scales of its row and its column.
fn scale_by<const N: usize>(matrix: &mut Square<N>, scale: &[f64; N]) {
    for row in 0..N {
        for column in 0..N {
            matrix[row][column] *= scale[row] * scale[column];
        }
    }
}

/// Takes row `at` off all others, so that their column `at` is 0.
fn clear<const N: usize>(left: &mut Square<N>, right: &mut Square<N>, at: usize) {
    for row in (0..N).filter(|row| *row != at) {
        let factor = left[row][at];
        for column in 0..N {
            left[row][column] -= factor * left[at][column];
            right[row][column] -= factor * right[at][column];
        }
    }
}

/// `matrix` times `vector`.
pub(crate) fn times<const N: usize>(matrix: &Square<N>, vector: &[f64; N]) -> [f64; N] {
    matrix.map(|row| row.iter().zip(vector).map(|(a, b)| a * b).sum())
}
