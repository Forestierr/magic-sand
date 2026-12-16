//! Modèle du plan de base du bac à sable (ajustement par moindres carrés) et calcul d'élévation.
//!
//! Permet de compenser automatiquement l'inclinaison de la Kinect au-dessus du bac à sable :
//! une fois le sable aplati, un clic sur « Calibrer le sol plat » ajuste un plan
//! `z_base(x, y) = a*x + b*y + c` (en mm).
//! L'élévation d'un point `(x, y)` mesuré à `depth_mm` vaut alors :
//! `elevation_mm = z_base(x, y) - depth_mm + sea_level_offset_mm`.
//! (Positive = montagne au-dessus du niveau de la mer ; négative = eau / vallée.)

use crate::filter::Roi;

/// Plan de référence du bac à sable en coordonnées image Kinect `(x, y)` -> distance `z_base` (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BasePlane {
    pub slope_x: f32,
    pub slope_y: f32,
    pub intercept_mm: f32,
    pub calibrated: bool,
}

impl Default for BasePlane {
    fn default() -> Self {
        Self {
            slope_x: 0.0,
            slope_y: 0.0,
            intercept_mm: 1000.0,
            calibrated: false,
        }
    }
}

impl BasePlane {
    /// Distance attendue du plan de base (en mm) au pixel `(x, y)`.
    #[inline]
    pub fn expected_depth_mm(&self, x: f32, y: f32) -> f32 {
        self.slope_x * x + self.slope_y * y + self.intercept_mm
    }

    /// Élévation (en mm) par rapport au plan de base + décalage manuel « niveau de l'eau ».
    /// Retourne `None` si la profondeur est invalide (`<= 0.0`).
    #[inline]
    pub fn elevation_mm(&self, x: f32, y: f32, depth_mm: f32, sea_level_offset_mm: f32) -> Option<f32> {
        if depth_mm <= 0.0 {
            return None;
        }
        Some(self.expected_depth_mm(x, y) - depth_mm + sea_level_offset_mm)
    }

    /// Ajuste un plan par moindres carrés sur les pixels valides à l'intérieur de la ROI.
    /// Filtre d'abord les valeurs aberrantes autour de la médiane (±300 mm) pour rester robuste.
    pub fn fit_from_depth(depth_mm: &[f32], width: u32, height: u32, roi: Roi) -> Option<Self> {
        let w = width as usize;
        let roi = roi.clamped(width, height);
        if depth_mm.len() != w * height as usize {
            return None;
        }

        // 1. Collecte rapide (sous-échantillonnage pas 2) pour calculer la médiane robuste.
        let mut samples = Vec::new();
        for y in (roi.min_y()..roi.max_y()).step_by(2) {
            let row = y * w;
            for x in (roi.min_x()..roi.max_x()).step_by(2) {
                let d = depth_mm[row + x];
                if d > 300.0 && d < 6000.0 {
                    samples.push(d);
                }
            }
        }
        if samples.len() < 32 {
            return None;
        }
        samples.sort_by(|a, b| a.total_cmp(b));
        let median = samples[samples.len() / 2];

        // 2. Équations normales 3x3 : minimiser sum((a*x + b*y + c - d)^2)
        //    sur les points dans [median - 300, median + 300].
        let mut s_xx = 0.0f64;
        let mut s_xy = 0.0f64;
        let mut s_x = 0.0f64;
        let mut s_yy = 0.0f64;
        let mut s_y = 0.0f64;
        let mut s_1 = 0.0f64;
        let mut s_xd = 0.0f64;
        let mut s_yd = 0.0f64;
        let mut s_d = 0.0f64;

        for y in (roi.min_y()..roi.max_y()).step_by(2) {
            let row = y * w;
            let yf = y as f64;
            for x in (roi.min_x()..roi.max_x()).step_by(2) {
                let d = depth_mm[row + x];
                if d > 300.0 && (d - median).abs() <= 300.0 {
                    let xf = x as f64;
                    let df = d as f64;
                    s_xx += xf * xf;
                    s_xy += xf * yf;
                    s_x += xf;
                    s_yy += yf * yf;
                    s_y += yf;
                    s_1 += 1.0;
                    s_xd += xf * df;
                    s_yd += yf * df;
                    s_d += df;
                }
            }
        }

        if s_1 < 32.0 {
            return None;
        }

        let mat = [
            [s_xx, s_xy, s_x],
            [s_xy, s_yy, s_y],
            [s_x, s_y, s_1],
        ];
        let rhs = [s_xd, s_yd, s_d];

        let [a, b, c] = solve_3x3(mat, rhs)?;
        Some(Self {
            slope_x: a as f32,
            slope_y: b as f32,
            intercept_mm: c as f32,
            calibrated: true,
        })
    }
}

fn solve_3x3(mut a: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let mut pivot = col;
        for row in (col + 1)..3 {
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
        for row in 0..3 {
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
    fn fits_tilted_plane_accurately() {
        let w = 64u32;
        let h = 48u32;
        let mut depth = vec![0.0f32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                depth[(y * w + x) as usize] = 1050.0 + 0.4 * x as f32 - 0.25 * y as f32;
            }
        }
        // Ajoute quelques pixels aberrants
        depth[0] = 0.0;
        depth[10] = 3500.0;

        let plane = BasePlane::fit_from_depth(&depth, w, h, Roi::full(w, h)).expect("fit");
        assert!((plane.slope_x - 0.4).abs() < 1e-3);
        assert!((plane.slope_y - (-0.25)).abs() < 1e-3);
        assert!((plane.intercept_mm - 1050.0).abs() < 1e-2);
        // Une bosse 50 mm plus proche de la Kinect a une élévation de +50 mm.
        let elev = plane.elevation_mm(10.0, 10.0, plane.expected_depth_mm(10.0, 10.0) - 50.0, 0.0);
        assert!((elev.unwrap() - 50.0).abs() < 1e-2);
    }
}
