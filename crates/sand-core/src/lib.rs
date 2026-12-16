//! Cœur algorithmique de Magic Sand v2 (indépendant du matériel et de l'interface).
//!
//! Modules :
//! - `filter` : filtrage temporel, spatial, inpainting et champ de gradients (porté de `KinectGrabber`)
//! - `plane` : ajustement du plan de base du bac à sable et calcul d'élévation en mm
//! - `calibration` : coins projecteur + solveur DLT 3D→2D (porté de `KinectProjectorCalibration`)
//! - `colormap` : chargement des palettes XML `Magic-Sand-old` et thèmes classe
//! - `simulator` : bac à sable virtuel interactif (pour tester sans Kinect)

pub mod aruco;
pub mod auto_calib;
pub mod calibration;
pub mod colormap;
pub mod filter;
pub mod games;
pub mod plane;
pub mod simulator;

pub use aruco::{
    marker_grid_6x6, ArucoConfig, ArucoDetector, MarkerBinding, MarkerRegistry, MarkerRole,
    MarkerTracker, RawMarkerDetection, TrackedMarker, DEFAULT_MARKER_BINDINGS, DICT_4X4_50_LEN,
};
pub use auto_calib::{
    detect_bright_spot, solve_from_four_spots, AutoSpotResult, DetectedSpot, CALIB_SPOT_TARGETS,
};
pub use calibration::{project_dlt, solve_dlt_3d_to_2d, QuadCorners};
pub use colormap::{builtin_colormaps, ColorMap, ColorStop};
pub use filter::{DepthFilter, FilterConfig, Roi};
pub use games::{
    ActiveGame, BoidGame, BoidMode, GameEngine, IslandGame, IslandRotationMode, LivingWorldSim,
    TerrainView, WaterSim,
};
pub use plane::BasePlane;
pub use simulator::VirtualSandbox;

/// Statistiques calculées sur une carte de profondeur (`0` = pixel invalide).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthStats {
    pub total_pixels: usize,
    pub valid_pixels: usize,
    pub valid_ratio: f32,
    pub min: u16,
    pub max: u16,
    pub p05: u16,
    pub median: u16,
    pub p95: u16,
}

impl DepthStats {
    /// Calcule les statistiques sur les pixels valides (valeurs > 0, et < 2047 si raw 11-bit).
    pub fn compute(depth: &[u16], invalid_max: Option<u16>) -> Self {
        let total_pixels = depth.len();
        let mut valid: Vec<u16> = depth
            .iter()
            .copied()
            .filter(|&v| v > 0 && invalid_max.is_none_or(|hi| v < hi))
            .collect();

        if valid.is_empty() {
            return Self {
                total_pixels,
                valid_pixels: 0,
                valid_ratio: 0.0,
                min: 0,
                max: 0,
                p05: 0,
                median: 0,
                p95: 0,
            };
        }

        valid.sort_unstable();
        let n = valid.len();
        let at = |pct: f32| -> u16 {
            let idx = ((n - 1) as f32 * pct).round() as usize;
            valid[idx.min(n - 1)]
        };

        Self {
            total_pixels,
            valid_pixels: n,
            valid_ratio: (n as f32) / (total_pixels.max(1) as f32),
            min: valid[0],
            max: valid[n - 1],
            p05: at(0.05),
            median: at(0.50),
            p95: at(0.95),
        }
    }
}

/// Palette topographique inspirée de Magic-Sand (océan -> plage -> forêt -> montagne -> neige).
const TOPO_STOPS: &[(f32, [u8; 3])] = &[
    (0.00, [10, 28, 92]),    // Océan profond
    (0.22, [20, 96, 178]),   // Mer
    (0.38, [56, 178, 212]),  // Lagon / eau peu profonde
    (0.45, [232, 214, 146]), // Plage / sable
    (0.56, [84, 168, 72]),   // Plaine verte
    (0.72, [46, 118, 52]),   // Forêt
    (0.84, [138, 102, 66]),  // Montagne / roche
    (0.94, [186, 176, 168]), // Haute montagne
    (1.00, [248, 250, 255]), // Neige
];

