//! Jeux d'animaux BOIDS fidèlement portés de `Magic-Sand-old` (`BoidGameController` + `vehicle.cpp`).
//!
//! Deux modes de jeu :
//! - `BoidMode::Mothers` (« Les Animaux et leurs Mamans » — Thomas Wolf) :
//!   une Maman Poisson (dans l'eau) et une Maman Lapin (sur terre) attirent leurs petits ;
//!   les élèves creusent des rivières ou créent des ponts de sable pour réunir les familles.
//! - `BoidMode::TwoPlayers` (« Les Animaux du bac — 2 Joueurs » — Rasmus R. Paulsen) :
//!   bac divisé en 2 moitiés (Joueur 1 à gauche, Joueur 2 à droite), 4 niveaux de difficulté,
//!   poissons en banc (grandissent, fuient les requins, réapparaissent près de la mère poisson rose),
//!   2 requins (estomac blanc / noir affamé / rouge chasseur), lapins sur terre, scores Nourriture + Peaux.

use std::f32::consts::TAU;

/// Générateur pseudo-aléatoire léger (xorshift32, zéro dépendance externe).
#[derive(Debug, Clone)]
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    fn f32(&mut self) -> f32 {
        (self.next_u32() as f32) / (u32::MAX as f32)
    }
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + self.f32() * (hi - lo)
    }
}

/// Grille d'élévation normalisée `[0..1]×[0..1]` sur la ROI active.
pub struct TerrainView<'a> {
    pub width: usize,
    pub height: usize,
    pub roi_x: usize,
    pub roi_y: usize,
    pub roi_w: usize,
    pub roi_h: usize,
    pub elev_mm: &'a [f32],
}

impl<'a> TerrainView<'a> {
    /// Élévation en mm à la position normalisée `(nx, ny)` dans la ROI (`< 0` = eau, `>= 0` = terre).
    pub fn elevation_at(&self, nx: f32, ny: f32) -> f32 {
        let rx = (nx.clamp(0.0, 0.999) * self.roi_w as f32) as usize;
        let ry = (ny.clamp(0.0, 0.999) * self.roi_h as f32) as usize;
        let x = (self.roi_x + rx).min(self.width - 1);
        let y = (self.roi_y + ry).min(self.height - 1);
        let v = self.elev_mm[y * self.width + x];
        if v < -3000.0 {
            -10.0
        } else {
            v
        }
    }

    /// Gradient local d'élévation `(dElev/dx, dElev/dy)` en direction montante (vers la terre).
    pub fn uphill_gradient(&self, nx: f32, ny: f32) -> (f32, f32) {
        let eps = 0.015;
        let gx = self.elevation_at(nx + eps, ny) - self.elevation_at(nx - eps, ny);
        let gy = self.elevation_at(nx, ny + eps) - self.elevation_at(nx, ny - eps);
        (gx, gy)
    }

