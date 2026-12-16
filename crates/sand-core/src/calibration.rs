//! Calibration géométrique Kinect <-> Projecteur.
//!
//! Inclut :
//! - Le quadrilatère de projection 4 coins (`QuadCorners`) pour aligner rapidement le bac au projecteur
//! - Le solveur 3D->2D DLT à 11 inconnues (`solve_dlt_3d_to_2d`), porté de
//!   `KinectProjectorCalibration.cpp` (`Magic-Sand-old`), prêt pour la calibration automatique Phase 2.

/// Quatre coins normalisés `[0..1]` définissant la zone projetée :
/// `[haut-gauche, haut-droite, bas-droite, bas-gauche]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuadCorners {
    pub tl: [f32; 2],
    pub tr: [f32; 2],
    pub br: [f32; 2],
    pub bl: [f32; 2],
    pub flip_x: bool,
    pub flip_y: bool,
}

impl Default for QuadCorners {
    fn default() -> Self {
        Self {
            tl: [0.0, 0.0],
            tr: [1.0, 0.0],
            br: [1.0, 1.0],
            bl: [0.0, 1.0],
            flip_x: false,
            flip_y: false,
        }
    }
}

/// Résout le système linéaire DLT à 11 inconnues (exactement comme `ofxKinectProjectorToolkit::calibrate`)
/// reliant des points 3D monde `(X, Y, Z)` à des pixels projecteur `(u, v)`.
///
/// Retourne les 11 coefficients `[c0..c10]` tels que :
/// `u = (c0*X + c1*Y + c2*Z + c3) / (c8*X + c9*Y + c10*Z + 1)`
/// `v = (c4*X + c5*Y + c6*Z + c7) / (c8*X + c9*Y + c10*Z + 1)`
pub fn solve_dlt_3d_to_2d(world_pts: &[[f64; 3]], proj_pts: &[[f64; 2]]) -> Option<[f64; 11]> {
    let n = world_pts.len();
    if n < 6 || n != proj_pts.len() {
        return None;
    }

    // Construit les équations normales A^T A x = A^T y (11x11).
    let mut ata = [[0.0f64; 11]; 11];
    let mut aty = [0.0f64; 11];

    for i in 0..n {
        let [x, y, z] = world_pts[i];
        let [u, v] = proj_pts[i];

        let row_u = [x, y, z, 1.0, 0.0, 0.0, 0.0, 0.0, -x * u, -y * u, -z * u];
        let row_v = [0.0, 0.0, 0.0, 0.0, x, y, z, 1.0, -x * v, -y * v, -z * v];

        for r in 0..11 {
            aty[r] += row_u[r] * u + row_v[r] * v;
            for c in 0..11 {
                ata[r][c] += row_u[r] * row_u[c] + row_v[r] * row_v[c];
            }
        }
    }

    solve_linear_11(ata, aty)
}

/// Projette un point 3D `(X, Y, Z)` en coordonnées 2D projecteur `(u, v)` à partir des 11 coefficients DLT.
pub fn project_dlt(coeffs: &[f64; 11], pt: [f64; 3]) -> [f64; 2] {
    let [x, y, z] = pt;
    let denom = coeffs[8] * x + coeffs[9] * y + coeffs[10] * z + 1.0;
    let u = (coeffs[0] * x + coeffs[1] * y + coeffs[2] * z + coeffs[3]) / denom;
    let v = (coeffs[4] * x + coeffs[5] * y + coeffs[6] * z + coeffs[7]) / denom;
    [u, v]
}

fn solve_linear_11(mut a: [[f64; 11]; 11], mut b: [f64; 11]) -> Option<[f64; 11]> {
    for col in 0..11 {
        let mut pivot = col;
        for row in (col + 1)..11 {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);

        let diag = a[col][col];
        for cell in a[col].iter_mut().skip(col) {
            *cell /= diag;
        }
        b[col] /= diag;

        let pivot_row = a[col];
        for row in 0..11 {
            if row == col {
                continue;
            }
            let factor = a[row][col];
            for (dst, &src) in a[row].iter_mut().zip(pivot_row.iter()).skip(col) {
                *dst -= factor * src;
            }
            b[row] -= factor * b[col];
        }
    }
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dlt_recovers_exact_projection_matrix() {
        let gt = [1.2, 0.05, -0.1, 320.0, -0.04, 1.15, 0.08, 240.0, 0.0002, -0.0001, 0.0005];
        let world = [
            [-200.0, -150.0, 800.0],
            [200.0, -150.0, 820.0],
            [200.0, 150.0, 810.0],
            [-200.0, 150.0, 790.0],
            [-100.0, -80.0, 950.0],
            [120.0, 90.0, 960.0],
            [0.0, 0.0, 880.0],
            [50.0, -120.0, 910.0],
        ];
        let proj: Vec<[f64; 2]> = world.iter().map(|&p| project_dlt(&gt, p)).collect();

        let solved = solve_dlt_3d_to_2d(&world, &proj).expect("DLT solve");
        for i in 0..11 {
            assert!((solved[i] - gt[i]).abs() < 1e-5, "coeff {i} mismatch");
        }
    }
}
