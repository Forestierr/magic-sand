//! Jeu « Façonne une Île » (`Shape an Island`) fidèlement porté de `Magic-Sand-old` (`MapGameController`).
//!
//! Utilise les 9 îles officielles de `Magic-Sand-old` (Australie, Groenland, Islande,
//! Madagascar, Sicile, Crète, Royaume-Uni, Bornholm, Ærø) :
//! - Extrait la plus grande composante connexe de terre (`elevation > 0 mm`) qui ne touche pas les bords
//! - Met automatiquement l'île de référence à l'échelle de l'île façonnée (`factor = sqrt(A_sable / A_ref)`)
//! - Aligne le centre de masse et recherche le meilleur angle de rotation (comme `MapGameController.cpp` :
//!   `±45°` par défaut, ou `360°` libre, + rotation manuelle par pas de `90°`)
//! - Calcule le score de similarité DICE (`2 * |I ∩ T| / (|I| + |T|) * 100%`)
//! - Projette le contour de l'île cible (tourné & mis à l'échelle) + la carte d'écart (vert/rouge/jaune)
//! - Supporte la séquence chronométrée officielle (`30s -> 60s -> 30s`) ET un mode Libre pour la classe !

use std::collections::{HashMap, VecDeque};

use super::boids::TerrainView;
use super::islands_data::{IslandDef, ISLANDS, MASK_H, MASK_W};

/// Mode de recherche de rotation de l'île cible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandRotationMode {
    /// Fidèle à `Magic-Sand-old` (`MinSearchAngle..MaxSearchAngle`) : cherche le meilleur angle dans `±45°` autour de `base_angle_deg`.
    Auto45,
    /// Rotation libre sur `360°` (idéal quand les élèves sont répartis autour des 4 côtés du bac).
    Auto360,
    /// Orientation verrouillée sur `base_angle_deg` (pas d'auto-rotation).
    Fixed,
}

impl IslandRotationMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto45 => "auto_45",
            Self::Auto360 => "auto_360",
            Self::Fixed => "fixed",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "auto_45" => Some(Self::Auto45),
            "auto_360" => Some(Self::Auto360),
            "fixed" => Some(Self::Fixed),
            _ => None,
        }
    }
}

/// Étapes de la séquence officielle « Façonne une Île ».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandPhase {
    /// Mode libre (sans chronomètre) : l'élève façonne tranquillement avec score et contour en direct.
    FreePractice,
    /// Étape 1 : façonner une grande île au centre du bac (30 s).
    BuildBaseIsland,
    /// Étape 2 : façonner l'île demandée — manche 1 (30 s).
    Round1,
    /// Étape 3 : affichage du résultat intermédiaire 1 (6 s).
    InterResult1,
    /// Étape 4 : affiner l'île — manche 2 (60 s).
    Round2,
    /// Étape 5 : affichage du résultat intermédiaire 2 (6 s).
    InterResult2,
    /// Étape 6 : touche finale — manche 3 (30 s).
    Round3,
    /// Étape 7 : score final & record !
    FinalResult,
}

impl IslandPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FreePractice => "free",
            Self::BuildBaseIsland => "build_base",
            Self::Round1 => "round_1",
            Self::InterResult1 => "inter_1",
            Self::Round2 => "round_2",
            Self::InterResult2 => "inter_2",
            Self::Round3 => "round_3",
            Self::FinalResult => "final",
        }
    }

    pub fn prompt_fr(self, island_name: &str) -> String {
        match self {
            Self::FreePractice => format!("Mode libre — Façonnez : {island_name}"),
            Self::BuildBaseIsland => {
                "Étape 1 : Façonnez une grande île au milieu du bac (sans toucher les bords !)"
                    .to_string()
            }
            Self::Round1 => format!("Manche 1 : Donnez-lui la forme de : {island_name} !"),
            Self::InterResult1 => format!("Résultat intermédiaire — {island_name}"),
            Self::Round2 => format!("Manche 2 : Affinez la forme de : {island_name} !"),
            Self::InterResult2 => format!("Deuxième bilan — {island_name}"),
            Self::Round3 => format!("Touche finale ! Peaufinez : {island_name} !"),
            Self::FinalResult => format!("Score final — {island_name} !"),
        }
    }

    pub fn show_diff_overlay(self) -> bool {
        matches!(
            self,
            Self::FreePractice | Self::InterResult1 | Self::InterResult2 | Self::FinalResult
        )
    }
}

