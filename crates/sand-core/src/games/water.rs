//! Addon pédagogique « Pluie & Rivières » (cycle de l'eau calibré : nuages mobiles, main, rivières & crues lisibles).
//!
//! Coût CPU très léger (< 0,35 ms/frame sur grille 120×90 à 30 Hz) :
//! - Écoulement Shallow-Water calibré (vitesse progressive : une crue traverse le bac en ~4-6 s)
//! - Nuages météo mobiles : se chargent sur la mer et déposent de vrais ruisseaux visibles sur les terres/montagnes
//! - Nuage sous la main (Kinect réelle : détecte une main >= 135 mm au-dessus du plan de base)
//! - Encodage non-linéaire (`sqrt`) pour rendre les ruisseaux fins nettement visibles sans inonder toute la carte
//! - Drainage progressif dans la mer (estuaires propres) et infiltration douce sur les pentes sèches

use crate::aruco::{MarkerRole, TrackedMarker};

use super::boids::TerrainView;

pub const WATER_W: usize = 120;
pub const WATER_H: usize = 90;

#[derive(Debug, Clone)]
pub struct WeatherCloud {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub radius: f32,
    pub moisture: f32, // 0..1 (se recharge sur la mer, se vide en pluie sur le relief)
    pub raining: bool,
}

pub struct WaterSim {
    pub enabled: bool,
    pub rain_continuous: bool, // Active les nuages météo mobiles avec précipitations
    pub hand_rain: bool,
    pub mountain_springs: bool,
    pub wind_angle_rad: Option<f32>, // Direction du vent pilotée par la girouette ArUco (ID 11)
    pub weather_clouds: Vec<WeatherCloud>,
    pub hand_clouds: Vec<[f32; 2]>,
    pub springs: Vec<[f32; 2]>,
    water: Vec<f32>,
    terrain_h: Vec<f32>,
    flux_r: Vec<f32>, // flux signé (x,y) -> (x+1,y)
    flux_d: Vec<f32>, // flux signé (x,y) -> (x,y+1)
    out_scale: Vec<f32>,
    speed: Vec<f32>,
    spring_timer: f32,
    flood_timer: f32,
    rng_state: u32,
}

impl Default for WaterSim {
    fn default() -> Self {
        Self::new()
    }
}

impl WaterSim {
    pub fn new() -> Self {
        let n = WATER_W * WATER_H;
        Self {
            enabled: false,
            rain_continuous: false,
            hand_rain: true,
            mountain_springs: false,
            wind_angle_rad: None,
            weather_clouds: Vec::new(),
            hand_clouds: Vec::new(),
            springs: Vec::new(),
            water: vec![0.0; n],
            terrain_h: vec![0.0; n],
            flux_r: vec![0.0; n],
            flux_d: vec![0.0; n],
            out_scale: vec![1.0; n],
            speed: vec![0.0; n],
            spring_timer: 1.0,
            flood_timer: 0.0,
            rng_state: 0x1234_5678,
        }
    }

    fn next_rand(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        (x as f32) / (u32::MAX as f32)
    }

