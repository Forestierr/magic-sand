//! Détecteur ArUco `DICT_4X4_50` 100 % Rust pur + registre générique de pions tangibles.
//!
//! Conçu pour la caméra RGB `640×480` de la Kinect Xbox 360 au-dessus d'un bac à sable projeté :
//! - Aucune dépendance C++ / OpenCV (compilation simple macOS / Linux / Windows).
//! - Seuillage adaptatif local par image intégrale (tolérant à la lumière du vidéoprojecteur).
//! - Extraction de quadrilatères par composantes connexes + enveloppe convexe + simplification
//!   en 4 sommets (fonctionne à n'importe quelle rotation `0..360°` et inclinaison perspective).
//! - Décodage projectif `6×6` avec correction d'erreur 1 bit sur le dictionnaire officiel OpenCV
//!   `DICT_4X4_50` (compatible avec tous les générateurs standards et la planche PDF du projet).
//! - Architecture générique & facilement modifiable : la table [`DEFAULT_MARKER_BINDINGS`] associe
//!   chaque plage d'ID à un [`MarkerRole`] (ajouter un objet = 1 variante + 1 ligne dans la table).

use crate::filter::Roi;

/// Nombre total de marqueurs dans le dictionnaire officiel OpenCV `DICT_4X4_50`.
pub const DICT_4X4_50_LEN: usize = 50;

/// Rôle fonctionnel associé à un pion ArUco.
///
/// Pour ajouter un nouveau type d'objet tangible (ex. Volcan, Barrage, Éolienne…),
/// ajoutez une variante ici et une entrée dans [`DEFAULT_MARKER_BINDINGS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkerRole {
    /// IDs 0..=5 : Village ou ville ancré dans *Monde Vivant* (routes & trafic s'y connectent).
    Village,
    /// IDs 6..=7 : Port / Phare côtier (faisceau orientable + attraction des voiliers).
    Harbor,
    /// IDs 8..=9 : Source d'eau continue exactement à l'emplacement du cube.
    WaterSpring,
    /// ID 10 : Nuage / Pluie localisée au-dessus du pion.
    RainCloud,
    /// ID 11 : Girouette qui oriente la direction globale du vent et des nuages météo.
    WindVane,
    /// Autres IDs (12..49) : détectés et exposés génériquement pour extensions futures.
    Custom,
}

impl MarkerRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Village => "village",
            Self::Harbor => "harbor",
            Self::WaterSpring => "water_spring",
            Self::RainCloud => "rain_cloud",
            Self::WindVane => "wind_vane",
            Self::Custom => "custom",
        }
    }

    pub fn label_fr(self) -> &'static str {
        match self {
            Self::Village => "Village",
            Self::Harbor => "Port / Phare",
            Self::WaterSpring => "Source d'eau",
            Self::RainCloud => "Nuage",
            Self::WindVane => "Girouette",
            Self::Custom => "Pion",
        }
    }
}

/// Règle générique reliant une plage d'IDs ArUco (`id_min..=id_max`) à un rôle métier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkerBinding {
    pub id_min: u16,
    pub id_max: u16,
    pub role: MarkerRole,
}

/// Table de correspondance par défaut (modifiable en un seul endroit).
pub const DEFAULT_MARKER_BINDINGS: &[MarkerBinding] = &[
    MarkerBinding { id_min: 0, id_max: 5, role: MarkerRole::Village },
    MarkerBinding { id_min: 6, id_max: 7, role: MarkerRole::Harbor },
    MarkerBinding { id_min: 8, id_max: 9, role: MarkerRole::WaterSpring },
    MarkerBinding { id_min: 10, id_max: 10, role: MarkerRole::RainCloud },
    MarkerBinding { id_min: 11, id_max: 11, role: MarkerRole::WindVane },
];

/// Registre générique de résolution `ID -> MarkerRole` (extensible dynamiquement).
#[derive(Debug, Clone)]
pub struct MarkerRegistry {
    bindings: Vec<MarkerBinding>,
}

impl Default for MarkerRegistry {
    fn default() -> Self {
        Self {
            bindings: DEFAULT_MARKER_BINDINGS.to_vec(),
        }
    }
}

impl MarkerRegistry {
    pub fn new(bindings: Vec<MarkerBinding>) -> Self {
        Self { bindings }
    }

    /// Retourne le rôle associé à un identifiant ArUco (`MarkerRole::Custom` si non mappé).
    pub fn resolve(&self, id: u16) -> MarkerRole {
        for b in &self.bindings {
            if id >= b.id_min && id <= b.id_max {
                return b.role;
            }
        }
        MarkerRole::Custom
    }

    /// Ajoute ou remplace une liaison en tête (prioritaire).
    pub fn bind(&mut self, id_min: u16, id_max: u16, role: MarkerRole) {
        self.bindings.insert(0, MarkerBinding { id_min, id_max, role });
    }

    pub fn bindings(&self) -> &[MarkerBinding] {
        &self.bindings
    }
}

/// Paramètres du détecteur ArUco.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArucoConfig {
    /// Active ou désactive la détection sur la caméra RGB.
    pub enabled: bool,
    /// Compensation horizontale (px) du parallaxe entre la lentille RGB et la lentille Profondeur.
    pub rgb_offset_x_px: f32,
    /// Compensation verticale (px) du parallaxe entre la lentille RGB et la lentille Profondeur.
    pub rgb_offset_y_px: f32,
    /// Distance de Hamming maximale tolérée lors du décodage 4×4 (0 ou 1 recommandé).
    pub max_hamming: u32,
    /// Demi-fenêtre (px) du seuillage adaptatif local.
    pub adaptive_radius: usize,
    /// Marge de contraste minimale pour le seuillage adaptatif.
    pub adaptive_c: i32,
}

