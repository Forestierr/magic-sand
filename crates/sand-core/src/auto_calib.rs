//! Calibration automatique par cibles lumineuses (lumière structurée simple).
//!
//! Principe (beaucoup plus robuste qu'un damier OpenCV sur du sable granuleux) :
//! 1. Le projecteur affiche un écran noir -> la Kinect capture une image RGB de référence (`dark_rgb`).
//! 2. Le projecteur affiche successivement 4 disques blancs à 4 positions connues
//!    (Haut-Gauche `(0.2, 0.2)`, Haut-Droite `(0.8, 0.2)`, Bas-Droite `(0.8, 0.8)`, Bas-Gauche `(0.2, 0.8)`).
//! 3. Pour chaque cible, on soustrait `dark_rgb` de `spot_rgb` et on calcule le centroïde
//!    du pic lumineux en pixels Kinect `(x, y)`.
//! 4. À partir des 4 points détectés, on déduit automatiquement l'orientation (`flip_x`, `flip_y`)
//!    et la zone exacte du projecteur dans l'image Kinect (`Roi`).

use crate::filter::Roi;

/// Coordonnées normalisées des 4 cibles projetées sur l'écran du projecteur :
/// `[TL, TR, BR, BL]`.
pub const CALIB_SPOT_TARGETS: [[f32; 2]; 4] = [
    [0.20, 0.20],
    [0.80, 0.20],
    [0.80, 0.80],
    [0.20, 0.80],
];

/// Résultat de détection d'une cible lumineuse unique.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetectedSpot {
    pub x: f32,
    pub y: f32,
    /// Contraste maximal mesuré (0..255).
    pub peak_delta: f32,
    /// Nombre de pixels au-dessus du seuil.
    pub pixel_count: usize,
}

/// Résultat global de la calibration par 4 cibles lumineuses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoSpotResult {
    pub spots: [DetectedSpot; 4],
    pub roi: Roi,
    pub flip_x: bool,
    pub flip_y: bool,
}

/// Détecte le centre `(x, y)` d'une cible lumineuse en comparant `spot_rgb` à `dark_rgb`.
/// Retourne `None` si aucun contraste suffisant n'est détecté (ex. projecteur éteint ou caché).
pub fn detect_bright_spot(
    dark_rgb: &[u8],
    spot_rgb: &[u8],
    width: u32,
    height: u32,
) -> Option<DetectedSpot> {
    let w = width as usize;
    let h = height as usize;
    let expected = w * h * 3;
    if dark_rgb.len() != expected || spot_rgb.len() != expected {
        return None;
    }

    // 1. Calcule la différence positive de luminance et trouve le pic maximal.
    let mut diff = vec![0.0f32; w * h];
    let mut max_delta = 0.0f32;
    let mut peak_x = 0usize;
    let mut peak_y = 0usize;

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let i = (row + x) * 3;
            let lum_dark =
                0.299 * dark_rgb[i] as f32 + 0.587 * dark_rgb[i + 1] as f32 + 0.114 * dark_rgb[i + 2] as f32;
            let lum_spot =
                0.299 * spot_rgb[i] as f32 + 0.587 * spot_rgb[i + 1] as f32 + 0.114 * spot_rgb[i + 2] as f32;
            let d = (lum_spot - lum_dark).max(0.0);
            diff[row + x] = d;
            if d > max_delta {
                max_delta = d;
                peak_x = x;
                peak_y = y;
            }
        }
    }

    // Seuil minimal de contraste pour éviter les faux positifs dus au bruit caméra.
    if max_delta < 28.0 {
        return None;
    }

    // 2. Calcule le centre de masse pondéré dans une fenêtre locale autour du pic (±60 px)
    //    pour ignorer d'éventuels reflets lointains.
    let threshold = (max_delta * 0.55).max(18.0);
    let radius = 64usize;
    let x0 = peak_x.saturating_sub(radius);
    let x1 = (peak_x + radius + 1).min(w);
    let y0 = peak_y.saturating_sub(radius);
    let y1 = (peak_y + radius + 1).min(h);

    let mut sum_w = 0.0f64;
    let mut sum_x = 0.0f64;
    let mut sum_y = 0.0f64;
    let mut count = 0usize;

    for y in y0..y1 {
        let row = y * w;
        for x in x0..x1 {
            let d = diff[row + x];
            if d >= threshold {
                let weight = (d - threshold + 1.0) as f64;
                sum_w += weight;
                sum_x += x as f64 * weight;
                sum_y += y as f64 * weight;
                count += 1;
            }
        }
    }

    if count < 10 || sum_w <= 0.0 {
        return None;
    }

    Some(DetectedSpot {
        x: (sum_x / sum_w) as f32,
        y: (sum_y / sum_w) as f32,
        peak_delta: max_delta,
        pixel_count: count,
    })
}

