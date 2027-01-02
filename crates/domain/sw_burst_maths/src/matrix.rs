//! The inverse of the small matrices of a fit.
#![expect(clippy::indexing_slicing, reason = "every index runs below N, the length of the arrays")]

/// A square matrix, its rows.
pub(crate) type Square<const N: usize> = [[f64; N]; N];

/// The least pivot of a matrix with ones on its diagonal; below it the matrix has no inverse worth a number.
const PIVOT_MIN: f64 = 1e-13;

/// The inverse of `of`, a symmetric matrix with a diagonal above 0; None where it has none.
pub(crate) fn inverse<const N: usize>(of: &Square<N>) -> Option<Square<N>> {
    let mut scale = [0.0; N];
    for (at, scale) in scale.iter_mut().enumerate() {
        let own = of[at][at];
        if !(own.is_finite() && own > 0.0) {
            return None;
        }
        *scale = 1.0 / libm::sqrt(own);
    }
    let mut left = *of;
    let mut right = [[0.0; N]; N];
    for row in 0..N {
        right[row][row] = 1.0;
        for column in 0..N {
            left[row][column] *= scale[row] * scale[column];
        }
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
    for row in 0..N {
        for column in 0..N {
            right[row][column] *= scale[row] * scale[column];
        }
    }
    Some(right)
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