    /// Hauteur d'eau simulée (en mm) aux coordonnées normalisées `[0..1]×[0..1]`.
    pub fn water_at(&self, nx: f32, ny: f32) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        let x = (nx.clamp(0.0, 0.999) * WATER_W as f32) as usize;
        let y = (ny.clamp(0.0, 0.999) * WATER_H as f32) as usize;
        self.water[y * WATER_W + x]
    }

    /// Déclenche une averse ciblée : fait apparaître un nuage d'orage chargé + pluie douce sur les reliefs.
    pub fn trigger_rainstorm(&mut self) {
        self.enabled = true;
        if self.weather_clouds.len() < 4 {
            let y = 0.25 + self.next_rand() * 0.5;
            let vy = (self.next_rand() - 0.5) * 0.012;
            self.weather_clouds.push(WeatherCloud {
                x: 0.14,
                y,
                vx: 0.042,
                vy,
                radius: 0.105,
                moisture: 1.0,
                raining: true,
            });
        } else if let Some(c) = self.weather_clouds.first_mut() {
            c.moisture = 1.0;
            c.raining = true;
        }
        // Fine averse initiale sur les terres émergées pour démarrer les ruisseaux
        for i in 0..self.water.len() {
            if self.terrain_h[i] >= 0.0 {
                let drop = 1.2 + self.next_rand() * 2.4;
                self.water[i] = (self.water[i] + drop).min(70.0);
            }
        }
    }

    /// Déclenche une crue progressive (3,2 s de montée d'eau depuis les hauts bassins / sources)
    /// qui dévale les vallées pendant plusieurs secondes sans téléporter ni tout noyer.
    pub fn trigger_flood(&mut self) {
        self.enabled = true;
        self.flood_timer = 3.2;
    }

    /// Fait pleuvoir localement autour de `(nx, ny)` dans `[0..1]`.
    pub fn add_rain_at(&mut self, nx: f32, ny: f32, radius_norm: f32, amount_mm: f32) {
        let cx = nx * WATER_W as f32;
        let cy = ny * WATER_H as f32;
        let r = (radius_norm * WATER_W as f32).max(2.5);
        let r2 = r * r;
        let x0 = (cx - r).floor().max(0.0) as usize;
        let x1 = (cx + r).ceil().min((WATER_W - 1) as f32) as usize;
        let y0 = (cy - r).floor().max(0.0) as usize;
        let y1 = (cy + r).ceil().min((WATER_H - 1) as f32) as usize;
        for y in y0..=y1 {
            let dy = y as f32 - cy;
            for x in x0..=x1 {
                let dx = x as f32 - cx;
                let d2 = dx * dx + dy * dy;
                if d2 <= r2 {
                    let idx = y * WATER_W + x;
                    if self.terrain_h[idx] < -5.0 {
                        continue;
                    }
                    let falloff = 1.0 - (d2 / r2).sqrt();
                    let smooth = 0.25 + 0.75 * falloff;
                    self.water[idx] = (self.water[idx] + amount_mm * smooth).min(85.0);
                }
            }
        }
    }

    /// Vide toute l'eau instantanément (sécheresse).
    pub fn clear(&mut self) {
        self.water.fill(0.0);
        self.flux_r.fill(0.0);
        self.flux_d.fill(0.0);
        self.speed.fill(0.0);
        self.flood_timer = 0.0;
        self.hand_clouds.clear();
        if !self.rain_continuous {
            self.weather_clouds.clear();
        }
    }

    /// Avance la simulation d'écoulement et les nuages mobiles (< 0,35 ms/frame).
    /// `allow_hand_detect` doit être `false` en mode bac virtuel pour éviter que les sommets soient pris pour des mains.
    /// Consomme génériquement les marqueurs ArUco `WaterSpring` (8..=9), `RainCloud` (10) et `WindVane` (11).
    pub fn step(
        &mut self,
        dt: f32,
        terrain: &TerrainView<'_>,
        allow_hand_detect: bool,
        markers: &[TrackedMarker],
    ) {
        self.wind_angle_rad = markers
            .iter()
            .find(|m| m.role == MarkerRole::WindVane)
            .map(|m| m.angle_rad);

        let has_water_token = markers
            .iter()
            .any(|m| matches!(m.role, MarkerRole::WaterSpring | MarkerRole::RainCloud));
        if has_water_token && !self.enabled {
            self.enabled = true;
        }

        if !self.enabled {
            self.hand_clouds.clear();
            self.springs.clear();
            self.weather_clouds.clear();
            self.flood_timer = 0.0;
            return;
        }

        // 1. Échantillonne le relief sable sur la grille 120×90 + détecte les mains (Kinect réelle uniquement)
        let mut left_sx = 0.0f32;
        let mut left_sy = 0.0f32;
        let mut left_n = 0u32;
        let mut right_sx = 0.0f32;
        let mut right_sy = 0.0f32;
        let mut right_n = 0u32;

        for y in 0..WATER_H {
            let ny = (y as f32 + 0.5) / WATER_H as f32;
            let row = y * WATER_W;
            for x in 0..WATER_W {
                let nx = (x as f32 + 0.5) / WATER_W as f32;
                let e = terrain.elevation_at(nx, ny);
                self.terrain_h[row + x] = e;

                // Détection de la main au-dessus du bac (130..380 mm au-dessus du plan de base)
                if allow_hand_detect && self.hand_rain && e > 130.0 && e < 380.0 {
                    if x < WATER_W / 2 {
                        left_sx += nx;
                        left_sy += ny;
                        left_n += 1;
                    } else {
                        right_sx += nx;
                        right_sy += ny;
                        right_n += 1;
                    }
                }
            }
        }

        self.hand_clouds.clear();
        if left_n >= 8 {
            self.hand_clouds
                .push([left_sx / left_n as f32, left_sy / left_n as f32]);
        }
        if right_n >= 8 {
            let rx = right_sx / right_n as f32;
            let ry = right_sy / right_n as f32;
            if let Some(first) = self.hand_clouds.first_mut() {
                let dx = first[0] - rx;
                let dy = first[1] - ry;
                if dx * dx + dy * dy < 0.04 {
                    let tot = (left_n + right_n) as f32;
                    first[0] = (left_sx + right_sx) / tot;
                    first[1] = (left_sy + right_sy) / tot;
                } else {
                    self.hand_clouds.push([rx, ry]);
                }
            } else {
                self.hand_clouds.push([rx, ry]);
            }
        }

        // Fait pleuvoir sous chaque main détectée (rayon généreux pour que l'eau coule bien autour de la main sur le sable)
        let hand_positions = self.hand_clouds.clone();
        for [hx, hy] in &hand_positions {
            self.add_rain_at(*hx, *hy, 0.075, 28.0 * dt);
        }

        // 1b. Pions ArUco d'eau : Sources (IDs 8..=9) et Nuage fixe (ID 10)
        for m in markers {
            match m.role {
                MarkerRole::WaterSpring => {
                    self.add_rain_at(m.nx, m.ny, 0.045, 26.0 * dt);
                }
                MarkerRole::RainCloud => {
                    self.add_rain_at(m.nx, m.ny, 0.075, 24.0 * dt);
                }
                _ => {}
            }
        }

        // 2. Nuages météo mobiles (cycle de l'eau : évaporation sur mer → pluie douce sur les reliefs)
        self.step_weather_clouds(dt);

        // 3. Crue progressive (si déclenchée par le bouton Crue) : rupture de lac/glacier au sommet
        //    qui dévale les vallées pendant 5-8 secondes sans jamais noyer toute la carte !
        if self.flood_timer > 0.0 {
            self.flood_timer = (self.flood_timer - dt).max(0.0);
            let mut best = (WATER_W / 2, WATER_H / 2, -1000.0f32);
            for y in 6..(WATER_H - 6) {
                let ny = (y as f32 + 0.5) / WATER_H as f32;
                let dy = (ny - 0.5) * 2.0;
                let row = y * WATER_W;
                for x in 6..(WATER_W - 6) {
                    let h = self.terrain_h[row + x];
                    if h >= 185.0 {
                        continue;
                    }
                    let nx = (x as f32 + 0.5) / WATER_W as f32;
                    if hand_positions.iter().any(|[hx, hy]| {
                        let ddx = nx - hx;
                        let ddy = ny - hy;
                        ddx * ddx + ddy * ddy < 0.015
                    }) {
                        continue;
                    }
                    let dx = (nx - 0.5) * 2.0;
                    // Départage les crêtes/plateaux uniformes vers le centre (sans déplacer un vrai sommet)
                    let score = h - 0.5 * (dy * dy + 0.25 * dx * dx);
                    if score > best.2 {
                        best = (x, y, score);
                    }
                }
            }
            let fx = (best.0 as f32 + 0.5) / WATER_W as f32;
            let fy = (best.1 as f32 + 0.5) / WATER_H as f32;
            self.add_rain_at(fx, fy, 0.080, 48.0 * dt);
        }

        // 4. Sources de montagne permanentes (2 plus hauts sommets bien espacés)
        if self.mountain_springs {
            self.spring_timer += dt;
            if self.spring_timer >= 0.6 || self.springs.is_empty() {
                self.spring_timer = 0.0;
                self.detect_mountain_springs();
            }
            let springs_copy = self.springs.clone();
            for [sx, sy] in springs_copy {
                self.add_rain_at(sx, sy, 0.030, 22.0 * dt);
            }
        } else {
            self.springs.clear();
        }

        // 5. Simulation Shallow-Water 1 passe/frame (2× plus léger CPU + vitesse d'onde lisible sur 5-8 s)
        let damp = 0.78f32;
        let accel = 0.045f32;
        let max_flux = 1.6f32;

        // 5a. Flux sur arêtes selon la pente de surface (sable + eau)
        for y in 0..WATER_H {
            let row = y * WATER_W;
            let has_down = y + 1 < WATER_H;
            for x in 0..WATER_W {
                let idx = row + x;
                let w0 = self.water[idx];
                let h0 = self.terrain_h[idx] + w0;

                if x + 1 < WATER_W {
                    let wr = self.water[idx + 1];
                    let hr = self.terrain_h[idx + 1] + wr;
                    let dh = h0 - hr;
                    if (dh > 0.0 && w0 > 0.02) || (dh < 0.0 && wr > 0.02) {
                        let f = self.flux_r[idx] * damp + dh * accel;
                        self.flux_r[idx] = f.clamp(-max_flux, max_flux);
                    } else {
                        self.flux_r[idx] *= 0.4;
                    }
                } else {
                    self.flux_r[idx] = 0.0;
                }

                if has_down {
                    let wd = self.water[idx + WATER_W];
                    let hd = self.terrain_h[idx + WATER_W] + wd;
                    let dh = h0 - hd;
                    if (dh > 0.0 && w0 > 0.02) || (dh < 0.0 && wd > 0.02) {
                        let f = self.flux_d[idx] * damp + dh * accel;
                        self.flux_d[idx] = f.clamp(-max_flux, max_flux);
                    } else {
                        self.flux_d[idx] *= 0.4;
                    }
                } else {
                    self.flux_d[idx] = 0.0;
                }
            }
        }

        // 5b. Limitation par cellule pour conserver strictement le volume (>= 0)
        for y in 0..WATER_H {
            let row = y * WATER_W;
            for x in 0..WATER_W {
                let idx = row + x;
                let mut out_sum = 0.0f32;
                let fr = self.flux_r[idx];
                if fr > 0.0 {
                    out_sum += fr;
                }
                if x > 0 {
                    let fl = self.flux_r[idx - 1];
                    if fl < 0.0 {
                        out_sum -= fl;
                    }
                }
                let fd = self.flux_d[idx];
                if fd > 0.0 {
                    out_sum += fd;
                }
                if y > 0 {
                    let fu = self.flux_d[idx - WATER_W];
                    if fu < 0.0 {
                        out_sum -= fu;
                    }
                }
                let w = self.water[idx];
                self.out_scale[idx] = if out_sum > w && out_sum > 1e-4 {
                    (w / out_sum).clamp(0.0, 1.0)
                } else {
                    1.0
                };
            }
        }

        // 5c. Applique le facteur de limitation sur chaque arête
        for y in 0..WATER_H {
            let row = y * WATER_W;
            let has_down = y + 1 < WATER_H;
            for x in 0..WATER_W {
                let idx = row + x;
                if x + 1 < WATER_W {
                    let f = self.flux_r[idx];
                    let s = if f >= 0.0 {
                        self.out_scale[idx]
                    } else {
                        self.out_scale[idx + 1]
                    };
                    self.flux_r[idx] = f * s;
                }
                if has_down {
                    let f = self.flux_d[idx];
                    let s = if f >= 0.0 {
                        self.out_scale[idx]
                    } else {
                        self.out_scale[idx + WATER_W]
                    };
                    self.flux_d[idx] = f * s;
                }
            }
        }

        // 5d. Met à jour la hauteur d'eau, l'évaporation douce et le drainage mer profonde
        let evap_mul = 1.0 - (0.015 * dt).clamp(0.0, 0.02);
        let seepage = 0.028 * dt;
        let sea_drain = 1.0 - (1.2 * dt).clamp(0.0, 0.12);
        for y in 0..WATER_H {
            let row = y * WATER_W;
            let is_border_y = y == 0 || y + 1 == WATER_H;
            for x in 0..WATER_W {
                let idx = row + x;
                let fr = self.flux_r[idx];
                let fl = if x > 0 { self.flux_r[idx - 1] } else { 0.0 };
                let fd = self.flux_d[idx];
                let fu = if y > 0 {
                    self.flux_d[idx - WATER_W]
                } else {
                    0.0
                };

                let mut w = self.water[idx] + (fl - fr) + (fu - fd);
                if is_border_y || x == 0 || x + 1 == WATER_W {
                    w *= 0.72;
                } else if self.terrain_h[idx] < -8.0 {
                    w *= sea_drain;
                } else {
                    w = (w * evap_mul - seepage).max(0.0);
                }
                if w < 0.015 {
                    w = 0.0;
                }
                self.water[idx] = w.clamp(0.0, 95.0);

                let vx = (fl + fr) * 0.5;
                let vy = (fu + fd) * 0.5;
                self.speed[idx] = (vx * vx + vy * vy).sqrt();
            }
        }
    }

    fn step_weather_clouds(&mut self, dt: f32) {
        if self.rain_continuous {
            while self.weather_clouds.len() < 3 {
                let idx = self.weather_clouds.len();
                let x = (idx as f32 * 0.34 + 0.14) % 1.0;
                let y = 0.22 + (idx as f32 * 0.27) % 0.56;
                let vx = 0.032 + self.next_rand() * 0.020;
                let vy = (self.next_rand() - 0.5) * 0.012;
                let radius = 0.078 + self.next_rand() * 0.030;
                self.weather_clouds.push(WeatherCloud {
                    x,
                    y,
                    vx,
                    vy,
                    radius,
                    moisture: 0.85,
                    raining: false,
                });
            }
        }

        let wind = self.wind_angle_rad;
        let mut drops: Vec<(f32, f32, f32, f32)> = Vec::new();
        for c in &mut self.weather_clouds {
            if let Some(ang) = wind {
                let target_vx = ang.cos() * 0.048;
                let target_vy = ang.sin() * 0.048;
                let blend = (2.8 * dt).clamp(0.0, 0.35);
                c.vx += (target_vx - c.vx) * blend;
                c.vy += (target_vy - c.vy) * blend;
            }
            c.x += c.vx * dt;
            c.y += c.vy * dt;

            if wind.is_some() {
                if self.rain_continuous {
                    if c.x > 1.12 {
                        c.x = -0.10;
                        c.moisture = (c.moisture + 0.50).min(0.95);
                    } else if c.x < -0.12 {
                        c.x = 1.10;
                        c.moisture = (c.moisture + 0.50).min(0.95);
                    }
                    if c.y > 1.12 {
                        c.y = -0.10;
                        c.moisture = (c.moisture + 0.50).min(0.95);
                    } else if c.y < -0.12 {
                        c.y = 1.10;
                        c.moisture = (c.moisture + 0.50).min(0.95);
                    }
                }
            } else {
                if c.y < 0.10 {
                    c.y = 0.10;
                    c.vy = c.vy.abs();
                } else if c.y > 0.90 {
                    c.y = 0.90;
                    c.vy = -c.vy.abs();
                }
                if c.x > 1.12 && self.rain_continuous {
                    c.x = -0.10;
                    c.moisture = (c.moisture + 0.55).min(0.95);
                }
            }

            let gx = (c.x.clamp(0.0, 0.999) * WATER_W as f32) as usize;
            let gy = (c.y.clamp(0.0, 0.999) * WATER_H as f32) as usize;
            let h = self.terrain_h[gy * WATER_W + gx];

            if h < -2.0 {
                // Au-dessus de la mer : le nuage se recharge rapidement en humidité
                c.moisture = (c.moisture + 0.28 * dt).min(1.0);
                c.raining = false;
            } else {
                // Au-dessus des terres / montagnes : dépose une pluie bien visible qui forme des ruisseaux
                let orographic = if h > 40.0 { 1.45 } else { 1.0 };
                let threshold = if h > 40.0 { 0.20 } else { 0.32 };
                if c.moisture > threshold {
                    c.raining = true;
                    let rate = 19.0 * orographic * (0.45 + 0.55 * c.moisture);
                    drops.push((c.x, c.y, c.radius * 0.72, rate * dt));
                    c.moisture = (c.moisture - 0.045 * orographic * dt).max(0.0);
                } else {
                    c.raining = false;
                    // Recharge douce même sur un bac 100 % terrestre (évite les nuages secs à vie)
                    c.moisture = (c.moisture + 0.10 * dt).min(0.75);
                }
            }
        }

        if !self.rain_continuous {
            self.weather_clouds
                .retain(|c| c.x <= 1.12 && c.moisture > 0.08);
        }

        for (cx, cy, rad, amt) in drops {
            self.add_rain_at(cx, cy, rad, amt);
        }
    }

    /// Trouve jusqu'à 2 sommets bien distincts (au-dessus de +35 mm, hors mains) pour y placer des sources continues.
    fn detect_mountain_springs(&mut self) {
        self.springs.clear();
        let near_hand = |nx: f32, ny: f32, hands: &[[f32; 2]]| {
            hands.iter().any(|[hx, hy]| {
                let ddx = nx - hx;
                let ddy = ny - hy;
                ddx * ddx + ddy * ddy < 0.015
            })
        };
        let mut best1 = (0usize, 0usize, 35.0f32);
        for y in 6..(WATER_H - 6) {
            let ny = (y as f32 + 0.5) / WATER_H as f32;
            let row = y * WATER_W;
            for x in 6..(WATER_W - 6) {
                let h = self.terrain_h[row + x];
                if h > best1.2 && h < 160.0 {
                    let nx = (x as f32 + 0.5) / WATER_W as f32;
                    if !near_hand(nx, ny, &self.hand_clouds) {
                        best1 = (x, y, h);
                    }
                }
            }
        }
        if best1.2 <= 35.0 {
            return;
        }
        let s1 = [
            (best1.0 as f32 + 0.5) / WATER_W as f32,
            (best1.1 as f32 + 0.5) / WATER_H as f32,
        ];
        self.springs.push(s1);

        let mut best2 = (0usize, 0usize, 35.0f32);
        for y in 6..(WATER_H - 6) {
            let ny = (y as f32 + 0.5) / WATER_H as f32;
            let row = y * WATER_W;
            for x in 6..(WATER_W - 6) {
                let dx = (x as f32 - best1.0 as f32) / WATER_W as f32;
                let dy = (y as f32 - best1.1 as f32) / WATER_H as f32;
                if dx * dx + dy * dy < 0.12 {
                    continue;
                }
                let h = self.terrain_h[row + x];
                if h > best2.2 && h < 160.0 {
                    let nx = (x as f32 + 0.5) / WATER_W as f32;
                    if !near_hand(nx, ny, &self.hand_clouds) {
                        best2 = (x, y, h);
                    }
                }
            }
        }
        if best2.2 > 35.0 {
            self.springs.push([
                (best2.0 as f32 + 0.5) / WATER_W as f32,
                (best2.1 as f32 + 0.5) / WATER_H as f32,
            ]);
        }
    }

    /// Encode la carte d'eau en `RG8` (`[profondeur_u8, vitesse_ecume_u8]`, 21,6 Ko).
    /// Courbe `sqrt` sur la profondeur pour que les ruisseaux fins (0,5..3 mm) soient bien visibles
    /// sans avoir besoin d'inonder la carte.
    pub fn encode_rg8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.water.len() * 2);
        for (&w, &spd) in self.water.iter().zip(self.speed.iter()) {
            let depth_norm = if w > 0.08 {
                (w / 22.0).clamp(0.0, 1.0).sqrt()
            } else {
                0.0
            };
            let depth_u8 = (depth_norm * 255.0).round() as u8;
            let foam_u8 = if w > 0.35 {
                (((spd - 0.35).max(0.0) / 2.2).clamp(0.0, 1.0) * 255.0).round() as u8
            } else {
                0
            };
            out.push(depth_u8);
            out.push(foam_u8);
        }
        out
    }

    pub fn json_state(&self) -> String {
        let wind_str = match self.wind_angle_rad {
            Some(a) => format!("{a:.3}"),
            None => "null".to_string(),
        };
        let mut out = format!(
            "{{\"enabled\":{},\"rain\":{},\"hand_rain\":{},\"springs_enabled\":{},\"wind_angle\":{wind_str},\"clouds\":[",
            self.enabled, self.rain_continuous, self.hand_rain, self.mountain_springs
        );
        for (i, &[x, y]) in self.hand_clouds.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{x:.3},{y:.3}]"));
        }
        out.push_str("],\"weather_clouds\":[");
        for (i, c) in self.weather_clouds.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "[{:.3},{:.3},{:.3},{:.2},{}]",
                c.x,
                c.y,
                c.radius,
                c.moisture,
                usize::from(c.raining)
            ));
        }
        out.push_str("],\"springs\":[");
        for (i, &[x, y]) in self.springs.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{x:.3},{y:.3}]"));
        }
        out.push_str("]}");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_flows_downhill() {
        let mut elev = vec![0.0f32; WATER_W * WATER_H];
        for y in 0..WATER_H {
            for x in 0..WATER_W {
                elev[y * WATER_W + x] = (WATER_W - x) as f32 * 2.0;
            }
        }
        let tv = TerrainView {
            width: WATER_W,
            height: WATER_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: WATER_W,
            roi_h: WATER_H,
            elev_mm: &elev,
        };
        let mut sim = WaterSim::new();
        sim.enabled = true;
        sim.add_rain_at(0.25, 0.5, 0.06, 40.0);
        for _ in 0..45 {
            sim.step(0.033, &tv, false, &[]);
        }
        let right_water: f32 = sim.water[45 * WATER_W + 40..45 * WATER_W + 80].iter().sum();
        assert!(right_water > 1.0, "L'eau doit s'écouler vers la droite");
        let rg = sim.encode_rg8();
        assert_eq!(rg.len(), WATER_W * WATER_H * 2);
    }

    #[test]
    fn weather_clouds_deposit_visible_streams_without_flooding_whole_map() {
        // Plaine inclinée + petite colline (100 % terre au-dessus de 0 mm)
        let mut elev = vec![20.0f32; WATER_W * WATER_H];
        for y in 0..WATER_H {
            for x in 0..WATER_W {
                let dx = x as f32 - 60.0;
                let dy = y as f32 - 45.0;
                elev[y * WATER_W + x] = (55.0 - (dx * dx + dy * dy).sqrt() * 0.8).max(5.0);
            }
        }
        let tv = TerrainView {
            width: WATER_W,
            height: WATER_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: WATER_W,
            roi_h: WATER_H,
            elev_mm: &elev,
        };
        let mut sim = WaterSim::new();
        sim.enabled = true;
        sim.rain_continuous = true;
        // Simule 5 secondes (150 frames)
        for _ in 0..150 {
            sim.step(0.033, &tv, false, &[]);
        }
        let rg = sim.encode_rg8();
        let depths: Vec<u8> = rg.iter().step_by(2).copied().collect();
        let max_depth = *depths.iter().max().unwrap_or(&0);
        let visible_cells = depths.iter().filter(|&&v| v >= 20).count();
        let coverage = visible_cells as f32 / depths.len() as f32;
        assert!(
            max_depth >= 70,
            "Les nuages doivent déposer de l'eau bien visible (max_depth={max_depth})"
        );
        assert!(
            coverage > 0.04 && coverage < 0.65,
            "Couverture attendue entre 4% et 65%, obtenue={:.1}%",
            coverage * 100.0
        );
    }

    #[test]
    fn hand_rain_triggers_at_realistic_height_and_flood_advances_gradually() {
        let mut elev = vec![20.0f32; WATER_W * WATER_H];
        for y in 0..WATER_H {
            for x in 0..WATER_W {
                let mut h = (WATER_W - x) as f32 * 0.4; // pente douce de 48 mm à 0 mm
                if (25..33).contains(&x) && (40..48).contains(&y) {
                    h = 165.0; // main tenue à 16,5 cm au-dessus du sable
                }
                elev[y * WATER_W + x] = h;
            }
        }
        let tv = TerrainView {
            width: WATER_W,
            height: WATER_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: WATER_W,
            roi_h: WATER_H,
            elev_mm: &elev,
        };
        let mut sim = WaterSim::new();
        sim.enabled = true;
        sim.hand_rain = true;
        sim.mountain_springs = true;
        for _ in 0..60 {
            sim.step(0.033, &tv, true, &[]);
        }
        assert_eq!(sim.hand_clouds.len(), 1, "La main à 165 mm doit déclencher un nuage");
        // Les sources de montagne ne doivent pas se placer sur la main
        for sp in &sim.springs {
            let dx = sp[0] - sim.hand_clouds[0][0];
            let dy = sp[1] - sim.hand_clouds[0][1];
            assert!(dx * dx + dy * dy >= 0.014, "Une source ne doit pas être posée sur la main");
        }
        let max_d = sim.encode_rg8().into_iter().step_by(2).max().unwrap_or(0);
        assert!(max_d >= 90, "La pluie sous la main doit être nettement visible (max_d={max_d})");

        // Vérifie aussi une main plus basse (138 mm, typique au-dessus du bac)
        let mut low_hand = elev.clone();
        for v in &mut low_hand {
            if *v > 100.0 {
                *v = 138.0;
            }
        }
        let low_tv = TerrainView {
            width: WATER_W,
            height: WATER_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: WATER_W,
            roi_h: WATER_H,
            elev_mm: &low_hand,
        };
        sim.step(0.033, &low_tv, true, &[]);
        assert_eq!(sim.hand_clouds.len(), 1, "La main à 138 mm doit aussi déclencher un nuage");

        // Test crue progressive sur vallée dégagée : ne téléporte pas en 0,5 s, avance durablement en 4 s
        let mut valley_elev = vec![0.0f32; WATER_W * WATER_H];
        for y in 0..WATER_H {
            for x in 0..WATER_W {
                valley_elev[y * WATER_W + x] = (WATER_W - x) as f32 * 0.4;
            }
        }
        let valley_tv = TerrainView {
            width: WATER_W,
            height: WATER_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: WATER_W,
            roi_h: WATER_H,
            elev_mm: &valley_elev,
        };
        let mut flood_sim = WaterSim::new();
        flood_sim.enabled = true;
        flood_sim.step(0.033, &valley_tv, false, &[]);
        flood_sim.trigger_flood();
        for _ in 0..15 {
            flood_sim.step(0.033, &valley_tv, false, &[]);
        }
        let right_at_half_sec: f32 = flood_sim.water[45 * WATER_W + 90..45 * WATER_W + 115].iter().sum();
        assert!(right_at_half_sec < 1.0, "La crue ne doit pas téléporter au bout en 0,5 s");

        for _ in 0..105 {
            flood_sim.step(0.033, &valley_tv, false, &[]);
        }
        let mut mid_band_after_4s = 0.0f32;
        for y in 35..55 {
            mid_band_after_4s += flood_sim.water[y * WATER_W + 30..y * WATER_W + 80]
                .iter()
                .sum::<f32>();
        }
        assert!(
            mid_band_after_4s > 60.0,
            "La vague de crue doit avancer durablement dans la vallée (got {mid_band_after_4s})"
        );
    }

    #[test]
    fn aruco_spring_cloud_and_wind_vane_drive_water_sim() {
        let elev = vec![20.0f32; WATER_W * WATER_H];
        let tv = TerrainView {
            width: WATER_W,
            height: WATER_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: WATER_W,
            roi_h: WATER_H,
            elev_mm: &elev,
        };
        let mut sim = WaterSim::new();
        assert!(!sim.enabled);
        let markers = [
            TrackedMarker {
                id: 8,
                role: MarkerRole::WaterSpring,
                nx: 0.3,
                ny: 0.5,
                angle_rad: 0.0,
                size_norm: 0.06,
                is_virtual: false,
            },
            TrackedMarker {
                id: 10,
                role: MarkerRole::RainCloud,
                nx: 0.7,
                ny: 0.5,
                angle_rad: 0.0,
                size_norm: 0.06,
                is_virtual: false,
            },
            TrackedMarker {
                id: 11,
                role: MarkerRole::WindVane,
                nx: 0.5,
                ny: 0.2,
                angle_rad: std::f32::consts::FRAC_PI_2,
                size_norm: 0.06,
                is_virtual: false,
            },
        ];
        sim.rain_continuous = true;
        for _ in 0..60 {
            sim.step(0.033, &tv, false, &markers);
        }
        assert!(sim.enabled, "Les cubes Eau/Nuage doivent activer l'eau automatiquement");
        assert!(sim.water_at(0.3, 0.5) > 2.0, "Source ArUco #8 doit produire de l'eau");
        assert!(sim.water_at(0.7, 0.5) > 2.0, "Nuage ArUco #10 doit faire pleuvoir");
        assert!(
            sim.weather_clouds.iter().all(|c| c.vy > 0.03),
            "La girouette ArUco #11 plein Sud doit pousser les nuages vers +Y"
        );
    }
}