impl Default for ArucoConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            rgb_offset_x_px: 0.0,
            rgb_offset_y_px: 0.0,
            max_hamming: 1,
            adaptive_radius: 13,
            adaptive_c: 8,
        }
    }
}

/// Détection brute d'un marqueur sur une image RGB donnée.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RawMarkerDetection {
    pub id: u16,
    /// Position normalisée dans la ROI `[0..1]`.
    pub nx: f32,
    pub ny: f32,
    /// Orientation en radians (`0` = bord supérieur vers la droite, sens horaire écran).
    pub angle_rad: f32,
    /// Taille approximative normalisée par la largeur de la ROI.
    pub size_norm: f32,
    /// Contraste mesuré `[0..255]` entre cellules blanches et bordure noire.
    pub contrast: f32,
    /// Distance de Hamming (0 = parfait, 1 = 1 bit corrigé).
    pub hamming: u32,
    /// 4 coins ordonnés canoniquement `[TL, TR, BR, BL]` en coordonnées normalisées ROI.
    pub corners_norm: [[f32; 2]; 4],
}

/// Pion suivi et lissé (physique ou virtuel), consommé par les jeux et simulations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackedMarker {
    pub id: u16,
    pub role: MarkerRole,
    pub nx: f32,
    pub ny: f32,
    pub angle_rad: f32,
    pub size_norm: f32,
    pub is_virtual: bool,
}

/// Octets canoniques officiels OpenCV `DICT_4X4_50` (rotation 0, 2 octets = 16 bits par marqueur,
/// ordre ligne par ligne MSB -> LSB).
pub const DICT_4X4_50_ROT0: [[u8; 2]; DICT_4X4_50_LEN] = [
    [181, 50],  // 0
    [15, 154],  // 1
    [51, 45],   // 2
    [153, 70],  // 3
    [84, 158],  // 4
    [121, 205], // 5
    [158, 46],  // 6
    [196, 242], // 7
    [254, 218], // 8
    [207, 86],  // 9
    [249, 145], // 10
    [17, 167],  // 11
    [14, 183],  // 12
    [42, 15],   // 13
    [36, 177],  // 14
    [38, 62],   // 15
    [70, 101],  // 16
    [102, 0],   // 17
    [108, 94],  // 18
    [118, 175], // 19
    [134, 139], // 20
    [176, 43],  // 21
    [204, 213], // 22
    [221, 130], // 23
    [254, 71],  // 24
    [148, 113], // 25
    [172, 228], // 26
    [165, 84],  // 27
    [33, 35],   // 28
    [52, 111],  // 29
    [68, 21],   // 30
    [87, 178],  // 31
    [158, 207], // 32
    [240, 203], // 33
    [8, 174],   // 34
    [9, 41],    // 35
    [24, 117],  // 36
    [4, 255],   // 37
    [13, 246],  // 38
    [28, 90],   // 39
    [23, 24],   // 40
    [42, 40],   // 41
    [50, 140],  // 42
    [56, 178],  // 43
    [36, 232],  // 44
    [46, 235],  // 45
    [45, 63],   // 46
    [75, 100],  // 47
    [80, 46],   // 48
    [80, 19],   // 49
];

/// Retourne la grille binaire `6×6` (`true` = blanc, `false` = noir) d'un marqueur `DICT_4X4_50`.
/// Utile pour les tests unitaires, le rendu et les générateurs de planches.
pub fn marker_grid_6x6(id: u16) -> Option<[[bool; 6]; 6]> {
    let idx = id as usize;
    if idx >= DICT_4X4_50_LEN {
        return None;
    }
    let code = u16::from_be_bytes(DICT_4X4_50_ROT0[idx]);
    let mut grid = [[false; 6]; 6];
    for r in 0..4 {
        for c in 0..4 {
            let bit_idx = 15 - (r * 4 + c);
            grid[r + 1][c + 1] = ((code >> bit_idx) & 1) != 0;
        }
    }
    Some(grid)
}

/// Fait pivoter une grille 4×4 (encodée sur 16 bits MSB-first) de 90° dans le sens horaire.
#[inline]
fn rotate_bits_cw(code: u16) -> u16 {
    let mut out = 0u16;
    for r in 0..4 {
        for c in 0..4 {
            // (r, c) dans l'image tournée CW provient de (3 - c, r) dans l'originale
            let src_bit = 15 - ((3 - c) * 4 + r);
            if ((code >> src_bit) & 1) != 0 {
                out |= 1 << (15 - (r * 4 + c));
            }
        }
    }
    out
}

/// Détecteur ArUco réutilisable (conserve ses buffers pour éviter les allocations par image).
pub struct ArucoDetector {
    /// Codes 16 bits pré-calculés `[id][rot_cw]` (`rot_cw` = 0, 1, 2, 3 rotations horaires de 90°).
    dict_codes: [[u16; 4]; DICT_4X4_50_LEN],
    gray: Vec<u8>,
    integral: Vec<u32>,
    binary: Vec<u8>,
    visited: Vec<u32>,
    visit_gen: u32,
    queue: Vec<u32>,
}