    /// Cherche un emplacement aléatoire valide dans l'eau (`in_water = true`) ou sur terre.
    fn find_random_spot(&self, rng: &mut Rng, in_water: bool, margin: f32) -> (f32, f32) {
        for _ in 0..80 {
            let x = rng.range(margin, 1.0 - margin);
            let y = rng.range(margin, 1.0 - margin);
            let e = self.elevation_at(x, y);
            if (in_water && e < -4.0) || (!in_water && e > 4.0) {
                return (x, y);
            }
        }
        (rng.range(margin, 1.0 - margin), rng.range(margin, 1.0 - margin))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoidMode {
    Mothers,
    TwoPlayers,
}

#[derive(Debug, Clone)]
pub struct Fish {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub angle: f32,
    pub size: f32,       // 3.0 .. 11.0 (comme Magic-Sand-old)
    pub age_secs: f32,
    pub death_age: f32,
    pub is_oldest: bool,
    pub is_fleeing: bool,
    pub found_mother: bool,
    pub wander_theta: f32,
}

#[derive(Debug, Clone)]
pub struct Shark {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub angle: f32,
    pub size: f32,       // 7.0 .. 10.5
    pub hunger: f32,     // 0..size*3
    pub is_hunting: bool,
    pub hunt_timer: f32,
    pub prey_idx: Option<usize>,
    pub wander_theta: f32,
}

#[derive(Debug, Clone)]
pub struct Rabbit {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub angle: f32,
    pub wait_timer: f32,
    pub hop_timer: f32,
    pub found_mother: bool,
    pub wander_theta: f32,
}

/// Contrôleur des deux jeux d'animaux (Mamans & 2 Joueurs).
pub struct BoidGame {
    pub mode: BoidMode,
    pub difficulty: u8, // 0=Débutant, 1=Novice, 2=Standard, 3=Expert
    pub fish: Vec<Fish>,
    pub sharks: Vec<Shark>,
    pub rabbits: Vec<Rabbit>,
    pub mother_fish: Option<(f32, f32)>,
    pub mother_rabbit: Option<(f32, f32)>,

    // Chronomètre & scores (mode 2 joueurs)
    pub duration_secs: f32,
    pub elapsed_secs: f32,
    pub finished: bool,
    pub p1_food: f32,
    pub p2_food: f32,
    pub p1_skins: f32,
    pub p2_skins: f32,

    rng: Rng,
}

impl BoidGame {
    /// Démarre le jeu « Les Animaux et leurs Mamans ».
    pub fn start_mothers(terrain: &TerrainView<'_>, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let mother_fish = Some(terrain.find_random_spot(&mut rng, true, 0.14));
        let mother_rabbit = Some(terrain.find_random_spot(&mut rng, false, 0.14));

        let mut game = Self {
            mode: BoidMode::Mothers,
            difficulty: 1,
            fish: Vec::new(),
            sharks: Vec::new(),
            rabbits: Vec::new(),
            mother_fish,
            mother_rabbit,
            duration_secs: 0.0,
            elapsed_secs: 0.0,
            finished: false,
            p1_food: 0.0,
            p2_food: 0.0,
            p1_skins: 0.0,
            p2_skins: 0.0,
            rng,
        };

        for _ in 0..8 {
            game.spawn_fish(terrain, None);
        }
        for _ in 0..6 {
            game.spawn_rabbit(terrain);
        }
        game
    }

    /// Démarre le jeu « Les Animaux du bac — 2 Joueurs » avec niveau 0..3.
    pub fn start_two_players(terrain: &TerrainView<'_>, difficulty: u8, duration_secs: f32, seed: u32) -> Self {
        let diff = difficulty.min(3);
        let (n_fish, n_sharks, n_rabbits) = match diff {
            0 => (10, 0, 4),
            1 => (15, 1, 6),
            2 => (20, 2, 8),
            _ => (30, 2, 10),
        };

        let mut game = Self {
            mode: BoidMode::TwoPlayers,
            difficulty: diff,
            fish: Vec::with_capacity(n_fish),
            sharks: Vec::with_capacity(n_sharks),
            rabbits: Vec::with_capacity(n_rabbits),
            mother_fish: None,
            mother_rabbit: None,
            duration_secs: duration_secs.max(30.0),
            elapsed_secs: 0.0,
            finished: false,
            p1_food: 0.0,
            p2_food: 0.0,
            p1_skins: 0.0,
            p2_skins: 0.0,
            rng: Rng::new(seed),
        };

        for _ in 0..n_fish {
            game.spawn_fish(terrain, None);
        }
        for _ in 0..n_sharks {
            game.spawn_shark(terrain);
        }
        for _ in 0..n_rabbits {
            game.spawn_rabbit(terrain);
        }
        game
    }

    /// Déplace les mamans vers de nouveaux emplacements eau/terre (mode Mamans).
    pub fn relocate_mothers(&mut self, terrain: &TerrainView<'_>) {
        if self.mode != BoidMode::Mothers {
            return;
        }
        self.mother_fish = Some(terrain.find_random_spot(&mut self.rng, true, 0.14));
        self.mother_rabbit = Some(terrain.find_random_spot(&mut self.rng, false, 0.14));
        for f in &mut self.fish {
            f.found_mother = false;
        }
        for r in &mut self.rabbits {
            r.found_mother = false;
        }
    }

    fn spawn_fish(&mut self, terrain: &TerrainView<'_>, at: Option<(f32, f32)>) {
        let (x, y) = at.unwrap_or_else(|| terrain.find_random_spot(&mut self.rng, true, 0.08));
        let angle = self.rng.range(0.0, TAU);
        let speed = 0.05;
        let death_age = self.rng.range(70.0, 140.0);
        let initial_age = if at.is_some() { 0.0 } else { self.rng.range(0.0, 35.0) };
        self.fish.push(Fish {
            x,
            y,
            vx: angle.cos() * speed,
            vy: angle.sin() * speed,
            angle,
            size: 3.5 + (initial_age / 60.0) * 4.5,
            age_secs: initial_age,
            death_age,
            is_oldest: false,
            is_fleeing: false,
            found_mother: false,
            wander_theta: angle,
        });
    }

    fn spawn_shark(&mut self, terrain: &TerrainView<'_>) {
        let (x, y) = terrain.find_random_spot(&mut self.rng, true, 0.10);
        let angle = self.rng.range(0.0, TAU);
        self.sharks.push(Shark {
            x,
            y,
            vx: angle.cos() * 0.04,
            vy: angle.sin() * 0.04,
            angle,
            size: self.rng.range(7.0, 10.0),
            hunger: 0.0,
            is_hunting: false,
            hunt_timer: 0.0,
            prey_idx: None,
            wander_theta: angle,
        });
    }

    fn spawn_rabbit(&mut self, terrain: &TerrainView<'_>) {
        let (x, y) = terrain.find_random_spot(&mut self.rng, false, 0.08);
        let angle = self.rng.range(0.0, TAU);
        self.rabbits.push(Rabbit {
            x,
            y,
            vx: 0.0,
            vy: 0.0,
            angle,
            wait_timer: self.rng.range(0.3, 1.5),
            hop_timer: 0.0,
            found_mother: false,
            wander_theta: angle,
        });
    }

    /// Avance la simulation physique des animaux d'un pas `dt` (en secondes, ~0.033 s).
    pub fn step(&mut self, dt: f32, terrain: &TerrainView<'_>) {
        let dt = dt.clamp(0.005, 0.08);

        if self.mode == BoidMode::TwoPlayers {
            if self.finished {
                return;
            }
            self.elapsed_secs += dt;
            if self.elapsed_secs >= self.duration_secs {
                self.elapsed_secs = self.duration_secs;
                self.finished = true;
                return;
            }
        } else {
            self.elapsed_secs += dt;
        }

        // 1. Repère le poisson le plus âgé (mère poisson rose en mode 2 joueurs).
        let mut oldest_idx = None;
        let mut max_age = -1.0f32;
        for (i, f) in self.fish.iter_mut().enumerate() {
            f.is_oldest = false;
            if f.age_secs > max_age {
                max_age = f.age_secs;
                oldest_idx = Some(i);
            }
        }
        let mother_fish_pos_for_respawn = if let Some(oi) = oldest_idx {
            if self.mode == BoidMode::TwoPlayers {
                self.fish[oi].is_oldest = true;
            }
            Some((self.fish[oi].x, self.fish[oi].y))
        } else {
            None
        };

        // Snapshots des positions/vitesses pour éviter les conflits d'emprunt.
        let fish_snap: Vec<(f32, f32, f32, f32, f32)> = self
            .fish
            .iter()
            .map(|f| (f.x, f.y, f.vx, f.vy, f.size))
            .collect();
        let shark_snap: Vec<(f32, f32)> = self.sharks.iter().map(|s| (s.x, s.y)).collect();

        // 2. Mise à jour des poissons (flocking + fuite requins + quête maman + éviter la terre).
        let seek_mother = self.mode == BoidMode::Mothers;
        let mother_fish_target = self.mother_fish;

        for i in 0..self.fish.len() {
            let f = &mut self.fish[i];

            if self.mode == BoidMode::TwoPlayers {
                f.age_secs += dt;
                if f.age_secs > f.death_age {
                    let pos = mother_fish_pos_for_respawn
                        .unwrap_or_else(|| terrain.find_random_spot(&mut self.rng, true, 0.08));
                    f.x = (pos.0 + self.rng.range(-0.02, 0.02)).clamp(0.05, 0.95);
                    f.y = (pos.1 + self.rng.range(-0.02, 0.02)).clamp(0.05, 0.95);
                    f.age_secs = 0.0;
                    f.death_age = self.rng.range(70.0, 140.0);
                    f.size = 3.5;
                    continue;
                }
                // Grandit avec l'âge jusqu'à 9.5
                f.size = (3.5 + (f.age_secs / 60.0) * 5.0).min(9.5);
            } else {
                f.size = 6.2;
            }

            let mut top_speed = 0.055 + f.size * 0.011;
            let mut ax = 0.0f32;
            let mut ay = 0.0f32;

            // Flocking (séparation, alignement, cohésion)
            let mut sep_x = 0.0;
            let mut sep_y = 0.0;
            let mut ali_x = 0.0;
            let mut ali_y = 0.0;
            let mut coh_x = 0.0;
            let mut coh_y = 0.0;
            let mut n_close = 0;

            for (j, &(ox, oy, ovx, ovy, _)) in fish_snap.iter().enumerate() {
                if i == j {
                    continue;
                }
                let dx = f.x - ox;
                let dy = f.y - oy;
                let d2 = dx * dx + dy * dy;
                if d2 > 1e-6 && d2 < 0.008 {
                    let d = d2.sqrt();
                    if d < 0.042 {
                        sep_x += dx / (d * d + 0.001);
                        sep_y += dy / (d * d + 0.001);
                    }
                    ali_x += ovx;
                    ali_y += ovy;
                    coh_x += ox;
                    coh_y += oy;
                    n_close += 1;
                }
            }
            if n_close > 0 {
                let nf = n_close as f32;
                ax += sep_x * 0.004;
                ay += sep_y * 0.004;
                ax += (ali_x / nf - f.vx) * 0.9;
                ay += (ali_y / nf - f.vy) * 0.9;
                ax += (coh_x / nf - f.x) * 0.6;
                ay += (coh_y / nf - f.y) * 0.6;
            }

            // Fuite des requins
            f.is_fleeing = false;
            for &(sx, sy) in &shark_snap {
                let dx = f.x - sx;
                let dy = f.y - sy;
                let d = (dx * dx + dy * dy).sqrt();
                if d < 0.16 && d > 1e-4 {
                    f.is_fleeing = true;
                    top_speed *= 1.45;
                    ax += (dx / d) * 0.65;
                    ay += (dy / d) * 0.65;
                }
            }

            // Quête de Maman Poisson (mode Mamans)
            if seek_mother {
                if let Some((mx, my)) = mother_fish_target {
                    let dx = mx - f.x;
                    let dy = my - f.y;
                    let d = (dx * dx + dy * dy).sqrt();
                    if d < 0.045 {
                        f.found_mother = true;
                        f.vx *= 0.88;
                        f.vy *= 0.88;
                    } else if d < 0.28 {
                        ax += (dx / d) * 0.42;
                        ay += (dy / d) * 0.42;
                    }
                }
            }

            // Évitement terre / plages : les poissons descendent la pente vers l'eau (< 0 mm)
            let cur_elev = terrain.elevation_at(f.x, f.y);
            let ahead_x = f.x + f.vx * 0.35;
            let ahead_y = f.y + f.vy * 0.35;
            let ahead_elev = terrain.elevation_at(ahead_x, ahead_y);
            if cur_elev > -2.0 || ahead_elev > -1.0 {
                let (gx, gy) = terrain.uphill_gradient(f.x, f.y);
                let glen = (gx * gx + gy * gy).sqrt();
                if glen > 0.5 {
                    let strength = if cur_elev > 0.0 { 0.85 } else { 0.55 };
                    ax -= (gx / glen) * strength;
                    ay -= (gy / glen) * strength;
                } else {
                    // Demi-tour si pente plate sur terre
                    ax -= f.vx * 2.5;
                    ay -= f.vy * 2.5;
                }
            }

            // Errance douce (wander)
            f.wander_theta += self.rng.range(-2.2, 2.2) * dt;
            ax += f.wander_theta.cos() * 0.16;
            ay += f.wander_theta.sin() * 0.16;

            // Bords du bac
            let (bx, by) = border_force(f.x, f.y, 0.05);
            ax += bx * 0.7;
            ay += by * 0.7;

            if !f.found_mother {
                f.vx += ax * dt;
                f.vy += ay * dt;
                let sp = (f.vx * f.vx + f.vy * f.vy).sqrt();
                if sp > top_speed {
                    f.vx = (f.vx / sp) * top_speed;
                    f.vy = (f.vy / sp) * top_speed;
                } else if sp < 0.025 {
                    let a = f.angle;
                    f.vx = a.cos() * 0.03;
                    f.vy = a.sin() * 0.03;
                }
                f.x = (f.x + f.vx * dt).clamp(0.02, 0.98);
                f.y = (f.y + f.vy * dt).clamp(0.02, 0.98);
                f.angle = f.vy.atan2(f.vx);
            }
        }

        // 3. Mise à jour des requins (mode 2 joueurs)
        let mut eaten_fish: Vec<usize> = Vec::new();
        for s in &mut self.sharks {
            s.hunger += dt * 0.45;
            if s.is_hunting {
                s.hunt_timer += dt;
                if s.hunt_timer > 10.0 {
                    s.is_hunting = false;
                    s.prey_idx = None;
                }
            } else if s.hunger > 4.0 && self.rng.f32() < dt * 1.2 {
                // Cherche le plus gros poisson proche
                let mut best_i = None;
                let mut best_sz = 3.8f32;
                for (fi, &(fx, fy, _, _, fsz)) in fish_snap.iter().enumerate() {
                    let d = ((s.x - fx).powi(2) + (s.y - fy).powi(2)).sqrt();
                    if d < 0.25 && fsz > best_sz {
                        best_sz = fsz;
                        best_i = Some(fi);
                    }
                }
                if best_i.is_some() {
                    s.prey_idx = best_i;
                    s.is_hunting = true;
                    s.hunt_timer = 0.0;
                }
            }

            // Mort de faim si coincé trop longtemps -> réapparaît là où il y a le plus de poissons
            if s.hunger > s.size * 3.0 && !fish_snap.is_empty() {
                let mut best_pos = (fish_snap[0].0, fish_snap[0].1);
                let mut best_dens = -1.0f32;
                for &(fx, fy, _, _, _) in &fish_snap {
                    let mut dens = 0.0;
                    for &(ox, oy, _, _, osz) in &fish_snap {
                        let d = ((fx - ox).powi(2) + (fy - oy).powi(2)).sqrt();
                        if d < 0.14 {
                            dens += osz;
                        }
                    }
                    if dens > best_dens {
                        best_dens = dens;
                        best_pos = (fx, fy);
                    }
                }
                s.x = best_pos.0;
                s.y = best_pos.1;
                s.hunger = 0.0;
                s.is_hunting = false;
                s.prey_idx = None;
                continue;
            }

            let top_speed = if s.is_hunting {
                0.09 + s.size * 0.012
            } else {
                0.035 + s.size * 0.004
            };
            let mut ax = 0.0f32;
            let mut ay = 0.0f32;

            if let Some(pi) = s.prey_idx {
                if let Some(&(fx, fy, fvx, fvy, fsz)) = fish_snap.get(pi) {
                    let dx = fx - s.x;
                    let dy = fy - s.y;
                    let d = (dx * dx + dy * dy).sqrt();
                    if d < 0.032 {
                        // Poisson attrapé !
                        eaten_fish.push(pi);
                        s.hunger = (s.hunger - fsz).max(0.0);
                        s.is_hunting = false;
                        s.prey_idx = None;
                    } else {
                        let lead_x = fx + fvx * 0.25 - s.x;
                        let lead_y = fy + fvy * 0.25 - s.y;
                        let ld = (lead_x * lead_x + lead_y * lead_y).sqrt().max(1e-4);
                        ax += (lead_x / ld) * 0.65;
                        ay += (lead_y / ld) * 0.65;
                    }
                } else {
                    s.is_hunting = false;
                    s.prey_idx = None;
                }
            }

            // Évite la terre
            let cur_elev = terrain.elevation_at(s.x, s.y);
            let ahead_elev = terrain.elevation_at(s.x + s.vx * 0.35, s.y + s.vy * 0.35);
            if cur_elev > -2.0 || ahead_elev > -1.0 {
                let (gx, gy) = terrain.uphill_gradient(s.x, s.y);
                let glen = (gx * gx + gy * gy).sqrt();
                if glen > 0.5 {
                    ax -= (gx / glen) * 0.8;
                    ay -= (gy / glen) * 0.8;
                } else {
                    ax -= s.vx * 2.5;
                    ay -= s.vy * 2.5;
                }
            }

            s.wander_theta += self.rng.range(-1.6, 1.6) * dt;
            ax += s.wander_theta.cos() * 0.12;
            ay += s.wander_theta.sin() * 0.12;

            let (bx, by) = border_force(s.x, s.y, 0.06);
            ax += bx * 0.7;
            ay += by * 0.7;

            s.vx += ax * dt;
            s.vy += ay * dt;
            let sp = (s.vx * s.vx + s.vy * s.vy).sqrt();
            if sp > top_speed {
                s.vx = (s.vx / sp) * top_speed;
                s.vy = (s.vy / sp) * top_speed;
            }
            s.x = (s.x + s.vx * dt).clamp(0.03, 0.97);
            s.y = (s.y + s.vy * dt).clamp(0.03, 0.97);
            if sp > 0.005 {
                s.angle = s.vy.atan2(s.vx);
            }
        }

        // Fait réapparaître les poissons mangés comme bébés près de la mère poisson.
        for pi in eaten_fish {
            if let Some(f) = self.fish.get_mut(pi) {
                let pos = mother_fish_pos_for_respawn
                    .unwrap_or_else(|| terrain.find_random_spot(&mut self.rng, true, 0.08));
                f.x = (pos.0 + self.rng.range(-0.02, 0.02)).clamp(0.05, 0.95);
                f.y = (pos.1 + self.rng.range(-0.02, 0.02)).clamp(0.05, 0.95);
                f.age_secs = 0.0;
                f.size = 3.5;
            }
        }

        // 4. Mise à jour des lapins (sur terre : sautillent puis font une pause, fuient l'eau en montant).
        let mother_rabbit_target = self.mother_rabbit;
        for r in &mut self.rabbits {
            if r.found_mother {
                continue;
            }

            let cur_elev = terrain.elevation_at(r.x, r.y);
            let in_water = cur_elev < 0.0;

            if in_water {
                // Fuit l'eau immédiatement en montant la pente !
                r.wait_timer = 0.0;
                let (gx, gy) = terrain.uphill_gradient(r.x, r.y);
                let glen = (gx * gx + gy * gy).sqrt();
                if glen > 0.5 {
                    r.vx = (gx / glen) * 0.09;
                    r.vy = (gy / glen) * 0.09;
                } else {
                    r.vx = r.angle.cos() * 0.06;
                    r.vy = r.angle.sin() * 0.06;
                }
            } else if r.wait_timer > 0.0 {
                r.wait_timer -= dt;
                r.vx *= 0.75;
                r.vy *= 0.75;
                if r.wait_timer <= 0.0 {
                    // Choisit une nouvelle direction de bond
                    r.hop_timer = self.rng.range(0.45, 1.1);
                    let mut dir = r.angle + self.rng.range(-1.3, 1.3);
                    if seek_mother {
                        if let Some((mx, my)) = mother_rabbit_target {
                            let dx = mx - r.x;
                            let dy = my - r.y;
                            let d = (dx * dx + dy * dy).sqrt();
                            if d < 0.30 {
                                dir = dy.atan2(dx);
                            }
                        }
                    }
                    let speed = 0.075;
                    r.vx = dir.cos() * speed;
                    r.vy = dir.sin() * speed;
                }
            } else {
                r.hop_timer -= dt;
                // Vérifie si la prochaine position tombe dans l'eau
                let ahead = terrain.elevation_at(r.x + r.vx * 0.3, r.y + r.vy * 0.3);
                if ahead < 0.0 {
                    r.vx = -r.vx;
                    r.vy = -r.vy;
                    r.hop_timer = 0.25;
                }
                let (bx, by) = border_force(r.x, r.y, 0.05);
                r.vx += bx * 0.4 * dt;
                r.vy += by * 0.4 * dt;

                if r.hop_timer <= 0.0 {
                    r.wait_timer = self.rng.range(0.5, 2.2);
                }
            }

            r.x = (r.x + r.vx * dt).clamp(0.03, 0.97);
            r.y = (r.y + r.vy * dt).clamp(0.03, 0.97);
            if r.vx * r.vx + r.vy * r.vy > 0.0002 {
                r.angle = r.vy.atan2(r.vx);
            }

            if seek_mother {
                if let Some((mx, my)) = mother_rabbit_target {
                    let d = ((mx - r.x).powi(2) + (my - r.y).powi(2)).sqrt();
                    if d < 0.045 {
                        r.found_mother = true;
                        r.vx = 0.0;
                        r.vy = 0.0;
                    }
                }
            }
        }

        // 5. Calcul des scores 2 joueurs (Nourriture par poissons + Peaux par lapins)
        if self.mode == BoidMode::TwoPlayers {
            for f in &self.fish {
                let pts = f.size * 0.15 * dt;
                if f.x < 0.5 {
                    self.p1_food += pts;
                } else {
                    self.p2_food += pts;
                }
            }
            for r in &self.rabbits {
                let pts = 1.2 * dt;
                if r.x < 0.5 {
                    self.p1_skins += pts;
                } else {
                    self.p2_skins += pts;
                }
            }
        }
    }

    pub fn remaining_secs(&self) -> f32 {
        (self.duration_secs - self.elapsed_secs).max(0.0)
    }

    pub fn reunited_counts(&self) -> (usize, usize) {
        let found = self.fish.iter().filter(|f| f.found_mother).count()
            + self.rabbits.iter().filter(|r| r.found_mother).count();
        let total = self.fish.len() + self.rabbits.len();
        (found, total)
    }

    /// Sérialise l'état des animaux en JSON compact pour les clients WebSocket.
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(2048);
        let mode_str = match self.mode {
            BoidMode::Mothers => "mothers",
            BoidMode::TwoPlayers => "sandimals_2p",
        };
        let (found, total) = self.reunited_counts();

        out.push_str(&format!(
            "{{\"mode\":\"{mode_str}\",\"difficulty\":{},\"remaining_secs\":{:.1},\"finished\":{},\"p1_food\":{:.0},\"p1_skins\":{:.0},\"p2_food\":{:.0},\"p2_skins\":{:.0},\"reunited\":{found},\"total_babies\":{total},",
            self.difficulty,
            self.remaining_secs(),
            self.finished,
            self.p1_food,
            self.p1_skins,
            self.p2_food,
            self.p2_skins,
        ));

        match self.mother_fish {
            Some((x, y)) => out.push_str(&format!("\"mother_fish\":[{x:.4},{y:.4}],")),
            None => out.push_str("\"mother_fish\":null,"),
        }
        match self.mother_rabbit {
            Some((x, y)) => out.push_str(&format!("\"mother_rabbit\":[{x:.4},{y:.4}],")),
            None => out.push_str("\"mother_rabbit\":null,"),
        }

        // Poissons : [x, y, angle, size, flags] (bit0=flee, bit1=oldest, bit2=dying, bit3=found_mother)
        out.push_str("\"fish\":[");
        for (i, f) in self.fish.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let mut flags = 0u8;
            if f.is_fleeing {
                flags |= 1;
            }
            if f.is_oldest {
                flags |= 2;
            }
            if self.mode == BoidMode::TwoPlayers && (f.death_age - f.age_secs) < 10.0 {
                flags |= 4;
            }
            if f.found_mother {
                flags |= 8;
            }
            out.push_str(&format!(
                "[{:.4},{:.4},{:.3},{:.2},{}]",
                f.x, f.y, f.angle, f.size, flags
            ));
        }
        out.push_str("],\"sharks\":[");
        // Requins : [x, y, angle, size, state] (0=chill/white, 1=hungry/black, 2=hunting/red)
        for (i, s) in self.sharks.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let st = if s.is_hunting {
                2
            } else if s.hunger > s.size {
                1
            } else {
                0
            };
            out.push_str(&format!(
                "[{:.4},{:.4},{:.3},{:.2},{}]",
                s.x, s.y, s.angle, s.size, st
            ));
        }
        out.push_str("],\"rabbits\":[");
        // Lapins : [x, y, angle, found_mother(0/1)]
        for (i, r) in self.rabbits.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "[{:.4},{:.4},{:.3},{}]",
                r.x,
                r.y,
                r.angle,
                if r.found_mother { 1 } else { 0 }
            ));
        }
        out.push_str("]}");
        out
    }
}

