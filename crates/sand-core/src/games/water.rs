//! Addon pédagogique « Pluie & Écoulement d'eau » (simulation rapide type Shallow-Water / cellulaire).
//!
//! Fonctionne sur une grille 120×90 à 30 Hz (< 0,4 ms/frame) :
//! - L'eau s'écoule naturellement selon la pente totale `(sable + eau)`, forme des rivières,
//!   remplit les cuvettes/lacs, s'arrête derrière les barrages construits par les élèves !
//! - Supporte : Pluie continue, Nuage sous la main (détecté au-dessus du bac), Averse, Inondation et Séchage.

use super::boids::TerrainView;

pub const WATER_W: usize = 120;
pub const WATER_H: usize = 90;

pub struct WaterSim {
    pub enabled: bool,
    pub rain_continuous: bool,
    pub hand_rain: bool,
    water: Vec<f32>,      // hauteur d'eau en mm par cellule
    next_water: Vec<f32>,
    terrain_h: Vec<f32>,  // altitude sable échantillonnée en mm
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
            water: vec![0.0; n],
            next_water: vec![0.0; n],
            terrain_h: vec![0.0; n],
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

    /// Déclenche une grosse averse globale (idéal en classe pour observer les bassins versants).
    pub fn trigger_rainstorm(&mut self) {
        self.enabled = true;
        for i in 0..self.water.len() {
            let drop = 8.0 + self.next_rand() * 14.0;
            self.water[i] = (self.water[i] + drop).min(160.0);
        }
    }

    /// Fait pleuvoir localement autour de `(nx, ny)` dans `[0..1]`.
    pub fn add_rain_at(&mut self, nx: f32, ny: f32, radius_norm: f32, amount_mm: f32) {
        let cx = nx * WATER_W as f32;
        let cy = ny * WATER_H as f32;
        let r = (radius_norm * WATER_W as f32).max(3.0);
        let r2 = r * r;
        let x0 = (cx - r).floor().max(0.0) as usize;
        let x1 = (cx + r).ceil().min((WATER_W - 1) as f32) as usize;
        let y0 = (cy - r).floor().max(0.0) as usize;
        let y1 = (cy + r).ceil().min((WATER_H - 1) as f32) as usize;
        for y in y0..=y1 {
            let dy = y as f32 - cy;
            for x in x0..=x1 {
                let dx = x as f32 - cx;
                if dx * dx + dy * dy <= r2 {
                    let idx = y * WATER_W + x;
                    self.water[idx] = (self.water[idx] + amount_mm).min(180.0);
                }
            }
        }
    }

    /// Vide toute l'eau instantanément (sécheresse).
    pub fn clear(&mut self) {
        self.water.fill(0.0);
        self.next_water.fill(0.0);
    }

    /// Avance la simulation d'écoulement de 3 sous-itérations pour des rivières fluides.
    pub fn step(&mut self, dt: f32, terrain: &TerrainView<'_>) {
        if !self.enabled {
            return;
        }

        // 1. Échantillonne le relief sable sur la grille 120×90
        for y in 0..WATER_H {
            let ny = (y as f32 + 0.5) / WATER_H as f32;
            let row = y * WATER_W;
            for x in 0..WATER_W {
                let nx = (x as f32 + 0.5) / WATER_W as f32;
                let e = terrain.elevation_at(nx, ny);
                self.terrain_h[row + x] = e;

                // Pluie sous la main : si un objet/main est détecté > 165 mm au-dessus du plan de base
                if self.hand_rain && e > 165.0 && e < 340.0 {
                    self.water[row + x] = (self.water[row + x] + 32.0 * dt).min(140.0);
                }
            }
        }

        // 2. Pluie continue (gouttes aléatoires sur tout le bac)
        if self.rain_continuous {
            for _ in 0..45 {
                let rx = (self.next_rand() * WATER_W as f32) as usize;
                let ry = (self.next_rand() * WATER_H as f32) as usize;
                let idx = ry.min(WATER_H - 1) * WATER_W + rx.min(WATER_W - 1);
                self.water[idx] = (self.water[idx] + 18.0).min(160.0);
            }
        }

        // 3. Diffusion / écoulement cellulaire vers les voisins plus bas (3 passes par frame)
        let evap = 1.0 - (0.045 * dt).clamp(0.0, 0.05);
        for _ in 0..3 {
            self.next_water.copy_from_slice(&self.water);
            for y in 1..(WATER_H - 1) {
                let row = y * WATER_W;
                for x in 1..(WATER_W - 1) {
                    let idx = row + x;
                    let w = self.water[idx];
                    if w < 0.25 {
                        continue;
                    }
                    let surface = self.terrain_h[idx] + w;
                    let neighbors = [idx - 1, idx + 1, idx - WATER_W, idx + WATER_W];

                    let mut diffs = [0.0f32; 4];
                    let mut sum_diff = 0.0f32;
                    for (k, &ni) in neighbors.iter().enumerate() {
                        let ns = self.terrain_h[ni] + self.water[ni];
                        let d = surface - ns;
                        if d > 0.2 {
                            diffs[k] = d;
                            sum_diff += d;
                        }
                    }

                    if sum_diff > 0.0 {
                        // Écoule au maximum 45 % de la hauteur d'eau ou de la différence moyenne
                        let max_out = (w * 0.45).min(sum_diff * 0.22);
                        self.next_water[idx] -= max_out;
                        for (k, &ni) in neighbors.iter().enumerate() {
                            if diffs[k] > 0.0 {
                                self.next_water[ni] += max_out * (diffs[k] / sum_diff);
                            }
                        }
                    }
                }
            }

            // Évacuation douce sur les bords du bac + légère évaporation naturelle
            for x in 0..WATER_W {
                self.next_water[x] *= 0.6;
                self.next_water[(WATER_H - 1) * WATER_W + x] *= 0.6;
            }
            for y in 0..WATER_H {
                self.next_water[y * WATER_W] *= 0.6;
                self.next_water[y * WATER_W + WATER_W - 1] *= 0.6;
            }
            for v in &mut self.next_water {
                *v *= evap;
                if *v < 0.15 {
                    *v = 0.0;
                }
            }
            std::mem::swap(&mut self.water, &mut self.next_water);
        }
    }

    /// Encode la carte d'eau en `u8` (0..255, où 255 = >= 60 mm d'eau) pour envoi binaire ultra-léger (10,8 Ko).
    pub fn encode_u8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.water.len());
        for &w in &self.water {
            let v = ((w / 55.0).clamp(0.0, 1.0) * 255.0).round() as u8;
            out.push(v);
        }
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
                elev[y * WATER_W + x] = (WATER_W - x) as f32 * 2.0; // pente descendante vers la droite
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
        for _ in 0..20 {
            sim.step(0.033, &tv);
        }
        let right_water: f32 = sim.water[45 * WATER_W + 40..45 * WATER_W + 80].iter().sum();
        assert!(right_water > 1.0, "L'eau doit s'écouler vers la droite");
    }
}