pub struct IslandGame {
    pub island_idx: usize,
    pub phase: IslandPhase,
    pub phase_elapsed: f32,
    pub phase_duration: f32,
    pub has_valid_island: bool,
    pub current_score: f32,
    pub best_score_this_game: f32,
    pub rotation_mode: IslandRotationMode,
    pub base_angle_deg: f32,
    pub best_angle_deg: f32,
    pub best_scale: f32,
    pub high_scores: HashMap<String, f32>,
    pub contour_points: Vec<[f32; 2]>, // Points du contour cible aligné, mis à l'échelle & tourné [0..1]
    pub diff_grid: Vec<u8>,            // 96×72 : 0=eau, 1=OK(vert), 2=en trop(rouge), 3=manque(jaune)
    eval_accum: f32,
}

impl IslandGame {
    pub fn list_islands() -> &'static [IslandDef] {
        ISLANDS
    }

    pub fn start(
        island_id: Option<&str>,
        free_practice: bool,
        high_scores: HashMap<String, f32>,
        seed: u32,
    ) -> Self {
        let island_idx = island_id
            .and_then(|id| ISLANDS.iter().position(|d| d.id == id))
            .unwrap_or_else(|| (seed as usize) % ISLANDS.len());

        let (phase, dur) = if free_practice {
            (IslandPhase::FreePractice, 0.0)
        } else {
            (IslandPhase::BuildBaseIsland, 30.0)
        };

        let ref_bits = &ISLANDS[island_idx].bits;
        let (ref_cx, ref_cy, _) = mask_stats(ref_bits);

        let mut g = Self {
            island_idx,
            phase,
            phase_elapsed: 0.0,
            phase_duration: dur,
            has_valid_island: false,
            current_score: 0.0,
            best_score_this_game: 0.0,
            rotation_mode: IslandRotationMode::Auto45,
            base_angle_deg: 0.0,
            best_angle_deg: 0.0,
            best_scale: 1.0,
            high_scores,
            contour_points: Vec::new(),
            diff_grid: vec![0; MASK_W * MASK_H],
            eval_accum: 1.0,
        };
        g.contour_points = extract_transformed_contour(ref_bits, ref_cx, ref_cy, ref_cx, ref_cy, 1.0, 0.0);
        g
    }

    pub fn island(&self) -> &'static IslandDef {
        &ISLANDS[self.island_idx]
    }

    pub fn select_island(&mut self, island_id: &str) {
        if let Some(idx) = ISLANDS.iter().position(|d| d.id == island_id) {
            self.island_idx = idx;
            self.best_score_this_game = 0.0;
            self.best_angle_deg = self.base_angle_deg;
            self.best_scale = 1.0;
            let ref_bits = &ISLANDS[idx].bits;
            let (ref_cx, ref_cy, _) = mask_stats(ref_bits);
            self.contour_points = extract_transformed_contour(
                ref_bits,
                ref_cx,
                ref_cy,
                ref_cx,
                ref_cy,
                1.0,
                self.base_angle_deg,
            );
            self.eval_accum = 1.0;
        }
    }

    /// Fait pivoter l'orientation de référence de 90° (utile selon le côté du bac où se tiennent les élèves).
    pub fn rotate_90(&mut self) {
        self.base_angle_deg = normalize_angle_deg(self.base_angle_deg + 90.0);
        self.best_angle_deg = self.base_angle_deg;
        self.eval_accum = 1.0;
    }

    pub fn set_rotation_mode(&mut self, mode: IslandRotationMode) {
        self.rotation_mode = mode;
        self.eval_accum = 1.0;
    }

    /// Passe manuellement à l'étape suivante (comme `ButtonPressed()` dans `Magic-Sand-old`).
    pub fn next_phase(&mut self) {
        let (next, dur) = match self.phase {
            IslandPhase::FreePractice => (IslandPhase::FreePractice, 0.0),
            IslandPhase::BuildBaseIsland => (IslandPhase::Round1, 30.0),
            IslandPhase::Round1 => (IslandPhase::InterResult1, 6.0),
            IslandPhase::InterResult1 => (IslandPhase::Round2, 60.0),
            IslandPhase::Round2 => (IslandPhase::InterResult2, 6.0),
            IslandPhase::InterResult2 => (IslandPhase::Round3, 30.0),
            IslandPhase::Round3 => (IslandPhase::FinalResult, 0.0),
            IslandPhase::FinalResult => (IslandPhase::BuildBaseIsland, 30.0),
        };
        self.phase = next;
        self.phase_elapsed = 0.0;
        self.phase_duration = dur;
        self.eval_accum = 1.0;
    }

    pub fn step(&mut self, dt: f32, terrain: &TerrainView<'_>) {
        let dt = dt.clamp(0.005, 0.08);
        if self.phase != IslandPhase::FreePractice && self.phase != IslandPhase::FinalResult {
            self.phase_elapsed += dt;
            if self.phase_duration > 0.0 && self.phase_elapsed >= self.phase_duration {
                if self.phase == IslandPhase::BuildBaseIsland && !self.has_valid_island {
                    // Pas encore d'île valide au centre : redonne 15 s (comme Magic-Sand-old)
                    self.phase_elapsed = 0.0;
                    self.phase_duration = 15.0;
                } else {
                    self.next_phase();
                }
            }
        }

        // Évalue la correspondance ~5 fois par seconde (léger et très réactif)
        self.eval_accum += dt;
        if self.eval_accum >= 0.20 {
            self.eval_accum = 0.0;
            self.evaluate(terrain);
        }
    }

    fn evaluate(&mut self, terrain: &TerrainView<'_>) {
        // 1. Construit la grille binaire 96x72 de terre (elevation > 0 mm) sur la ROI
        let mut land = vec![false; MASK_W * MASK_H];
        for y in 0..MASK_H {
            let ny = (y as f32 + 0.5) / MASK_H as f32;
            for x in 0..MASK_W {
                let nx = (x as f32 + 0.5) / MASK_W as f32;
                if terrain.elevation_at(nx, ny) > 0.0 {
                    land[y * MASK_W + x] = true;
                }
            }
        }

        // 2. Supprime les composantes connectées aux bords (RemoveBorderBlobs), puis garde la plus grande île !
        let mut isolated = land.clone();
        remove_border_blobs(&mut isolated, MASK_W, MASK_H);
        let (largest, blob_size, cm_x, cm_y) = largest_component(&isolated, MASK_W, MASK_H);

        // Si aucune île isolée (ex. sable touche le bord), on prend la terre brute pour le mode libre
        let (active_land, active_count, active_cx, active_cy) = if blob_size >= 60 {
            self.has_valid_island = true;
            (largest, blob_size, cm_x, cm_y)
        } else {
            self.has_valid_island = false;
            let (raw_largest, raw_sz, rcx, rcy) = largest_component(&land, MASK_W, MASK_H);
            (raw_largest, raw_sz, rcx, rcy)
        };

        let ref_bits = &ISLANDS[self.island_idx].bits;
        let (ref_cx, ref_cy, ref_area) = mask_stats(ref_bits);

        // 3. Centrage + mise à l'échelle par aire (comme `factor = sqrt(AfMap / ArefMap)` de Magic-Sand-old)
        let (target_cx, target_cy, scale) = if active_count >= 60 && ref_area > 0 {
            let raw_scale = (active_count as f32 / ref_area as f32).sqrt();
            (active_cx, active_cy, raw_scale.clamp(0.60, 1.50))
        } else {
            (MASK_W as f32 * 0.5, MASK_H as f32 * 0.5, 1.0)
        };

        // 4. Recherche du meilleur angle de rotation (en 2 passes : grossière puis raffinement au degré près)
        let best_angle = if active_count >= 60 {
            find_best_rotation_angle(
                &active_land,
                ref_bits,
                ref_cx,
                ref_cy,
                target_cx,
                target_cy,
                scale,
                self.rotation_mode,
                self.base_angle_deg,
            )
        } else {
            self.base_angle_deg
        };

        self.best_angle_deg = normalize_angle_deg(best_angle);
        self.best_scale = scale;

        // 5. Calcule le score DICE final et la carte d'écart (vert / rouge / jaune) à l'angle optimal
        let rad = self.best_angle_deg.to_radians();
        let cos_a = rad.cos();
        let sin_a = rad.sin();
        let inv_scale = 1.0 / scale;

        let mut inter = 0usize;
        let mut land_cnt = 0usize;
        let mut ref_cnt = 0usize;

        for y in 0..MASK_H {
            let dy = (y as f32 - target_cy) * inv_scale;
            let row = y * MASK_W;
            for x in 0..MASK_W {
                let idx = row + x;
                let is_sand = active_land[idx];
                let dx = (x as f32 - target_cx) * inv_scale;
                let rx = (ref_cx + dx * cos_a + dy * sin_a).round() as i32;
                let ry = (ref_cy - dx * sin_a + dy * cos_a).round() as i32;
                let is_ref = if rx >= 0 && rx < MASK_W as i32 && ry >= 0 && ry < MASK_H as i32 {
                    bit_at(ref_bits, rx as usize, ry as usize)
                } else {
                    false
                };

                if is_sand {
                    land_cnt += 1;
                }
                if is_ref {
                    ref_cnt += 1;
                }
                if is_sand && is_ref {
                    inter += 1;
                    self.diff_grid[idx] = 1; // Bien placé (vert)
                } else if is_sand && !is_ref {
                    self.diff_grid[idx] = 2; // Trop de sable (rouge)
                } else if !is_sand && is_ref {
                    self.diff_grid[idx] = 3; // Manque de sable (jaune/cyan)
                } else {
                    self.diff_grid[idx] = 0; // Eau
                }
            }
        }

        let dice = if land_cnt + ref_cnt > 0 {
            (2.0 * inter as f32 / (land_cnt + ref_cnt) as f32) * 100.0
        } else {
            0.0
        };

        self.current_score = dice;
        if dice > self.best_score_this_game {
            self.best_score_this_game = dice;
        }

        let id_str = ISLANDS[self.island_idx].id.to_string();
        let entry = self.high_scores.entry(id_str).or_insert(0.0);
        if dice > *entry {
            *entry = dice;
        }

        self.contour_points = extract_transformed_contour(
            ref_bits,
            ref_cx,
            ref_cy,
            target_cx,
            target_cy,
            scale,
            self.best_angle_deg,
        );
    }

    pub fn remaining_secs(&self) -> f32 {
        (self.phase_duration - self.phase_elapsed).max(0.0)
    }

    pub fn high_score(&self) -> f32 {
        *self
            .high_scores
            .get(ISLANDS[self.island_idx].id)
            .unwrap_or(&0.0)
    }

    pub fn to_json(&self) -> String {
        let def = self.island();
        let prompt = self.phase.prompt_fr(def.name);
        let mut out = String::with_capacity(4096);
        out.push_str(&format!(
            "{{\"island_id\":\"{}\",\"island_name\":\"{}\",\"phase\":\"{}\",\"prompt\":\"{}\",\"remaining_secs\":{:.1},\"has_valid_island\":{},\"score\":{:.1},\"high_score\":{:.1},\"angle_deg\":{:.0},\"base_angle_deg\":{:.0},\"scale\":{:.2},\"rotation_mode\":\"{}\",\"show_diff\":{},\"grid_w\":{},\"grid_h\":{},\"contour\":[",
            def.id,
            def.name,
            self.phase.as_str(),
            prompt.replace('"', "\\\""),
            self.remaining_secs(),
            self.has_valid_island,
            self.current_score,
            self.high_score(),
            self.best_angle_deg,
            self.base_angle_deg,
            self.best_scale,
            self.rotation_mode.as_str(),
            self.phase.show_diff_overlay(),
            MASK_W,
            MASK_H,
        ));

        for (i, &[x, y]) in self.contour_points.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{x:.3},{y:.3}]"));
        }
        out.push_str("],\"diff\":\"");
        if self.phase.show_diff_overlay() {
            for &v in &self.diff_grid {
                out.push((b'0' + v) as char);
            }
        }
        out.push_str("\"}");
        out
    }
}