fn border_force(x: f32, y: f32, margin: f32) -> (f32, f32) {
    let mut bx = 0.0;
    let mut by = 0.0;
    if x < margin {
        bx = 1.0;
    } else if x > 1.0 - margin {
        bx = -1.0;
    }
    if y < margin {
        by = 1.0;
    } else if y > 1.0 - margin {
        by = -1.0;
    }
    (bx, by)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boid_two_players_simulates_and_scores() {
        let mut elev = vec![-50.0f32; 64 * 48];
        for y in 0..48 {
            for x in 0..64 {
                if y > 28 {
                    elev[y * 64 + x] = 60.0;
                }
            }
        }
        let tv = TerrainView {
            width: 64,
            height: 48,
            roi_x: 0,
            roi_y: 0,
            roi_w: 64,
            roi_h: 48,
            elev_mm: &elev,
        };
        let mut game = BoidGame::start_two_players(&tv, 2, 120.0, 42);
        assert_eq!(game.fish.len(), 20);
        assert_eq!(game.sharks.len(), 2);
        assert_eq!(game.rabbits.len(), 8);
        for _ in 0..30 {
            game.step(0.033, &tv);
        }
        assert!(game.p1_food + game.p2_food > 0.0);
        assert!(game.p1_skins + game.p2_skins > 0.0);
    }
}
