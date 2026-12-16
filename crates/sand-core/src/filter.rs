//! Filtrage temporel, spatial, comblement des trous (inpainting) et champ de gradients.
//!
//! Portage propre et sans bug de `KinectGrabber` (`Magic-Sand-old`, inspiré de `FrameFilter`
//! d'Oliver Kreylos / SARndbox).

/// Rectangle d'intérêt (ROI) en pixels sur la carte de profondeur Kinect (`640×480`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Roi {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Roi {
    pub fn full(width: u32, height: u32) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    /// Borne le rectangle dans les dimensions `[0..frame_w, 0..frame_h]`.
    pub fn clamped(self, frame_w: u32, frame_h: u32) -> Self {
        let x = self.x.min(frame_w.saturating_sub(1));
        let y = self.y.min(frame_h.saturating_sub(1));
        let width = self.width.max(1).min(frame_w.saturating_sub(x));
        let height = self.height.max(1).min(frame_h.saturating_sub(y));
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn min_x(self) -> usize {
        self.x as usize
    }
    pub fn max_x(self) -> usize {
        (self.x + self.width) as usize
    }
    pub fn min_y(self) -> usize {
        self.y as usize
    }
    pub fn max_y(self) -> usize {
        (self.y + self.height) as usize
    }
}

/// Paramètres du filtre de profondeur (reprend tous les contrôles de `Magic-Sand-old`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterConfig {
    /// Nombre d'images dans la fenêtre glissante de moyenne temporelle (1 = pas de lissage temporel).
    pub num_averaging_slots: usize,
    /// Variance maximale (mm²) pour considérer un pixel comme stable.
    pub max_variance: f32,
    /// Hystérésis (mm) : écart minimum pour mettre à jour un pixel stable (supprime le scintillement).
    pub hysteresis_mm: f32,
    /// Mode « Réaction rapide » : réinitialise la moyenne dès qu'un grand changement survient (ex. main).
    pub follow_big_changes: bool,
    /// Seuil d'un « grand changement » en mm.
    pub big_change_mm: f32,
    /// Active le filtre passe-bas spatial 2 passes (`[1, 2, 1] / 4`).
    pub spatial_filtering: bool,
    /// Active le comblement des pixels invalides / trous (inpainting voisinage 5×5 + moyenne ROI).
    pub inpaint_outliers: bool,
    /// Filtre toute l'image au lieu de se limiter à la ROI.
    pub full_frame_filtering: bool,
    /// Plafond de détection en mm (`maxOffset`) : ignore tout ce qui est plus proche (mains au-dessus du bac).
    pub ceiling_depth_mm: f32,
    /// Résolution (en pixels) de la grille de gradient (défaut : 10 -> grille 64×48).
    pub grad_field_resolution: usize,
}

impl Default for FilterConfig {
    fn default() -> Self {
        Self {
            num_averaging_slots: 12,
            max_variance: 25.0,
            hysteresis_mm: 1.5,
            follow_big_changes: true,
            big_change_mm: 15.0,
            spatial_filtering: true,
            inpaint_outliers: true,
            full_frame_filtering: true,
            ceiling_depth_mm: 450.0,
            grad_field_resolution: 10,
        }
    }
}

const INITIAL_SENTINEL: f32 = 0.0;

/// Filtre de profondeur temps réel (moyenne glissante + hystérésis + inpainting + filtre spatial + gradients).
pub struct DepthFilter {
    width: usize,
    height: usize,
    config: FilterConfig,
    roi: Roi,

    // Buffers circulaires & statistiques (un par pixel)
    averaging_buffer: Vec<f32>, // num_averaging_slots * width * height
    averaging_slot_idx: usize,
    stat_count: Vec<u32>,
    stat_sum: Vec<f64>,
    stat_sum_sq: Vec<f64>,
    valid_buffer: Vec<f32>,

    // Sorties
    filtered: Vec<f32>,
    grad_cols: usize,
    grad_rows: usize,
    grad_field: Vec<[f32; 2]>,
    frame_count: u64,
}