fn normalize_angle_deg(mut deg: f32) -> f32 {
    deg %= 360.0;
    if deg > 180.0 {
        deg -= 360.0;
    } else if deg <= -180.0 {
        deg += 360.0;
    }
    deg
}

#[allow(clippy::too_many_arguments)]
fn eval_dice_at_angle(
    active_land: &[bool],
    ref_bits: &[u8],
    ref_cx: f32,
    ref_cy: f32,
    target_cx: f32,
    target_cy: f32,
    scale: f32,
    angle_deg: f32,
    stride: usize,
) -> f32 {
    let rad = angle_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let inv_scale = 1.0 / scale;

    let mut inter = 0usize;
    let mut land_cnt = 0usize;
    let mut ref_cnt = 0usize;

    let mut y = 0;
    while y < MASK_H {
        let dy = (y as f32 - target_cy) * inv_scale;
        let row = y * MASK_W;
        let mut x = 0;
        while x < MASK_W {
            let is_sand = active_land[row + x];
            let dx = (x as f32 - target_cx) * inv_scale;
            let rx = (ref_cx + dx * cos_a + dy * sin_a).round() as i32;
            let ry = (ref_cy - dx * sin_a + dy * cos_a).round() as i32;
            let is_ref = if rx >= 0 && rx < MASK_W as i32 && ry >= 0 && ry < MASK_H as i32 {
                bit_at(ref_bits, rx as usize, ry as usize)
            } else {
                false
            };

            if is_sand {
                land_cnt += 1;
            }
            if is_ref {
                ref_cnt += 1;
            }
            if is_sand && is_ref {
                inter += 1;
            }
            x += stride;
        }
        y += stride;
    }

    if land_cnt + ref_cnt == 0 {
        0.0
    } else {
        (2.0 * inter as f32) / (land_cnt + ref_cnt) as f32
    }
}