impl Default for ArucoDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl ArucoDetector {
    pub fn new() -> Self {
        let mut dict_codes = [[0u16; 4]; DICT_4X4_50_LEN];
        for (i, bytes) in DICT_4X4_50_ROT0.iter().enumerate() {
            let r0 = u16::from_be_bytes(*bytes);
            let r1 = rotate_bits_cw(r0);
            let r2 = rotate_bits_cw(r1);
            let r3 = rotate_bits_cw(r2);
            dict_codes[i] = [r0, r1, r2, r3];
        }
        Self {
            dict_codes,
            gray: Vec::new(),
            integral: Vec::new(),
            binary: Vec::new(),
            visited: Vec::new(),
            visit_gen: 1,
            queue: Vec::with_capacity(4096),
        }
    }

    /// Détecte tous les marqueurs `DICT_4X4_50` visibles dans une image RGB `width×height`
    /// à l'intérieur de la zone `roi`.
    pub fn detect(
        &mut self,
        rgb: &[u8],
        width: u32,
        height: u32,
        roi: Roi,
        cfg: &ArucoConfig,
    ) -> Vec<RawMarkerDetection> {
        let fw = width as usize;
        let fh = height as usize;
        if !cfg.enabled || rgb.len() != fw * fh * 3 || fw < 24 || fh < 24 {
            return Vec::new();
        }

        let roi = roi.clamped(width, height);
        // Petite marge autour de la ROI pour ne pas couper un marqueur près du bord
        let pad = 12usize;
        let x0 = roi.min_x().saturating_sub(pad);
        let y0 = roi.min_y().saturating_sub(pad);
        let x1 = (roi.max_x() + pad).min(fw);
        let y1 = (roi.max_y() + pad).min(fh);
        let cw = x1.saturating_sub(x0);
        let ch = y1.saturating_sub(y0);
        if cw < 24 || ch < 24 {
            return Vec::new();
        }

        // 1. Conversion niveaux de gris sur la sous-image
        self.gray.resize(cw * ch, 0);
        for y in 0..ch {
            let src_row = (y0 + y) * fw + x0;
            let dst_row = y * cw;
            for x in 0..cw {
                let p = (src_row + x) * 3;
                // Luminance entière rapide (0.299 R + 0.587 G + 0.114 B)
                let lum = ((rgb[p] as u32 * 77 + rgb[p + 1] as u32 * 150 + rgb[p + 2] as u32 * 29) >> 8) as u8;
                self.gray[dst_row + x] = lum;
            }
        }

        // 2. Image intégrale `(cw+1) × (ch+1)` pour seuillage adaptatif O(1)/pixel
        let iw = cw + 1;
        self.integral.resize(iw * (ch + 1), 0);
        self.integral[..iw].fill(0);
        for y in 0..ch {
            let mut row_sum = 0u32;
            let prev_row = y * iw;
            let cur_row = (y + 1) * iw;
            let g_row = y * cw;
            self.integral[cur_row] = 0;
            for x in 0..cw {
                row_sum += self.gray[g_row + x] as u32;
                self.integral[cur_row + x + 1] = self.integral[prev_row + x + 1] + row_sum;
            }
        }

        // 3. Deux passes légères de seuillage adaptatif (petite fenêtre pour petits cubes, grande pour gros cubes)
        let mut results: Vec<RawMarkerDetection> = Vec::new();
        let radii = [cfg.adaptive_radius.clamp(6, 24), (cfg.adaptive_radius * 2).clamp(16, 40)];

        for &rad in &radii {
            self.threshold_adaptive(cw, ch, rad, cfg.adaptive_c);
            self.find_quads_and_decode(cw, ch, x0, y0, roi, cfg, &mut results);
        }

        // 4. Déduplique les détections d'un même ID proches (garde la meilleure)
        results.sort_by(|a, b| {
            a.hamming
                .cmp(&b.hamming)
                .then_with(|| b.contrast.partial_cmp(&a.contrast).unwrap_or(std::cmp::Ordering::Equal))
        });
        let mut dedup: Vec<RawMarkerDetection> = Vec::new();
        for det in results {
            let duplicate = dedup.iter().any(|k| {
                k.id == det.id
                    && (k.nx - det.nx).hypot(k.ny - det.ny) < 0.08
            });
            if !duplicate {
                dedup.push(det);
            }
        }
        dedup
    }