impl DepthFilter {
    pub fn new(width: u32, height: u32, config: FilterConfig, roi: Roi) -> Self {
        let w = width as usize;
        let h = height as usize;
        let slots = config.num_averaging_slots.clamp(1, 60);
        let mut cfg = config;
        cfg.num_averaging_slots = slots;
        cfg.grad_field_resolution = cfg.grad_field_resolution.max(2);

        let grad_cols = (w / cfg.grad_field_resolution).max(1);
        let grad_rows = (h / cfg.grad_field_resolution).max(1);
        let n = w * h;

        Self {
            width: w,
            height: h,
            config: cfg,
            roi: roi.clamped(width, height),
            averaging_buffer: vec![INITIAL_SENTINEL; slots * n],
            averaging_slot_idx: 0,
            stat_count: vec![0; n],
            stat_sum: vec![0.0; n],
            stat_sum_sq: vec![0.0; n],
            valid_buffer: vec![INITIAL_SENTINEL; n],
            filtered: vec![0.0; n],
            grad_cols,
            grad_rows,
            grad_field: vec![[0.0, 0.0]; grad_cols * grad_rows],
            frame_count: 0,
        }
    }

    pub fn config(&self) -> FilterConfig {
        self.config
    }

    pub fn roi(&self) -> Roi {
        self.roi
    }

    pub fn set_roi(&mut self, roi: Roi) {
        let clamped = roi.clamped(self.width as u32, self.height as u32);
        if clamped != self.roi {
            self.roi = clamped;
            self.reset();
        }
    }

    pub fn set_config(&mut self, mut config: FilterConfig) {
        config.num_averaging_slots = config.num_averaging_slots.clamp(1, 60);
        config.grad_field_resolution = config.grad_field_resolution.max(2);
        let needs_realloc = config.num_averaging_slots != self.config.num_averaging_slots
            || config.grad_field_resolution != self.config.grad_field_resolution;
        self.config = config;
        if needs_realloc {
            let n = self.width * self.height;
            self.averaging_buffer = vec![INITIAL_SENTINEL; config.num_averaging_slots * n];
            self.grad_cols = (self.width / config.grad_field_resolution).max(1);
            self.grad_rows = (self.height / config.grad_field_resolution).max(1);
            self.grad_field = vec![[0.0, 0.0]; self.grad_cols * self.grad_rows];
            self.reset();
        }
    }

    /// Réinitialise les buffers temporels (utile après changement de ROI ou de scène).
    pub fn reset(&mut self) {
        self.averaging_buffer.fill(INITIAL_SENTINEL);
        self.averaging_slot_idx = 0;
        self.stat_count.fill(0);
        self.stat_sum.fill(0.0);
        self.stat_sum_sq.fill(0.0);
        self.valid_buffer.fill(INITIAL_SENTINEL);
        self.filtered.fill(0.0);
        self.grad_field.fill([0.0, 0.0]);
        self.frame_count = 0;
    }

    pub fn is_stabilized(&self) -> bool {
        self.frame_count >= (self.config.num_averaging_slots as u64).min(15)
    }

    /// Dernière carte de profondeur filtrée (en millimètres, `0.0` = invalide).
    pub fn filtered(&self) -> &[f32] {
        &self.filtered
    }

    /// Champ de gradients (pente du sable, utile pour l'eau et les jeux).
    pub fn gradient_field(&self) -> (usize, usize, &[[f32; 2]]) {
        (self.grad_cols, self.grad_rows, &self.grad_field)
    }

    fn active_bounds(&self) -> (usize, usize, usize, usize) {
        if self.config.full_frame_filtering {
            (0, self.width, 0, self.height)
        } else {
            // Extension de 2 pixels autour de la ROI (comme Magic-Sand-old) pour éviter les effets de bord.
            let min_x = self.roi.min_x().saturating_sub(2);
            let min_y = self.roi.min_y().saturating_sub(2);
            let max_x = (self.roi.max_x() + 2).min(self.width);
            let max_y = (self.roi.max_y() + 2).min(self.height);
            (min_x, max_x, min_y, max_y)
        }
    }