#[allow(clippy::too_many_arguments)]
fn find_best_rotation_angle(
    active_land: &[bool],
    ref_bits: &[u8],
    ref_cx: f32,
    ref_cy: f32,
    target_cx: f32,
    target_cy: f32,
    scale: f32,
    mode: IslandRotationMode,
    base_angle_deg: f32,
) -> f32 {
    let (min_off, max_off) = match mode {
        IslandRotationMode::Fixed => return base_angle_deg,
        IslandRotationMode::Auto45 => (-45i32, 45i32),
        IslandRotationMode::Auto360 => (-180i32, 174i32),
    };

    // Passe 1 : balayage grossier tous les 6° (sous-échantillonné 2x2 → < 0,25 ms)
    let mut best_coarse = 0i32;
    let mut best_dice = -1.0f32;
    let mut off = min_off;
    while off <= max_off {
        let ang = base_angle_deg + off as f32;
        let d = eval_dice_at_angle(
            active_land,
            ref_bits,
            ref_cx,
            ref_cy,
            target_cx,
            target_cy,
            scale,
            ang,
            2,
        );
        if d > best_dice {
            best_dice = d;
            best_coarse = off;
        }
        off += 6;
    }

    // Passe 2 : raffinement au degré près autour du meilleur angle (±6°) en pleine résolution
    let mut best_fine = best_coarse;
    let mut best_fine_dice = -1.0f32;
    let lo = (best_coarse - 6).max(if mode == IslandRotationMode::Auto45 { -45 } else { -186 });
    let hi = (best_coarse + 6).min(if mode == IslandRotationMode::Auto45 { 45 } else { 186 });
    for o in lo..=hi {
        let ang = base_angle_deg + o as f32;
        let d = eval_dice_at_angle(
            active_land,
            ref_bits,
            ref_cx,
            ref_cy,
            target_cx,
            target_cy,
            scale,
            ang,
            1,
        );
        if d > best_fine_dice {
            best_fine_dice = d;
            best_fine = o;
        }
    }

    base_angle_deg + best_fine as f32
}