/// Extrapole la zone complète du projecteur (`[0..1]×[0..1]`) dans l'image Kinect
/// ainsi que les inversions `flip_x` / `flip_y` à partir des 4 cibles détectées (`TL, TR, BR, BL`).
pub fn solve_from_four_spots(
    spots: [DetectedSpot; 4],
    frame_w: u32,
    frame_h: u32,
) -> Option<AutoSpotResult> {
    let [tl, tr, br, bl] = spots;

    // Direction horizontale moyenne (TL->TR et BL->BR) et verticale moyenne (TL->BL et TR->BR).
    let dx = 0.5 * ((tr.x - tl.x) + (br.x - bl.x));
    let dy = 0.5 * ((bl.y - tl.y) + (br.y - tr.y));

    if dx.abs() < 30.0 || dy.abs() < 30.0 {
        return None;
    }

    let flip_x = dx < 0.0;
    let flip_y = dy < 0.0;

    // Les cibles sont projetées à 20% et 80% (écart = 60% de la largeur/hauteur totale).
    // On extrapole donc de 1/3 de la largeur/hauteur de chaque côté pour retrouver [0%..100%].
    let cx = 0.25 * (tl.x + tr.x + br.x + bl.x);
    let cy = 0.25 * (tl.y + tr.y + br.y + bl.y);
    let full_w = dx.abs() / 0.60;
    let full_h = dy.abs() / 0.60;

    let min_x = (cx - full_w * 0.5).clamp(0.0, frame_w as f32 - 32.0);
    let min_y = (cy - full_h * 0.5).clamp(0.0, frame_h as f32 - 32.0);
    let max_x = (cx + full_w * 0.5).clamp(min_x + 32.0, frame_w as f32);
    let max_y = (cy + full_h * 0.5).clamp(min_y + 32.0, frame_h as f32);

    let roi = Roi {
        x: min_x.round() as u32,
        y: min_y.round() as u32,
        width: (max_x - min_x).round() as u32,
        height: (max_y - min_y).round() as u32,
    }
    .clamped(frame_w, frame_h);

    Some(AutoSpotResult {
        spots,
        roi,
        flip_x,
        flip_y,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw_disk(buf: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, r: f32) {
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                if d <= r {
                    let i = (y * w + x) * 3;
                    buf[i] = 240;
                    buf[i + 1] = 240;
                    buf[i + 2] = 240;
                }
            }
        }
    }

    #[test]
    fn detects_spots_and_recovers_roi_and_flip() {
        let w = 160usize;
        let h = 120usize;
        let dark = vec![20u8; w * h * 3];

        // Simule un projecteur retourné horizontalement couvrant x=[20..140], y=[10..110]
        // Donc TL projeté (0.2, 0.2) tombe à x = 140 - 0.2*120 = 116, y = 10 + 0.2*100 = 30.
        let targets_px = [(116.0, 30.0), (44.0, 30.0), (44.0, 90.0), (116.0, 90.0)];
        let mut detected = Vec::new();
        for (cx, cy) in targets_px {
            let mut spot = dark.clone();
            draw_disk(&mut spot, w, h, cx, cy, 6.0);
            let s = detect_bright_spot(&dark, &spot, w as u32, h as u32).expect("detect spot");
            assert!((s.x - cx).abs() < 1.0);
            assert!((s.y - cy).abs() < 1.0);
            detected.push(s);
        }

        let res = solve_from_four_spots(
            [detected[0], detected[1], detected[2], detected[3]],
            w as u32,
            h as u32,
        )
        .expect("solve");
        assert!(res.flip_x);
        assert!(!res.flip_y);
        assert!((res.roi.x as i32 - 20).abs() <= 2);
        assert!((res.roi.width as i32 - 120).abs() <= 3);
        assert!((res.roi.y as i32 - 10).abs() <= 2);
        assert!((res.roi.height as i32 - 100).abs() <= 3);
    }
}