    /// Traite une nouvelle image de profondeur brute `u16` (en millimètres) et retourne la carte filtrée.
    pub fn process(&mut self, raw_depth_mm: &[u16]) -> &[f32] {
        let n = self.width * self.height;
        if raw_depth_mm.len() != n {
            return &self.filtered;
        }

        let (min_x, max_x, min_y, max_y) = self.active_bounds();
        let slots = self.config.num_averaging_slots;
        let ceiling = self.config.ceiling_depth_mm;

        if !self.config.full_frame_filtering {
            self.filtered.fill(0.0);
        }

        if slots < 2 {
            // Mode sans moyenne temporelle : copie directe filtrée par plafond.
            for y in min_y..max_y {
                let row = y * self.width;
                for x in min_x..max_x {
                    let idx = row + x;
                    let v = raw_depth_mm[idx] as f32;
                    self.filtered[idx] = if v > ceiling { v } else { 0.0 };
                }
            }
        } else {
            let min_samples = slots.div_ceil(2).max(1) as u32;
            let max_var = self.config.max_variance as f64;
            let hyst = self.config.hysteresis_mm;
            let follow_big = self.config.follow_big_changes;
            let big_change = self.config.big_change_mm;
            let slot_offset = self.averaging_slot_idx * n;

            for y in min_y..max_y {
                let row = y * self.width;
                for x in min_x..max_x {
                    let idx = row + x;
                    let new_val = raw_depth_mm[idx] as f32;
                    let old_val = self.averaging_buffer[slot_offset + idx];

                    if new_val > ceiling {
                        if follow_big && self.stat_count[idx] > 0 {
                            let old_mean = (self.stat_sum[idx] / self.stat_count[idx] as f64) as f32;
                            if (old_mean - new_val).abs() >= big_change {
                                for s in 0..slots {
                                    self.averaging_buffer[s * n + idx] = new_val;
                                }
                                let nv = new_val as f64;
                                self.stat_count[idx] = slots as u32;
                                self.stat_sum[idx] = nv * slots as f64;
                                self.stat_sum_sq[idx] = nv * nv * slots as f64;
                                self.valid_buffer[idx] = new_val;
                                self.filtered[idx] = new_val;
                                continue;
                            }
                        }

                        self.averaging_buffer[slot_offset + idx] = new_val;
                        let nv = new_val as f64;
                        self.stat_count[idx] += 1;
                        self.stat_sum[idx] += nv;
                        self.stat_sum_sq[idx] += nv * nv;

                        if old_val != INITIAL_SENTINEL {
                            let ov = old_val as f64;
                            self.stat_count[idx] = self.stat_count[idx].saturating_sub(1);
                            self.stat_sum[idx] -= ov;
                            self.stat_sum_sq[idx] -= ov * ov;
                        }
                    }

                    let count = self.stat_count[idx];
                    if count >= min_samples {
                        let cf = count as f64;
                        let sum = self.stat_sum[idx];
                        let sum_sq = self.stat_sum_sq[idx];
                        // Variance : E[X²] - E[X]² <= max_var <=> sum_sq * N <= max_var * N² + sum²
                        if sum_sq * cf <= max_var * cf * cf + sum * sum {
                            let new_mean = (sum / cf) as f32;
                            let prev = self.valid_buffer[idx];
                            if prev == INITIAL_SENTINEL || (new_mean - prev).abs() >= hyst {
                                self.valid_buffer[idx] = new_mean;
                            }
                        }
                    }

                    self.filtered[idx] = self.valid_buffer[idx];
                }
            }

            self.averaging_slot_idx = (self.averaging_slot_idx + 1) % slots;
        }

        self.frame_count += 1;

        if self.config.inpaint_outliers {
            self.apply_outlier_inpainting(min_x, max_x, min_y, max_y);
        }

        if self.config.spatial_filtering {
            self.apply_spatial_filter(min_x, max_x, min_y, max_y);
        }

        self.update_gradient_field(min_x, max_x, min_y, max_y);

        &self.filtered
    }