#[inline]
fn bit_at(bits: &[u8], x: usize, y: usize) -> bool {
    let idx = y * MASK_W + x;
    (bits[idx >> 3] & (1 << (idx & 7))) != 0
}

fn mask_stats(bits: &[u8]) -> (f32, f32, usize) {
    let mut sx = 0.0f32;
    let mut sy = 0.0f32;
    let mut cnt = 0usize;
    for y in 0..MASK_H {
        for x in 0..MASK_W {
            if bit_at(bits, x, y) {
                sx += x as f32;
                sy += y as f32;
                cnt += 1;
            }
        }
    }
    if cnt == 0 {
        (MASK_W as f32 * 0.5, MASK_H as f32 * 0.5, 0)
    } else {
        (sx / cnt as f32, sy / cnt as f32, cnt)
    }
}

fn extract_transformed_contour(
    bits: &[u8],
    ref_cx: f32,
    ref_cy: f32,
    target_cx: f32,
    target_cy: f32,
    scale: f32,
    angle_deg: f32,
) -> Vec<[f32; 2]> {
    let rad = angle_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();

    let mut pts = Vec::new();
    for y in 0..MASK_H {
        for x in 0..MASK_W {
            if !bit_at(bits, x, y) {
                continue;
            }
            let is_edge = x == 0
                || y == 0
                || x + 1 == MASK_W
                || y + 1 == MASK_H
                || !bit_at(bits, x - 1, y)
                || !bit_at(bits, x + 1, y)
                || !bit_at(bits, x, y - 1)
                || !bit_at(bits, x, y + 1);
            if is_edge {
                let dx = x as f32 - ref_cx;
                let dy = y as f32 - ref_cy;
                let tx = target_cx + scale * (dx * cos_a - dy * sin_a);
                let ty = target_cy + scale * (dx * sin_a + dy * cos_a);
                let nx = tx / MASK_W as f32;
                let ny = ty / MASK_H as f32;
                if (0.0..=1.0).contains(&nx) && (0.0..=1.0).contains(&ny) {
                    pts.push([nx, ny]);
                }
            }
        }
    }
    pts
}