    fn threshold_adaptive(&mut self, cw: usize, ch: usize, rad: usize, c_bias: i32) {
        let iw = cw + 1;
        self.binary.resize(cw * ch, 0);
        for y in 0..ch {
            let ya = y.saturating_sub(rad);
            let yb = (y + rad + 1).min(ch);
            let row_a = ya * iw;
            let row_b = yb * iw;
            let dy = (yb - ya) as u32;
            let g_row = y * cw;
            for x in 0..cw {
                let xa = x.saturating_sub(rad);
                let xb = (x + rad + 1).min(cw);
                let area = dy * (xb - xa) as u32;
                let sum = self.integral[row_b + xb] + self.integral[row_a + xa]
                    - self.integral[row_b + xa]
                    - self.integral[row_a + xb];
                let mean = (sum / area.max(1)) as i32;
                self.binary[g_row + x] = if (self.gray[g_row + x] as i32) < mean - c_bias {
                    1
                } else {
                    0
                };
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn find_quads_and_decode(
        &mut self,
        cw: usize,
        ch: usize,
        x0: usize,
        y0: usize,
        roi: Roi,
        cfg: &ArucoConfig,
        out: &mut Vec<RawMarkerDetection>,
    ) {
        self.visit_gen = self.visit_gen.wrapping_add(1).max(1);
        if self.visited.len() != cw * ch {
            self.visited.resize(cw * ch, 0);
        } else if self.visit_gen == 1 {
            self.visited.fill(0);
        }
        let gen = self.visit_gen;

        let min_dim = 14usize;
        let max_dim = (cw.min(ch) * 3 / 4).max(40);
        let mut boundary: Vec<[f32; 2]> = Vec::with_capacity(256);

        for sy in 1..(ch - 1) {
            let srow = sy * cw;
            for sx in 1..(cw - 1) {
                let sidx = srow + sx;
                if self.binary[sidx] == 0 || self.visited[sidx] == gen {
                    continue;
                }

                // BFS sur la composante connexe sombre
                self.queue.clear();
                boundary.clear();
                self.visited[sidx] = gen;
                self.queue.push(sidx as u32);

                let mut min_x = sx;
                let mut max_x = sx;
                let mut min_y = sy;
                let mut max_y = sy;
                let mut count = 0usize;
                let mut too_large = false;
                let mut head = 0usize;

                while head < self.queue.len() {
                    let cur = self.queue[head] as usize;
                    head += 1;
                    count += 1;
                    let cy = cur / cw;
                    let cx = cur - cy * cw;

                    if cx < min_x { min_x = cx; }
                    if cx > max_x { max_x = cx; }
                    if cy < min_y { min_y = cy; }
                    if cy > max_y { max_y = cy; }

                    if max_x - min_x > max_dim || max_y - min_y > max_dim || count > 22_000 {
                        too_large = true;
                    }

                    let mut is_edge = cx == 0 || cy == 0 || cx + 1 == cw || cy + 1 == ch;
                    if cx > 0 {
                        let ni = cur - 1;
                        if self.binary[ni] == 0 {
                            is_edge = true;
                        } else if self.visited[ni] != gen {
                            self.visited[ni] = gen;
                            self.queue.push(ni as u32);
                        }
                    }
                    if cx + 1 < cw {
                        let ni = cur + 1;
                        if self.binary[ni] == 0 {
                            is_edge = true;
                        } else if self.visited[ni] != gen {
                            self.visited[ni] = gen;
                            self.queue.push(ni as u32);
                        }
                    }
                    if cy > 0 {
                        let ni = cur - cw;
                        if self.binary[ni] == 0 {
                            is_edge = true;
                        } else if self.visited[ni] != gen {
                            self.visited[ni] = gen;
                            self.queue.push(ni as u32);
                        }
                    }
                    if cy + 1 < ch {
                        let ni = cur + cw;
                        if self.binary[ni] == 0 {
                            is_edge = true;
                        } else if self.visited[ni] != gen {
                            self.visited[ni] = gen;
                            self.queue.push(ni as u32);
                        }
                    }

                    if is_edge && !too_large {
                        boundary.push([cx as f32 + 0.5, cy as f32 + 0.5]);
                    }
                }

                if too_large || count < 60 {
                    continue;
                }
                let bw = max_x - min_x + 1;
                let bh = max_y - min_y + 1;
                if bw < min_dim || bh < min_dim {
                    continue;
                }
                let aspect = (bw.max(bh) as f32) / (bw.min(bh) as f32);
                if aspect > 2.6 {
                    continue;
                }

                // 4. Enveloppe convexe -> simplification exacte en 4 sommets (quadrilatère)
                let Some(quad) = fit_convex_quad(&boundary) else {
                    continue;
                };

                // 5. Échantillonnage projectif 6×6 et décodage DICT_4X4_50
                if let Some(det) = self.decode_quad(&quad, cw, ch, x0, y0, roi, cfg) {
                    out.push(det);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn decode_quad(
        &self,
        quad: &[[f32; 2]; 4],
        cw: usize,
        ch: usize,
        x0: usize,
        y0: usize,
        roi: Roi,
        cfg: &ArucoConfig,
    ) -> Option<RawMarkerDetection> {
        let h = homography_from_unit_square(quad)?;

        // Échantillonne chaque cellule (gx, gy) de la grille 6×6 en moyennant 3×3 sous-échantillons
        let mut cells = [0.0f32; 36];
        let mut border_sum = 0.0f32;
        let mut border_max = 0.0f32;
        let mut inner_min = 255.0f32;
        let mut inner_max = 0.0f32;

        for gy in 0..6 {
            for gx in 0..6 {
                let mut acc = 0.0f32;
                let mut n = 0.0f32;
                for sy in 0..3 {
                    let v = (gy as f32 + 0.28 + sy as f32 * 0.22) / 6.0;
                    for sx in 0..3 {
                        let u = (gx as f32 + 0.28 + sx as f32 * 0.22) / 6.0;
                        let [px, py] = project_homography(&h, u, v);
                        if px < 0.0 || py < 0.0 || px >= (cw - 1) as f32 || py >= (ch - 1) as f32 {
                            return None;
                        }
                        acc += sample_bilinear(&self.gray, cw, px, py);
                        n += 1.0;
                    }
                }
                let val = acc / n;
                cells[gy * 6 + gx] = val;
                let is_border = gx == 0 || gx == 5 || gy == 0 || gy == 5;
                if is_border {
                    border_sum += val;
                    if val > border_max {
                        border_max = val;
                    }
                } else {
                    if val < inner_min { inner_min = val; }
                    if val > inner_max { inner_max = val; }
                }
            }
        }

        let border_mean = border_sum / 20.0;
        let contrast = inner_max - border_mean;
        if contrast < 24.0 {
            return None;
        }

        // Seuil optimal (Otsu simple sur les 36 cellules, borné entre border_mean et inner_max)
        let thresh = otsu_threshold_36(&cells).clamp(border_mean + 8.0, inner_max - 6.0);

        // Vérifie que la bordure extérieure 6×6 est bien noire (au moins 18/20 cellules sombres)
        let mut bad_border = 0u32;
        for gy in 0..6 {
            for gx in 0..6 {
                if (gx == 0 || gx == 5 || gy == 0 || gy == 5)
                    && cells[gy * 6 + gx] >= thresh {
                        bad_border += 1;
                    }
            }
        }
        if bad_border > 2 || border_max > inner_max - 10.0 && bad_border > 1 {
            return None;
        }

        // Lit le motif 4×4 intérieur en 16 bits
        let mut bits = 0u16;
        for r in 0..4 {
            for c in 0..4 {
                if cells[(r + 1) * 6 + (c + 1)] >= thresh {
                    bits |= 1 << (15 - (r * 4 + c));
                }
            }
        }

        // Recherche du meilleur match dans DICT_4X4_50 (toutes les 4 rotations)
        let mut best_id = 0u16;
        let mut best_rot = 0usize;
        let mut best_dist = u32::MAX;
        for (id, rots) in self.dict_codes.iter().enumerate() {
            for (rot, &code) in rots.iter().enumerate() {
                let d = (bits ^ code).count_ones();
                if d < best_dist {
                    best_dist = d;
                    best_id = id as u16;
                    best_rot = rot;
                }
            }
        }
        if best_dist > cfg.max_hamming {
            return None;
        }

        // Réordonne les 4 coins selon `best_rot` afin que corners[0] -> corners[1] soit le bord HAUT canonique.
        // Si `bits` correspond à `rotate_bits_cw(rot0, best_rot)`, alors le marqueur observé est tourné de
        // `best_rot * 90°` dans le sens horaire → son coin TL canonique est à l'index `best_rot`.
        let mut ordered = [[0.0f32; 2]; 4];
        for i in 0..4 {
            ordered[i] = quad[(i + best_rot) % 4];
        }

        // Centre projectif (u=0.5, v=0.5) + compensation parallaxe RGB -> Profondeur
        let [center_lx, center_ly] = project_homography(&h, 0.5, 0.5);
        let cx_frame = center_lx + x0 as f32 + cfg.rgb_offset_x_px;
        let cy_frame = center_ly + y0 as f32 + cfg.rgb_offset_y_px;

        let rw = roi.width.max(1) as f32;
        let rh = roi.height.max(1) as f32;
        let nx = (cx_frame - roi.x as f32) / rw;
        let ny = (cy_frame - roi.y as f32) / rh;
        if !(-0.05..=1.05).contains(&nx) || !(-0.05..=1.05).contains(&ny) {
            return None;
        }

        let dx = ordered[1][0] - ordered[0][0];
        let dy = ordered[1][1] - ordered[0][1];
        let angle_rad = dy.atan2(dx);

        let mut perim = 0.0f32;
        let mut corners_norm = [[0.0f32; 2]; 4];
        for i in 0..4 {
            let nxt = (i + 1) % 4;
            perim += (ordered[nxt][0] - ordered[i][0]).hypot(ordered[nxt][1] - ordered[i][1]);
            corners_norm[i] = [
                (ordered[i][0] + x0 as f32 + cfg.rgb_offset_x_px - roi.x as f32) / rw,
                (ordered[i][1] + y0 as f32 + cfg.rgb_offset_y_px - roi.y as f32) / rh,
            ];
        }
        let size_norm = (perim * 0.25) / rw;

        Some(RawMarkerDetection {
            id: best_id,
            nx: nx.clamp(0.0, 1.0),
            ny: ny.clamp(0.0, 1.0),
            angle_rad,
            size_norm,
            contrast,
            hamming: best_dist,
            corners_norm,
        })
    }
}

/// Suivi temporel anti-scintillement + fusion avec d'éventuels pions virtuels (mode test / démo).
pub struct MarkerTracker {
    registry: MarkerRegistry,
    physical: Vec<PhysicalTrack>,
    virtual_markers: Vec<TrackedMarker>,
    pub hold_secs: f32,
}

#[derive(Debug, Clone, Copy)]
struct PhysicalTrack {
    id: u16,
    nx: f32,
    ny: f32,
    angle_rad: f32,
    size_norm: f32,
    age_since_seen: f32,
    hits: u32,
}

impl Default for MarkerTracker {
    fn default() -> Self {
        Self::new(MarkerRegistry::default())
    }
}

impl MarkerTracker {
    pub fn new(registry: MarkerRegistry) -> Self {
        Self {
            registry,
            physical: Vec::new(),
            virtual_markers: Vec::new(),
            hold_secs: 0.90,
        }
    }

    pub fn registry(&self) -> &MarkerRegistry {
        &self.registry
    }

    pub fn registry_mut(&mut self) -> &mut MarkerRegistry {
        &mut self.registry
    }

    /// Fait vieillir les pistes physiques sans nouvelle détection (appelé à chaque frame).
    pub fn tick(&mut self, dt: f32) {
        for tr in &mut self.physical {
            tr.age_since_seen += dt;
        }
        let hold = self.hold_secs;
        self.physical.retain(|tr| tr.age_since_seen <= hold);
    }

    /// Intègre une nouvelle liste de détections physiques issues de [`ArucoDetector::detect`].
    pub fn ingest(&mut self, detections: &[RawMarkerDetection]) {
        for det in detections {
            if let Some(tr) = self.physical.iter_mut().find(|t| t.id == det.id) {
                let alpha = 0.42f32;
                tr.nx += (det.nx - tr.nx) * alpha;
                tr.ny += (det.ny - tr.ny) * alpha;
                tr.angle_rad = lerp_angle(tr.angle_rad, det.angle_rad, 0.38);
                tr.size_norm += (det.size_norm - tr.size_norm) * 0.35;
                tr.age_since_seen = 0.0;
                tr.hits = tr.hits.saturating_add(1);
            } else {
                // Une détection parfaite (Hamming 0) est acceptée tout de suite ; 1 bit corrigé attend 2 hits
                let initial_hits = if det.hamming == 0 { 2 } else { 1 };
                self.physical.push(PhysicalTrack {
                    id: det.id,
                    nx: det.nx,
                    ny: det.ny,
                    angle_rad: det.angle_rad,
                    size_norm: det.size_norm,
                    age_since_seen: 0.0,
                    hits: initial_hits,
                });
            }
        }
    }

    pub fn clear_physical(&mut self) {
        self.physical.clear();
    }

    /// Ajoute ou déplace un pion virtuel (pratique en mode `--mock` ou pour démonstration).
    pub fn upsert_virtual(&mut self, id: u16, nx: f32, ny: f32, angle_rad: f32) {
        let role = self.registry.resolve(id);
        let nx = nx.clamp(0.02, 0.98);
        let ny = ny.clamp(0.02, 0.98);
        if let Some(m) = self.virtual_markers.iter_mut().find(|v| v.id == id) {
            m.role = role;
            m.nx = nx;
            m.ny = ny;
            m.angle_rad = angle_rad;
        } else {
            self.virtual_markers.push(TrackedMarker {
                id,
                role,
                nx,
                ny,
                angle_rad,
                size_norm: 0.065,
                is_virtual: true,
            });
        }
    }

    pub fn rotate_virtual(&mut self, id: u16, delta_rad: f32) {
        if let Some(m) = self.virtual_markers.iter_mut().find(|v| v.id == id) {
            m.angle_rad = normalize_angle(m.angle_rad + delta_rad);
        }
    }

    pub fn remove_virtual(&mut self, id: u16) {
        self.virtual_markers.retain(|v| v.id != id);
    }

    pub fn clear_virtual(&mut self) {
        self.virtual_markers.clear();
    }

    /// Retourne la liste unifiée des pions actifs (physiques confirmés + virtuels), triée par ID.
    pub fn active_markers(&self) -> Vec<TrackedMarker> {
        let mut out: Vec<TrackedMarker> = Vec::with_capacity(self.physical.len() + self.virtual_markers.len());
        for tr in &self.physical {
            if tr.hits >= 2 {
                out.push(TrackedMarker {
                    id: tr.id,
                    role: self.registry.resolve(tr.id),
                    nx: tr.nx,
                    ny: tr.ny,
                    angle_rad: tr.angle_rad,
                    size_norm: tr.size_norm,
                    is_virtual: false,
                });
            }
        }
        for vm in &self.virtual_markers {
            if !out.iter().any(|m| m.id == vm.id) {
                out.push(*vm);
            }
        }
        out.sort_by_key(|m| m.id);
        out
    }
}

// =============================================================================
// Utilitaires géométriques & algèbre linéaire (zéro dépendance externe)
// =============================================================================

#[inline]
fn normalize_angle(mut a: f32) -> f32 {
    while a > std::f32::consts::PI {
        a -= std::f32::consts::TAU;
    }
    while a < -std::f32::consts::PI {
        a += std::f32::consts::TAU;
    }
    a
}

#[inline]
fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let diff = normalize_angle(b - a);
    normalize_angle(a + diff * t)
}

#[inline]
fn cross2(o: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn polygon_area(pts: &[[f32; 2]]) -> f32 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0f32;
    for i in 0..pts.len() {
        let j = (i + 1) % pts.len();
        sum += pts[i][0] * pts[j][1] - pts[j][0] * pts[i][1];
    }
    sum.abs() * 0.5
}

/// Calcule l'enveloppe convexe (chaîne monotone d'Andrew) puis réduit exactement à 4 sommets
/// (en retirant itérativement le sommet de plus petite aire triangulaire), et vérifie la géométrie.
fn fit_convex_quad(boundary: &[[f32; 2]]) -> Option<[[f32; 2]; 4]> {
    if boundary.len() < 12 {
        return None;
    }
    let mut pts: Vec<[f32; 2]> = boundary.to_vec();
    pts.sort_by(|a, b| {
        a[0].partial_cmp(&b[0])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a[1].partial_cmp(&b[1]).unwrap_or(std::cmp::Ordering::Equal))
    });
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01);
    if pts.len() < 4 {
        return None;
    }

    let mut lower: Vec<[f32; 2]> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross2(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<[f32; 2]> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross2(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    let hull = lower;
    if hull.len() < 4 {
        return None;
    }

    let hull_area = polygon_area(&hull);
    if hull_area < 180.0 {
        return None;
    }

    // Réduction en 4 sommets par suppression gloutonne du sommet de plus faible aire locale
    let mut poly = hull;
    while poly.len() > 4 {
        let n = poly.len();
        let mut min_idx = 0usize;
        let mut min_area = f32::MAX;
        for i in 0..n {
            let prev = poly[(i + n - 1) % n];
            let cur = poly[i];
            let next = poly[(i + 1) % n];
            let tri = cross2(prev, cur, next).abs() * 0.5;
            if tri < min_area {
                min_area = tri;
                min_idx = i;
            }
        }
        poly.remove(min_idx);
    }

    let quad_area = polygon_area(&poly);
    // Un vrai quadrilatère conserve presque toute l'aire de son enveloppe convexe (un cercle tombe à ~0.64)
    if quad_area / hull_area < 0.84 {
        return None;
    }

    // Assure un ordre horaire en coordonnées écran (Y vers le bas -> aire signée positive)
    let mut signed = 0.0f32;
    for i in 0..4 {
        let j = (i + 1) % 4;
        signed += poly[i][0] * poly[j][1] - poly[j][0] * poly[i][1];
    }
    if signed < 0.0 {
        poly.reverse();
    }

    // Valide longueurs d'arêtes et angles
    let mut min_e = f32::MAX;
    let mut max_e = 0.0f32;
    for i in 0..4 {
        let a = poly[(i + 3) % 4];
        let b = poly[i];
        let c = poly[(i + 1) % 4];
        let e1x = a[0] - b[0];
        let e1y = a[1] - b[1];
        let e2x = c[0] - b[0];
        let e2y = c[1] - b[1];
        let l1 = e1x.hypot(e1y);
        let l2 = e2x.hypot(e2y);
        if l1 < 11.0 || l2 < 11.0 {
            return None;
        }
        min_e = min_e.min(l1);
        max_e = max_e.max(l1);
        let cos_a = (e1x * e2x + e1y * e2y) / (l1 * l2);
        if cos_a.abs() > 0.65 {
            // Angle trop aigu ou trop obtus (hors ~50°..130°)
            return None;
        }
    }
    if max_e / min_e > 2.6 {
        return None;
    }

    Some([poly[0], poly[1], poly[2], poly[3]])
}

/// Homographie `H` envoyant le carré unité `[(0,0), (1,0), (1,1), (0,1)]` vers `dst` (formule exacte).
fn homography_from_unit_square(dst: &[[f32; 2]; 4]) -> Option<[f32; 9]> {
    let (x0, y0) = (dst[0][0], dst[0][1]);
    let (x1, y1) = (dst[1][0], dst[1][1]);
    let (x2, y2) = (dst[2][0], dst[2][1]);
    let (x3, y3) = (dst[3][0], dst[3][1]);

    let dx1 = x1 - x2;
    let dx2 = x3 - x2;
    let dx3 = x0 - x1 + x2 - x3;
    let dy1 = y1 - y2;
    let dy2 = y3 - y2;
    let dy3 = y0 - y1 + y2 - y3;

    let det = dx1 * dy2 - dx2 * dy1;
    if det.abs() < 1e-6 {
        return None;
    }

    let g = (dx3 * dy2 - dx2 * dy3) / det;
    let h = (dx1 * dy3 - dx3 * dy1) / det;
    let a = x1 - x0 + g * x1;
    let b = x3 - x0 + h * x3;
    let c = x0;
    let d = y1 - y0 + g * y1;
    let e = y3 - y0 + h * y3;
    let f = y0;

    Some([a, b, c, d, e, f, g, h, 1.0])
}

#[inline]
fn project_homography(h: &[f32; 9], u: f32, v: f32) -> [f32; 2] {
    let w = (h[6] * u + h[7] * v + h[8]).max(1e-6);
    [(h[0] * u + h[1] * v + h[2]) / w, (h[3] * u + h[4] * v + h[5]) / w]
}

#[inline]
fn sample_bilinear(gray: &[u8], w: usize, x: f32, y: f32) -> f32 {
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let row0 = y0 * w + x0;
    let row1 = row0 + w;
    let v00 = gray[row0] as f32;
    let v10 = gray[row0 + 1] as f32;
    let v01 = gray[row1] as f32;
    let v11 = gray[row1 + 1] as f32;
    let top = v00 + (v10 - v00) * fx;
    let bot = v01 + (v11 - v01) * fx;
    top + (bot - top) * fy
}

/// Seuil d'Otsu exact sur les 36 intensités moyennes des cellules 6×6.
fn otsu_threshold_36(vals: &[f32; 36]) -> f32 {
    let mut sorted = *vals;
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let total: f32 = sorted.iter().sum();
    let mut sum_bg = 0.0f32;
    let mut best_var = -1.0f32;
    let mut best_t = (sorted[0] + sorted[35]) * 0.5;

    for i in 1..36 {
        sum_bg += sorted[i - 1];
        let w_bg = i as f32;
        let w_fg = (36 - i) as f32;
        let m_bg = sum_bg / w_bg;
        let m_fg = (total - sum_bg) / w_fg;
        let var = w_bg * w_fg * (m_bg - m_fg) * (m_bg - m_fg);
        if var > best_var {
            best_var = var;
            best_t = 0.5 * (sorted[i - 1] + sorted[i]);
        }
    }
    best_t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dessine un marqueur ArUco `id` tourné d'un angle `angle_rad` sur une image RGB synthétique
    /// avec fond coloré (simulant la projection du bac à sable !).
    #[allow(clippy::too_many_arguments)]
    fn draw_synthetic_marker(
        rgb: &mut [u8],
        w: usize,
        h: usize,
        id: u16,
        cx: f32,
        cy: f32,
        size_px: f32,
        angle_rad: f32,
    ) {
        let grid = marker_grid_6x6(id).expect("valid id");
        let cos_a = angle_rad.cos();
        let sin_a = angle_rad.sin();
        let half = size_px * 0.5;
        let quiet = size_px * 0.68; // bordure blanche de sécurité autour du carré noir

        let x0 = (cx - quiet * 1.5).floor().max(0.0) as usize;
        let x1 = (cx + quiet * 1.5).ceil().min((w - 1) as f32) as usize;
        let y0 = (cy - quiet * 1.5).floor().max(0.0) as usize;
        let y1 = (cy + quiet * 1.5).ceil().min((h - 1) as f32) as usize;

        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                // Coordonnées dans le repère du marqueur
                let lx = dx * cos_a + dy * sin_a;
                let ly = -dx * sin_a + dy * cos_a;
                if lx.abs() > quiet || ly.abs() > quiet {
                    continue;
                }
                let is_white = if lx.abs() <= half && ly.abs() <= half {
                    let gx = (((lx + half) / size_px) * 6.0).floor().clamp(0.0, 5.0) as usize;
                    let gy = (((ly + half) / size_px) * 6.0).floor().clamp(0.0, 5.0) as usize;
                    grid[gy][gx]
                } else {
                    true
                };
                // Simule une légère teinte projecteur (gradient bleu-vert) sur le papier
                let tint = ((x as f32 / w as f32) * 35.0) as u8;
                let p = (y * w + x) * 3;
                if is_white {
                    rgb[p] = 225u8.saturating_sub(tint);
                    rgb[p + 1] = 235;
                    rgb[p + 2] = 240;
                } else {
                    rgb[p] = 22 + tint / 4;
                    rgb[p + 1] = 26;
                    rgb[p + 2] = 30;
                }
            }
        }
    }

    #[test]
    fn registry_maps_user_defined_id_ranges() {
        let reg = MarkerRegistry::default();
        for id in 0..=5 {
            assert_eq!(reg.resolve(id), MarkerRole::Village);
        }
        assert_eq!(reg.resolve(6), MarkerRole::Harbor);
        assert_eq!(reg.resolve(7), MarkerRole::Harbor);
        assert_eq!(reg.resolve(8), MarkerRole::WaterSpring);
        assert_eq!(reg.resolve(9), MarkerRole::WaterSpring);
        assert_eq!(reg.resolve(10), MarkerRole::RainCloud);
        assert_eq!(reg.resolve(11), MarkerRole::WindVane);
        assert_eq!(reg.resolve(12), MarkerRole::Custom);
    }

    #[test]
    fn detects_multiple_rotated_markers_under_projector_tint() {
        let w = 640usize;
        let h = 480usize;
        // Fond sable + relief coloré simulé
        let mut rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let p = (y * w + x) * 3;
                rgb[p] = (120 + (x * 60 / w)) as u8;
                rgb[p + 1] = (145 + (y * 50 / h)) as u8;
                rgb[p + 2] = 95;
            }
        }

        let placed = [
            (0u16, 150.0f32, 140.0f32, 42.0f32, 0.0f32),
            (6u16, 460.0f32, 150.0f32, 46.0f32, 0.65f32),   // ~37°
            (8u16, 220.0f32, 340.0f32, 38.0f32, 2.35f32),   // ~135°
            (10u16, 370.0f32, 260.0f32, 44.0f32, -1.57f32), // -90°
            (11u16, 510.0f32, 360.0f32, 40.0f32, -0.82f32), // -47°
        ];
        for &(id, cx, cy, sz, ang) in &placed {
            draw_synthetic_marker(&mut rgb, w, h, id, cx, cy, sz, ang);
        }

        let mut det = ArucoDetector::new();
        let roi = Roi::full(w as u32, h as u32);
        let found = det.detect(&rgb, w as u32, h as u32, roi, &ArucoConfig::default());

        assert_eq!(
            found.len(),
            placed.len(),
            "Doit détecter les {} marqueurs (trouvé: {:?})",
            placed.len(),
            found.iter().map(|m| m.id).collect::<Vec<_>>()
        );

        for &(id, cx, cy, _sz, ang) in &placed {
            let m = found.iter().find(|f| f.id == id).unwrap_or_else(|| panic!("ID {id} manquant"));
            let err_px = ((m.nx * w as f32) - cx).hypot((m.ny * h as f32) - cy);
            assert!(err_px < 2.5, "Position ID {id} imprécise: err={err_px:.2}px");
            let ang_err = normalize_angle(m.angle_rad - ang).abs();
            assert!(
                ang_err < 0.09,
                "Angle ID {id} imprécis: got={:.2} rad, want={:.2} rad (err={:.2})",
                m.angle_rad,
                ang,
                ang_err
            );
        }
    }

    #[test]
    fn tracker_smooths_holds_and_merges_virtual_markers() {
        let mut tracker = MarkerTracker::default();
        tracker.ingest(&[RawMarkerDetection {
            id: 2,
            nx: 0.4,
            ny: 0.5,
            angle_rad: 0.2,
            size_norm: 0.06,
            contrast: 180.0,
            hamming: 0,
            corners_norm: [[0.0; 2]; 4],
        }]);
        tracker.upsert_virtual(11, 0.8, 0.2, 1.0);
        let active = tracker.active_markers();
        assert_eq!(active.len(), 2);
        assert_eq!(active[0].id, 2);
        assert_eq!(active[0].role, MarkerRole::Village);
        assert_eq!(active[1].id, 11);
        assert_eq!(active[1].role, MarkerRole::WindVane);

        // Persiste brièvement si caché par une main (0.4 s < 0.9 s)
        tracker.tick(0.4);
        assert_eq!(tracker.active_markers().len(), 2);
        // Disparaît une fois retiré du bac (> 0.9 s)
        tracker.tick(0.6);
        assert_eq!(tracker.active_markers().len(), 1);
        assert_eq!(tracker.active_markers()[0].id, 11);
    }
}