    /// Comble les pixels invalides (`0.0`) dans la ROI par moyenne locale (fenêtre 5×5) ou moyenne ROI.
    fn apply_outlier_inpainting(&mut self, min_x: usize, max_x: usize, min_y: usize, max_y: usize) {
        let mut roi_sum = 0.0f64;
        let mut roi_count = 0usize;

        for y in min_y..max_y {
            let row = y * self.width;
            for x in min_x..max_x {
                let v = self.filtered[row + x];
                if v > 0.0 {
                    roi_sum += v as f64;
                    roi_count += 1;
                }
            }
        }

        if roi_count == 0 {
            return;
        }
        let roi_avg = (roi_sum / roi_count as f64) as f32;
        let radius = 5usize;

        for y in min_y..max_y {
            let row = y * self.width;
            for x in min_x..max_x {
                if self.filtered[row + x] > 0.0 {
                    continue;
                }

                let tx0 = x.saturating_sub(radius).max(min_x);
                let tx1 = (x + radius + 1).min(max_x);
                let ty0 = y.saturating_sub(radius).max(min_y);
                let ty1 = (y + radius + 1).min(max_y);

                let mut sum = 0.0f64;
                let mut cnt = 0usize;
                for ny in ty0..ty1 {
                    let nrow = ny * self.width;
                    for nx in tx0..tx1 {
                        let v = self.filtered[nrow + nx];
                        if v > 0.0 {
                            sum += v as f64;
                            cnt += 1;
                        }
                    }
                }

                self.filtered[row + x] = if cnt > 0 {
                    (sum / cnt as f64) as f32
                } else {
                    roi_avg
                };
            }
        }
    }

    /// Filtre passe-bas séparable 2 passes (`[1, 2, 1] / 4`) sur la zone active (sans débordement).
    fn apply_spatial_filter(&mut self, min_x: usize, max_x: usize, min_y: usize, max_y: usize) {
        if max_x - min_x < 3 || max_y - min_y < 3 {
            return;
        }
        let w = self.width;

        for _pass in 0..2 {
            // Passe verticale (colonnes)
            for x in min_x..max_x {
                let first_idx = min_y * w + x;
                let mut last_val = self.filtered[first_idx];
                let next_val = self.filtered[(min_y + 1) * w + x];
                if last_val > 0.0 && next_val > 0.0 {
                    self.filtered[first_idx] = (last_val * 2.0 + next_val) / 3.0;
                }

                for y in (min_y + 1)..(max_y - 1) {
                    let idx = y * w + x;
                    let cur = self.filtered[idx];
                    let nxt = self.filtered[(y + 1) * w + x];
                    if last_val > 0.0 && cur > 0.0 && nxt > 0.0 {
                        self.filtered[idx] = (last_val + cur * 2.0 + nxt) * 0.25;
                    }
                    last_val = cur;
                }

                let last_idx = (max_y - 1) * w + x;
                let cur = self.filtered[last_idx];
                if last_val > 0.0 && cur > 0.0 {
                    self.filtered[last_idx] = (last_val + cur * 2.0) / 3.0;
                }
            }

            // Passe horizontale (lignes)
            for y in min_y..max_y {
                let row = y * w;
                let first_idx = row + min_x;
                let mut last_val = self.filtered[first_idx];
                let next_val = self.filtered[first_idx + 1];
                if last_val > 0.0 && next_val > 0.0 {
                    self.filtered[first_idx] = (last_val * 2.0 + next_val) / 3.0;
                }

                for x in (min_x + 1)..(max_x - 1) {
                    let idx = row + x;
                    let cur = self.filtered[idx];
                    let nxt = self.filtered[idx + 1];
                    if last_val > 0.0 && cur > 0.0 && nxt > 0.0 {
                        self.filtered[idx] = (last_val + cur * 2.0 + nxt) * 0.25;
                    }
                    last_val = cur;
                }

                let last_idx = row + (max_x - 1);
                let cur = self.filtered[last_idx];
                if last_val > 0.0 && cur > 0.0 {
                    self.filtered[last_idx] = (last_val + cur * 2.0) / 3.0;
                }
            }
        }
    }