fn sample_topo(t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    for w in TOPO_STOPS.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let alpha = if (t1 - t0).abs() < f32::EPSILON {
                0.0
            } else {
                (t - t0) / (t1 - t0)
            };
            return [
                (c0[0] as f32 + (c1[0] as f32 - c0[0] as f32) * alpha).round() as u8,
                (c0[1] as f32 + (c1[1] as f32 - c0[1] as f32) * alpha).round() as u8,
                (c0[2] as f32 + (c1[2] as f32 - c0[2] as f32) * alpha).round() as u8,
            ];
        }
    }
    TOPO_STOPS.last().unwrap().1
}

/// Convertit une carte de profondeur `u16` en image RGB topographique (3 octets/pixel).
///
/// - Si `closer_is_higher == true` (standard en millimètres), une distance plus petite
///   correspond à une altitude plus élevée (montagne/neige).
/// - Les pixels invalides (`0` ou `>= invalid_max`) sont affichés en gris très sombre.
pub fn colorize_depth_topographic(
    depth: &[u16],
    min_val: u16,
    max_val: u16,
    closer_is_higher: bool,
    invalid_max: Option<u16>,
) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(depth.len() * 3);
    let span = (max_val.saturating_sub(min_val)).max(1) as f32;

    for &d in depth {
        if d == 0 || invalid_max.is_some_and(|hi| d >= hi) {
            rgb.extend_from_slice(&[24, 24, 28]);
            continue;
        }
        let norm = ((d.saturating_sub(min_val)) as f32 / span).clamp(0.0, 1.0);
        let elevation = if closer_is_higher { 1.0 - norm } else { norm };
        let color = sample_topo(elevation);
        rgb.extend_from_slice(&color);
    }
    rgb
}

/// Génère une scène synthétique (RGB + profondeur en mm) simulant un bac à sable avec île et montagne.
pub fn generate_mock_scene(width: u32, height: u32) -> (Vec<u8>, Vec<u16>) {
    let n = (width * height) as usize;
    let mut rgb = Vec::with_capacity(n * 3);
    let mut depth = Vec::with_capacity(n);

    let wf = width as f32;
    let hf = height as f32;

    for y in 0..height {
        for x in 0..width {
            let nx = (x as f32 / wf) * 2.0 - 1.0;
            let ny = (y as f32 / hf) * 2.0 - 1.0;

            // Deux reliefs gaussiens (une montagne principale + une colline) et un bassin.
            let r1 = ((nx + 0.25).powi(2) + (ny + 0.1).powi(2)) * 3.8;
            let r2 = ((nx - 0.35).powi(2) + (ny - 0.2).powi(2)) * 5.2;
            let basin = ((nx - 0.2).powi(2) + (ny + 0.35).powi(2)) * 8.0;

            let height_mm =
                220.0 * (-r1).exp() + 140.0 * (-r2).exp() - 80.0 * (-basin).exp();

            // Distance Kinect fictive autour de 1000 mm (plus c'est haut, plus c'est proche).
            let dist_mm = (1080.0 - height_mm).clamp(700.0, 1300.0).round() as u16;
            depth.push(dist_mm);

            // Texture sable réaliste synthétique pour l'image RGB simulée.
            let shade = ((height_mm + 90.0) / 320.0).clamp(0.0, 1.0);
            let grain = (((x.wrapping_mul(37) ^ y.wrapping_mul(91)) & 15) as f32) - 7.5;
            let r = (178.0 + shade * 55.0 + grain).clamp(0.0, 255.0) as u8;
            let g = (158.0 + shade * 48.0 + grain).clamp(0.0, 255.0) as u8;
            let b = (122.0 + shade * 38.0 + grain).clamp(0.0, 255.0) as u8;
            rgb.extend_from_slice(&[r, g, b]);
        }
    }

    (rgb, depth)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_ignores_zero_and_computes_percentiles() {
        let data = vec![0, 0, 800, 900, 1000, 1100, 1200];
        let stats = DepthStats::compute(&data, None);
        assert_eq!(stats.total_pixels, 7);
        assert_eq!(stats.valid_pixels, 5);
        assert_eq!(stats.min, 800);
        assert_eq!(stats.median, 1000);
        assert_eq!(stats.max, 1200);
    }

    #[test]
    fn mock_scene_produces_expected_dimensions() {
        let (rgb, depth) = generate_mock_scene(64, 48);
        assert_eq!(rgb.len(), 64 * 48 * 3);
        assert_eq!(depth.len(), 64 * 48);
        let colored = colorize_depth_topographic(&depth, 800, 1200, true, None);
        assert_eq!(colored.len(), 64 * 48 * 3);
    }
}