fn remove_border_blobs(grid: &mut [bool], w: usize, h: usize) {
    let mut q = VecDeque::new();
    for x in 0..w {
        for &y in &[0, h - 1] {
            let idx = y * w + x;
            if grid[idx] {
                grid[idx] = false;
                q.push_back((x, y));
            }
        }
    }
    for y in 0..h {
        for &x in &[0, w - 1] {
            let idx = y * w + x;
            if grid[idx] {
                grid[idx] = false;
                q.push_back((x, y));
            }
        }
    }
    while let Some((cx, cy)) = q.pop_front() {
        for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
            let nx = cx as i32 + dx;
            let ny = cy as i32 + dy;
            if nx >= 0 && nx < w as i32 && ny >= 0 && ny < h as i32 {
                let idx = ny as usize * w + nx as usize;
                if grid[idx] {
                    grid[idx] = false;
                    q.push_back((nx as usize, ny as usize));
                }
            }
        }
    }
}

fn largest_component(grid: &[bool], w: usize, h: usize) -> (Vec<bool>, usize, f32, f32) {
    let mut visited = vec![false; w * h];
    let mut best_pixels: Vec<usize> = Vec::new();
    let mut best_cx = w as f32 * 0.5;
    let mut best_cy = h as f32 * 0.5;

    let mut q = VecDeque::new();
    for y in 0..h {
        for x in 0..w {
            let start = y * w + x;
            if !grid[start] || visited[start] {
                continue;
            }
            visited[start] = true;
            q.push_back((x, y));
            let mut comp = Vec::new();
            let mut sx = 0.0f32;
            let mut sy = 0.0f32;
            while let Some((cx, cy)) = q.pop_front() {
                let cidx = cy * w + cx;
                comp.push(cidx);
                sx += cx as f32;
                sy += cy as f32;
                for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = cx as i32 + dx;
                    let ny = cy as i32 + dy;
                    if nx >= 0 && nx < w as i32 && ny >= 0 && ny < h as i32 {
                        let nidx = ny as usize * w + nx as usize;
                        if grid[nidx] && !visited[nidx] {
                            visited[nidx] = true;
                            q.push_back((nx as usize, ny as usize));
                        }
                    }
                }
            }
            if comp.len() > best_pixels.len() {
                best_cx = sx / comp.len() as f32;
                best_cy = sy / comp.len() as f32;
                best_pixels = comp;
            }
        }
    }

    let mut out = vec![false; w * h];
    for &idx in &best_pixels {
        out[idx] = true;
    }
    (out, best_pixels.len(), best_cx, best_cy)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_transformed_island_elev(
        bits: &[u8],
        angle_deg: f32,
        scale: f32,
        shift_x: f32,
        shift_y: f32,
    ) -> Vec<f32> {
        let (rcx, rcy, _) = mask_stats(bits);
        let tcx = rcx + shift_x;
        let tcy = rcy + shift_y;
        let rad = angle_deg.to_radians();
        let cos_a = rad.cos();
        let sin_a = rad.sin();
        let inv_s = 1.0 / scale;

        let mut elev = vec![-50.0f32; MASK_W * MASK_H];
        for y in 0..MASK_H {
            let dy = (y as f32 - tcy) * inv_s;
            for x in 0..MASK_W {
                let dx = (x as f32 - tcx) * inv_s;
                let rx = (rcx + dx * cos_a + dy * sin_a).round() as i32;
                let ry = (rcy - dx * sin_a + dy * cos_a).round() as i32;
                if rx >= 0 && rx < MASK_W as i32 && ry >= 0 && ry < MASK_H as i32 {
                    if bit_at(bits, rx as usize, ry as usize) {
                        elev[y * MASK_W + x] = 80.0;
                    }
                }
            }
        }
        elev
    }

    #[test]
    fn perfect_australia_island_scores_near_100() {
        let aus = &ISLANDS[0];
        let elev = make_transformed_island_elev(&aus.bits, 0.0, 1.0, 0.0, 0.0);
        let tv = TerrainView {
            width: MASK_W,
            height: MASK_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: MASK_W,
            roi_h: MASK_H,
            elev_mm: &elev,
        };
        let mut game = IslandGame::start(Some("australia"), true, HashMap::new(), 1);
        game.step(0.25, &tv);
        assert!(game.has_valid_island);
        assert!(game.current_score > 95.0, "score={}", game.current_score);
        assert!(game.best_angle_deg.abs() <= 2.0, "angle={}", game.best_angle_deg);
    }

    #[test]
    fn rotated_and_scaled_australia_recovers_angle_and_scores_high() {
        let aus = &ISLANDS[0];
        let elev = make_transformed_island_elev(&aus.bits, 28.0, 0.82, 4.0, -3.0);
        let tv = TerrainView {
            width: MASK_W,
            height: MASK_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: MASK_W,
            roi_h: MASK_H,
            elev_mm: &elev,
        };
        let mut game = IslandGame::start(Some("australia"), true, HashMap::new(), 1);
        game.step(0.25, &tv);
        assert!(game.has_valid_island);
        assert!(
            game.current_score > 90.0,
            "score={} angle={} scale={}",
            game.current_score,
            game.best_angle_deg,
            game.best_scale
        );
        assert!(
            (game.best_angle_deg - 28.0).abs() <= 3.0,
            "expected ~28 deg, got {}",
            game.best_angle_deg
        );
    }

    #[test]
    fn full_360_rotation_finds_upside_down_island() {
        let aus = &ISLANDS[0];
        let elev = make_transformed_island_elev(&aus.bits, 145.0, 0.90, 0.0, 0.0);
        let tv = TerrainView {
            width: MASK_W,
            height: MASK_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: MASK_W,
            roi_h: MASK_H,
            elev_mm: &elev,
        };
        let mut game = IslandGame::start(Some("australia"), true, HashMap::new(), 1);
        game.set_rotation_mode(IslandRotationMode::Auto360);
        game.step(0.25, &tv);
        assert!(game.has_valid_island);
        assert!(
            game.current_score > 90.0,
            "score={} angle={}",
            game.current_score,
            game.best_angle_deg
        );
        assert!(
            (game.best_angle_deg - 145.0).abs() <= 3.0,
            "expected ~145 deg, got {}",
            game.best_angle_deg
        );
    }
}