    /// Calcule la pente moyenne sur une grille basse résolution (ex. 64×48) pour la physique future.
    fn update_gradient_field(&mut self, min_x: usize, max_x: usize, min_y: usize, max_y: usize) {
        let res = self.config.grad_field_resolution;
        let w = self.width;
        let max_grad = 100.0f32;

        for gy in 0..self.grad_rows {
            let py0 = gy * res;
            let py1 = py0 + res - 1;
            for gx in 0..self.grad_cols {
                let px0 = gx * res;
                let px1 = px0 + res - 1;
                let gidx = gy * self.grad_cols + gx;

                if px0 < min_x || px1 >= max_x || py0 < min_y || py1 >= max_y {
                    self.grad_field[gidx] = [0.0, 0.0];
                    continue;
                }

                let mut sx = 0.0f32;
                let mut cx = 0u32;
                let mut sy = 0.0f32;
                let mut cy = 0u32;

                for i in 0..res {
                    let a = self.filtered[(py0 + i) * w + px0];
                    let b = self.filtered[(py0 + i) * w + px1];
                    if a > 0.0 && b > 0.0 {
                        sx += a - b;
                        cx += 1;
                    }
                    let c = self.filtered[py0 * w + px0 + i];
                    let d = self.filtered[py1 * w + px0 + i];
                    if c > 0.0 && d > 0.0 {
                        sy += c - d;
                        cy += 1;
                    }
                }

                if cx > 0 && cy > 0 {
                    let mut vx = sx / (res as f32 * cx as f32);
                    let mut vy = sy / (res as f32 * cy as f32);
                    let len = (vx * vx + vy * vy).sqrt();
                    if len > max_grad {
                        let s = max_grad / len;
                        vx *= s;
                        vy *= s;
                    }
                    self.grad_field[gidx] = [vx, vy];
                } else {
                    self.grad_field[gidx] = [0.0, 0.0];
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporal_filter_converges_and_inpaints_holes() {
        let cfg = FilterConfig {
            num_averaging_slots: 4,
            spatial_filtering: false,
            inpaint_outliers: true,
            full_frame_filtering: true,
            ..FilterConfig::default()
        };

        let mut filter = DepthFilter::new(16, 16, cfg, Roi::full(16, 16));
        let mut frame = vec![1000u16; 16 * 16];
        frame[8 * 16 + 8] = 0; // trou au centre

        for _ in 0..4 {
            filter.process(&frame);
        }

        let out = filter.filtered();
        assert!((out[0] - 1000.0).abs() < 0.1);
        // Le trou au centre doit avoir été comblé à 1000 mm.
        assert!((out[8 * 16 + 8] - 1000.0).abs() < 0.1);
    }

    #[test]
    fn follow_big_change_updates_immediately() {
        let cfg = FilterConfig {
            num_averaging_slots: 10,
            follow_big_changes: true,
            big_change_mm: 20.0,
            spatial_filtering: false,
            inpaint_outliers: false,
            ..FilterConfig::default()
        };

        let mut filter = DepthFilter::new(8, 8, cfg, Roi::full(8, 8));
        let f1 = vec![1000u16; 64];
        for _ in 0..6 {
            filter.process(&f1);
        }
        assert!((filter.filtered()[0] - 1000.0).abs() < 0.1);

        let f2 = vec![850u16; 64];
        filter.process(&f2);
        assert!((filter.filtered()[0] - 850.0).abs() < 0.1);
    }
}
