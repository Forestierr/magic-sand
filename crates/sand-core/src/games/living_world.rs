//! Simulation temps réel « Monde Vivant » :
//! - Villages organiques évolutifs (Hameau → Bourg → Ville) alignés sur les routes
//! - Détails vivants de biomes (forêts diversifiées, palmiers, troupeaux, écume côtière, fumées alpines)
//! - Routes courbes lissées, ponts courts & trafic intelligent (voie droite, pentes, demi-tour en crue)
//! - Secours d'urgence (véhicule avec gyrophare envoyé vers tout village inondé)
//! - Petit train de vallée articulé sur voie ferrée douce & viaducs
//! - Ferries / bacs maritimes reliant les ports séparés par la mer
//! - Voiliers attirés par les phares ArUco, éoliennes sur les crêtes & oiseaux
//!
//! Coût CPU très léger (< 0,40 ms/frame) :
//! - Analyse géographique sur grille 60×45 rafraîchie toutes les 0,6 s
//! - Déplacement fluide du trafic, secours, train, ferries, voiliers et oiseaux à 30 Hz

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::aruco::{MarkerRole, TrackedMarker};

use super::boids::TerrainView;
use super::water::WaterSim;

const LW_W: usize = 60;
const LW_H: usize = 45;
const MAX_VILLAGES: usize = 5;
const MAX_TREES: usize = 185;
const MAX_WINDMILLS: usize = 4;
const MAX_CARS: usize = 14;
const MAX_BOATS: usize = 6;
const MAX_BIRDS: usize = 5;
const MAX_HERDS: usize = 6;
const MAX_FERRIES: usize = 2;
const MAX_FOAM_PTS: usize = 48;
const MAX_BRIDGE_CELLS: usize = 5;
const MAX_VIADUCT_CELLS: usize = 6;

#[derive(Debug, Clone)]
pub struct Village {
    pub id: u32,
    pub gx: usize,
    pub gy: usize,
    pub x: f32,
    pub y: f32,
    pub seed: u32,
    pub size: u8,                      // 3..10 bâtiments (dynamique selon growth)
    pub kind: u8,                      // 0=plaine/ferme, 1=côtier (port), 2=alpin (chalets), 3=port/phare ArUco
    pub dock_angle: f32,               // direction vers l'eau (ou angle du phare si kind==3)
    pub road_angle: f32,               // axe principal d'alignement des maisons le long de la route
    pub road_links: u8,                // nombre de routes connectées
    pub growth: f32,                   // 0.0..=1.0 (croissance dynamique selon routes/champs/port)
    pub tier: u8,                      // 0=Hameau, 1=Bourg, 2=Ville
    pub pinned_marker_id: Option<u16>, // Some(id) si ancré par un cube ArUco
    pub flooded: bool,                 // true si touché par la pluie forte / crue (sans déplacer le village)
}

#[derive(Debug, Clone)]
pub struct FieldPatch {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub kind: u8, // 0=blé doré, 1=prairie, 2=terre labourée
}

#[derive(Debug, Clone)]
pub struct Herd {
    pub x: f32,
    pub y: f32,
    pub kind: u8, // 0=moutons, 1=vaches
    pub seed: u16,
}

#[derive(Debug, Clone)]
pub struct RoadPoint {
    pub x: f32,
    pub y: f32,
    pub is_bridge: bool,
    pub slope: f32, // pente longitudinale le long de la route (mm/cellule)
    pub flooded: bool,
    pub is_pass: u8, // 0=normal, 1=col de montagne (lacets), 2=sommet du col
    pub draw: bool,  // false sur les tronçons partagés déjà dessinés (embranchements en T propres)
}

#[derive(Debug, Clone)]
pub struct Road {
    pub v_a: usize,
    pub v_b: usize,
    pub points: Vec<RoadPoint>,
}

#[derive(Debug, Clone)]
pub struct Railway {
    pub start: [f32; 2],
    pub end: [f32; 2],
    pub points: Vec<RoadPoint>,
}

#[derive(Debug, Clone)]
pub struct TrainCarPose {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
}

#[derive(Debug, Clone)]
pub struct Train {
    pub progress: f32, // distance curviligne normalisée le long de la voie
    pub dir: f32,      // +1 ou -1
    pub speed: f32,    // unités normalisées / s
    pub pause_timer: f32,
    pub moving: bool,
    pub cars: Vec<TrainCarPose>, // [locomotive, wagon1, wagon2, wagon3]
}

#[derive(Debug, Clone)]
pub struct Ferry {
    pub v_a: u32,
    pub v_b: u32,
    pub path: Vec<[f32; 2]>,
    pub progress: f32, // 0..=(path.len()-1)
    pub dir: f32,
    pub pause_timer: f32,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub moving: bool,
}

#[derive(Debug, Clone)]
pub struct Tree {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub kind: u8, // 0=feuillu, 1=sapin, 2=palmier (plage)
}

#[derive(Debug, Clone)]
pub struct Car {
    pub road_idx: usize,
    pub progress: f32,
    pub dir: f32,
    pub speed: f32,
    pub color_idx: u8,
    pub kind: u8, // 0=voiture, 1=camion, 2=secours (gyrophare)
    pub stopped: bool,
    pub stop_timer: f32,
    pub target_village_id: Option<u32>,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
}

#[derive(Debug, Clone)]
pub struct Boat {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub speed: f32,
    pub color_idx: u8,
}

#[derive(Debug, Clone)]
pub struct Bird {
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub phase: f32,
    pub speed: f32,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
}

pub struct LivingWorldSim {
    pub villages: Vec<Village>,
    pub fields: Vec<FieldPatch>,
    pub herds: Vec<Herd>,
    pub coast_foam: Vec<[f32; 3]>, // [x, y, tangent_angle]
    pub windmills: Vec<[f32; 2]>,
    pub roads: Vec<Road>,
    pub railway: Option<Railway>,
    pub train: Option<Train>,
    pub ferries: Vec<Ferry>,
    pub trees: Vec<Tree>,
    pub cars: Vec<Car>,
    pub boats: Vec<Boat>,
    pub birds: Vec<Bird>,
    elev: Vec<f32>,
    slope: Vec<f32>,
    water_depth: Vec<f32>,
    wet: Vec<bool>,
    deep_water: Vec<bool>,
    road_mask: Vec<bool>,
    road_center: Vec<bool>,
    rebuild_accum: f32,
    last_marker_sig: Vec<(u16, i32, i32)>,
    next_village_id: u32,
    rng_state: u32,
}

impl Default for LivingWorldSim {
    fn default() -> Self {
        Self::new()
    }
}

impl LivingWorldSim {
    pub fn new() -> Self {
        let n = LW_W * LW_H;
        let mut birds = Vec::with_capacity(MAX_BIRDS);
        for i in 0..MAX_BIRDS {
            let cx = 0.22 + (i as f32 * 0.15) % 0.62;
            let cy = 0.25 + (i as f32 * 0.23) % 0.50;
            let radius = 0.055 + (i % 3) as f32 * 0.025;
            let phase = i as f32 * 1.3;
            let speed = 0.55 + (i % 2) as f32 * 0.22;
            birds.push(Bird {
                cx,
                cy,
                radius,
                phase,
                speed,
                x: cx + radius * phase.cos(),
                y: cy + radius * phase.sin(),
                angle: phase + std::f32::consts::FRAC_PI_2,
            });
        }
        Self {
            villages: Vec::new(),
            fields: Vec::new(),
            herds: Vec::new(),
            coast_foam: Vec::new(),
            windmills: Vec::new(),
            roads: Vec::new(),
            railway: None,
            train: None,
            ferries: Vec::new(),
            trees: Vec::new(),
            cars: Vec::new(),
            boats: Vec::new(),
            birds,
            elev: vec![0.0; n],
            slope: vec![0.0; n],
            water_depth: vec![0.0; n],
            wet: vec![false; n],
            deep_water: vec![false; n],
            road_mask: vec![false; n],
            road_center: vec![false; n],
            rebuild_accum: 1.0,
            last_marker_sig: Vec::new(),
            next_village_id: 1,
            rng_state: 0x51A7_BEEF,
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

    /// Avance la simulation du Monde Vivant (recalcul géographique ~1,6×/s + entités mobiles à 30 Hz).
    /// Consomme génériquement les marqueurs ArUco `Village` (0..=5) et `Harbor` (6..=7).
    pub fn step(&mut self, dt: f32, terrain: &TerrainView<'_>, water: &WaterSim, markers: &[TrackedMarker]) {
        let dt = dt.clamp(0.005, 0.08);
        let sig: Vec<(u16, i32, i32)> = markers
            .iter()
            .filter(|m| matches!(m.role, MarkerRole::Village | MarkerRole::Harbor))
            .map(|m| (m.id, (m.nx * 30.0).round() as i32, (m.ny * 22.0).round() as i32))
            .collect();
        if sig != self.last_marker_sig {
            self.last_marker_sig = sig;
            self.rebuild_accum = 1.0; // Réagit immédiatement dès qu'un cube Village/Port est posé ou déplacé
        }

        // Met à jour l'angle du phare en temps réel même entre deux reconstructions
        for m in markers.iter().filter(|m| m.role == MarkerRole::Harbor) {
            if let Some(v) = self.villages.iter_mut().find(|v| v.pinned_marker_id == Some(m.id)) {
                v.dock_angle = m.angle_rad;
            }
        }

        self.rebuild_accum += dt;
        if self.rebuild_accum >= 0.60 {
            self.rebuild_accum = 0.0;
            self.sample_terrain(terrain, water);
            self.update_villages(markers);
            self.rebuild_roads();
            self.rebuild_railway();
            self.rebuild_ferries();
            self.rebuild_fields();
            self.rebuild_herds();
            self.rebuild_coast_foam();
            self.rebuild_windmills();
            self.rebuild_trees();
            self.sync_cars();
            self.sync_boats();
        }

        // Vérification instantanée de l'état "Inondé" sur chaque village & tronçon routier à 30 Hz
        for v in &mut self.villages {
            let e = terrain.elevation_at(v.x, v.y);
            let mut max_w = water.water_at(v.x, v.y);
            for (dx, dy) in [(-0.015, 0.0), (0.015, 0.0), (0.0, -0.015), (0.0, 0.015)] {
                max_w = max_w.max(water.water_at(v.x + dx, v.y + dy));
            }
            v.flooded = max_w >= 3.0 || e < -0.5;
        }
        for road in &mut self.roads {
            for pt in &mut road.points {
                let w = water.water_at(pt.x, pt.y);
                let e = terrain.elevation_at(pt.x, pt.y);
                pt.flooded = if pt.is_bridge {
                    w >= 14.0
                } else {
                    w >= 6.5 || e < -1.5
                };
            }
        }

        self.step_village_growth(dt);
        self.sync_rescue_cars();
        self.step_cars(dt);
        self.step_train(dt, water);
        self.step_ferries(dt);
        self.step_boats(dt);
        self.step_birds(dt);
    }

    fn sample_terrain(&mut self, terrain: &TerrainView<'_>, water: &WaterSim) {
        for y in 0..LW_H {
            let ny = (y as f32 + 0.5) / LW_H as f32;
            let row = y * LW_W;
            for x in 0..LW_W {
                let nx = (x as f32 + 0.5) / LW_W as f32;
                let e = terrain.elevation_at(nx, ny);
                let w = water.water_at(nx, ny);
                self.elev[row + x] = e;
                self.water_depth[row + x] = w;
                // Seul le relief physique du sable (mer / rivière creusée e < 1 mm) détermine les ponts et le tracé des routes ;
                // la pluie et les crues ne déplacent JAMAIS les routes (elles passent simplement en état flooded=true) !
                self.wet[row + x] = e < 1.0;
                self.deep_water[row + x] = e < -14.0 || (e < 2.0 && w > 18.0) || w > 24.0;
            }
        }
        for y in 0..LW_H {
            let row = y * LW_W;
            for x in 0..LW_W {
                let l = self.elev[row + x.saturating_sub(1)];
                let r = self.elev[row + (x + 1).min(LW_W - 1)];
                let u = self.elev[y.saturating_sub(1) * LW_W + x];
                let d = self.elev[(y + 1).min(LW_H - 1) * LW_W + x];
                let dx = (r - l) * 0.5;
                let dy = (d - u) * 0.5;
                self.slope[row + x] = (dx * dx + dy * dy).sqrt();
            }
        }
    }

    fn is_cell_flooded(&self, gx: usize, gy: usize) -> bool {
        let idx = gy * LW_W + gx;
        if self.elev[idx] < -0.5 {
            return true;
        }
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let nx = (gx as i32 + dx).clamp(0, LW_W as i32 - 1) as usize;
                let ny = (gy as i32 + dy).clamp(0, LW_H as i32 - 1) as usize;
                if self.water_depth[ny * LW_W + nx] >= 3.0 {
                    return true;
                }
            }
        }
        false
    }

    fn find_coast_direction(&self, gx: usize, gy: usize) -> Option<f32> {
        let mut best: Option<(f32, f32)> = None;
        for dy in -3i32..=3 {
            for dx in -3i32..=3 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = gx as i32 + dx;
                let ny = gy as i32 + dy;
                if nx < 0 || nx >= LW_W as i32 || ny < 0 || ny >= LW_H as i32 {
                    continue;
                }
                let idx = ny as usize * LW_W + nx as usize;
                if self.elev[idx] < -4.0 {
                    let d2 = (dx * dx + dy * dy) as f32;
                    if best.is_none_or(|b| d2 < b.0) {
                        best = Some((d2, (dy as f32).atan2(dx as f32)));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    fn is_valid_village_site(&self, gx: usize, gy: usize, strict: bool) -> bool {
        if gx < 3 || gx + 3 >= LW_W || gy < 3 || gy + 3 >= LW_H {
            return false;
        }
        let idx = gy * LW_W + gx;
        let e = self.elev[idx];
        let s = self.slope[idx];
        if strict {
            if self.wet[idx] || self.water_depth[idx] >= 2.0 {
                return false;
            }
            if !(4.0..=115.0).contains(&e) || s > 20.0 {
                return false;
            }
            for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                let ni = (gy as i32 + dy) as usize * LW_W + (gx as i32 + dx) as usize;
                if self.elev[ni] < 0.5 || self.elev[ni] > 140.0 {
                    return false;
                }
            }
            true
        } else {
            // Un village déjà établi ne déménage PAS à cause de la pluie/crue : il reste en place et passe en alerte « INONDÉ » !
            (-5.0..=210.0).contains(&e) && s <= 32.0
        }
    }

    fn update_villages(&mut self, markers: &[TrackedMarker]) {
        let prev_villages = self.villages.clone();

        // 1. Place d'abord les villages/ports ancrés par des cubes ArUco (IDs 0..=5 Village, 6..=7 Port/Phare)
        let mut pinned = Vec::new();
        for m in markers {
            if !matches!(m.role, MarkerRole::Village | MarkerRole::Harbor) {
                continue;
            }
            let gx = (m.nx.clamp(0.03, 0.97) * LW_W as f32).floor() as usize;
            let gy = (m.ny.clamp(0.03, 0.97) * LW_H as f32).floor() as usize;
            let gx = gx.clamp(2, LW_W - 3);
            let gy = gy.clamp(2, LW_H - 3);
            let e = self.elev[gy * LW_W + gx];
            let (kind, dock_angle) = if m.role == MarkerRole::Harbor {
                (3u8, m.angle_rad)
            } else {
                let dock = self.find_coast_direction(gx, gy);
                let k = if dock.is_some() {
                    1u8
                } else if e > 58.0 {
                    2u8
                } else {
                    0u8
                };
                (k, dock.unwrap_or(0.0))
            };
            let prev_growth = prev_villages
                .iter()
                .find(|v| v.pinned_marker_id == Some(m.id))
                .map(|v| v.growth)
                .unwrap_or(0.38);
            let tier = growth_to_tier(prev_growth);
            let size = growth_to_size(prev_growth);
            let seed = (m.id as u32 + 1).wrapping_mul(2654435761);
            pinned.push(Village {
                id: 10_000 + m.id as u32,
                gx,
                gy,
                x: m.nx.clamp(0.03, 0.97),
                y: m.ny.clamp(0.03, 0.97),
                seed,
                size,
                kind,
                dock_angle,
                road_angle: dock_angle + std::f32::consts::FRAC_PI_2,
                road_links: 0,
                growth: prev_growth,
                tier,
                pinned_marker_id: Some(m.id),
                flooded: self.is_cell_flooded(gx, gy),
            });
        }

        // 2. Conserve les villages procéduraux toujours valides et suffisamment éloignés des pions ArUco
        let min_dist2 = 10.5f32 * 10.5f32;
        let mut kept = pinned;
        for mut v in prev_villages {
            if v.pinned_marker_id.is_some() {
                continue;
            }
            if !self.is_valid_village_site(v.gx, v.gy, false) {
                continue;
            }
            let near_pinned = kept.iter().any(|p| {
                let dx = v.gx as f32 - p.gx as f32;
                let dy = v.gy as f32 - p.gy as f32;
                dx * dx + dy * dy < min_dist2 * 0.65
            });
            if near_pinned {
                continue;
            }
            let e = self.elev[v.gy * LW_W + v.gx];
            if let Some(dock_ang) = self.find_coast_direction(v.gx, v.gy) {
                v.kind = 1;
                v.dock_angle = dock_ang;
            } else if e > 58.0 {
                v.kind = 2;
            } else {
                v.kind = 0;
            }
            v.flooded = self.is_cell_flooded(v.gx, v.gy);
            kept.push(v);
        }
        self.villages = kept;

        // 3. Complète jusqu'à MAX_VILLAGES
        while self.villages.len() < MAX_VILLAGES {
            let mut best: Option<(usize, usize, f32)> = None;
            for gy in (4..(LW_H - 4)).step_by(2) {
                for gx in (4..(LW_W - 4)).step_by(2) {
                    if !self.is_valid_village_site(gx, gy, true) {
                        continue;
                    }
                    let too_close = self.villages.iter().any(|v| {
                        let dx = gx as f32 - v.gx as f32;
                        let dy = gy as f32 - v.gy as f32;
                        dx * dx + dy * dy < min_dist2
                    });
                    if too_close {
                        continue;
                    }
                    let idx = gy * LW_W + gx;
                    let e = self.elev[idx];
                    let ideal_e = 1.0 - ((e - 28.0).abs() / 65.0).clamp(0.0, 1.0);
                    let flat_score = 1.0 - (self.slope[idx] / 20.0).clamp(0.0, 1.0);
                    let near_water = if self.find_coast_direction(gx, gy).is_some() {
                        0.28
                    } else {
                        0.0
                    };
                    let jitter = cell_hash(gx, gy) * 0.08;
                    let score = ideal_e * 0.45 + flat_score * 0.55 + near_water + jitter;
                    if best.is_none_or(|b| score > b.2) {
                        best = Some((gx, gy, score));
                    }
                }
            }
            if let Some((gx, gy, _)) = best {
                let id = self.next_village_id;
                self.next_village_id += 1;
                let seed = ((gx as u32) * 73856093) ^ ((gy as u32) * 19349663) ^ (id * 83492791);
                let e = self.elev[gy * LW_W + gx];
                let (kind, dock_angle) = if let Some(ang) = self.find_coast_direction(gx, gy) {
                    (1u8, ang)
                } else if e > 58.0 {
                    (2u8, 0.0)
                } else {
                    (0u8, 0.0)
                };
                // Démarre en hameau/petit bourg et grandit ensuite selon sa connectivité
                let growth = 0.20 + (seed % 20) as f32 * 0.01;
                self.villages.push(Village {
                    id,
                    gx,
                    gy,
                    x: (gx as f32 + 0.5) / LW_W as f32,
                    y: (gy as f32 + 0.5) / LW_H as f32,
                    seed,
                    size: growth_to_size(growth),
                    kind,
                    dock_angle,
                    road_angle: ((seed % 314) as f32) * 0.01,
                    road_links: 0,
                    growth,
                    tier: growth_to_tier(growth),
                    pinned_marker_id: None,
                    flooded: self.is_cell_flooded(gx, gy),
                });
            } else {
                break;
            }
        }
    }

    /// Hiérarchie & croissance dynamique des villages :
    /// - 1 capitale régionale (ou 2 si >=5 villages) devient une vraie Grande Ville (tier=2, 11..14 bâtiments)
    /// - Les bourgs intermédiaires reliés forment des Bourgs (tier=1, 5..7 bâtiments)
    /// - Les villages périphériques, alpins ou isolés restent de petits Hameaux (tier=0, 2..3 maisons)
    /// - Tout village inondé régresse doucement jusqu'à la décrue.
    fn step_village_growth(&mut self, dt: f32) {
        let nv = self.villages.len();
        if nv == 0 {
            return;
        }
        let ferry_ids: Vec<u32> = self
            .ferries
            .iter()
            .flat_map(|f| [f.v_a, f.v_b])
            .collect();
        let fields = &self.fields;

        // Calcule le potentiel géographique de chaque village pour créer une vraie diversité de tailles
        let mut potentials: Vec<(usize, f32)> = Vec::with_capacity(nv);
        for (i, v) in self.villages.iter().enumerate() {
            let idx = v.gy * LW_W + v.gx;
            let e = self.elev[idx];
            let s = self.slope[idx];
            let has_ferry = ferry_ids.contains(&v.id);
            let near_field = fields
                .iter()
                .any(|f| (f.x - v.x).hypot(f.y - v.y) < 0.16);
            let flat_bonus = if (4.0..=52.0).contains(&e) && s < 10.0 {
                0.20
            } else {
                0.0
            };
            let alpine_pen = if v.kind == 2 || e > 65.0 { 0.30 } else { 0.0 };
            let harbor_bonus = if v.kind == 3 {
                0.26
            } else if v.kind == 1 {
                0.14
            } else {
                0.0
            };
            let tie = (v.seed % 97) as f32 * 0.0012;
            let score = (v.road_links as f32) * 0.28
                + harbor_bonus
                + if has_ferry { 0.18 } else { 0.0 }
                + if near_field { 0.14 } else { 0.0 }
                + flat_bonus
                - alpine_pen
                + tie;
            potentials.push((i, score));
        }
        potentials.sort_by(|a, b| b.1.total_cmp(&a.1));

        // Assigne le plafond de croissance selon le rang régional (garantit un vrai contraste Hameau / Bourg / Ville)
        let mut targets = vec![0.22f32; nv];
        for (rank, &(vi, score)) in potentials.iter().enumerate() {
            let v = &self.villages[vi];
            let has_ferry = ferry_ids.contains(&v.id);
            let connected = v.road_links >= 1 || has_ferry;
            if !connected {
                targets[vi] = 0.18;
            } else if rank == 0 && score >= 0.45 && v.kind != 2 {
                // Capitale régionale -> Grande Ville
                targets[vi] = 0.96;
            } else if rank == 1 && nv >= 5 && score >= 0.68 && v.road_links >= 2 && v.kind != 2 {
                // Seconde grande ville uniquement si grand carrefour plat/côtier
                targets[vi] = 0.84;
            } else if rank <= (nv / 2) && v.kind != 2 {
                // Bourg intermédiaire
                targets[vi] = 0.54;
            } else {
                // Petit hameau périphérique ou alpin
                targets[vi] = 0.22;
            }
        }

        for (i, v) in self.villages.iter_mut().enumerate() {
            let target = targets[i];
            if v.flooded {
                v.growth = (v.growth - 0.055 * dt).max(0.08);
            } else if v.growth < target {
                v.growth = (v.growth + 0.078 * dt).min(target);
            } else {
                v.growth = (v.growth - 0.038 * dt).max(target);
            }
            v.tier = growth_to_tier(v.growth);
            v.size = growth_to_size(v.growth);
        }
    }

    /// Réseau routier intelligent :
    /// - Calcule le vrai coût de trajet sur le relief (A* plat/rapide) entre paires de villages
    /// - Construit un arbre couvrant minimal (Kruskal) par temps de trajet réel
    /// - Raccorde les routes secondaires en vrais embranchements en T (sur l'axe exact, sans doublon parallèle)
    /// - Génère de vrais cols de montagne (lacets espacés) UNIQUEMENT en forte montée/descente en altitude.
    fn rebuild_roads(&mut self) {
        self.roads.clear();
        self.road_mask.fill(false);
        self.road_center.fill(false);

        let nv = self.villages.len();
        for v in &mut self.villages {
            v.road_links = 0;
        }
        if nv < 2 {
            return;
        }

        // 1. Évalue toutes les liaisons candidates selon leur vrai coût de trajet sur le terrain
        let mut edges: Vec<(f32, usize, usize)> = Vec::new();
        for i in 0..nv {
            for j in (i + 1)..nv {
                let va = &self.villages[i];
                let vb = &self.villages[j];
                if let Some((path, cost)) = self.astar_road((va.gx, va.gy), (vb.gx, vb.gy), false) {
                    if max_consecutive_wet(&self.wet, &path) <= MAX_BRIDGE_CELLS {
                        edges.push((cost, i, j));
                    }
                }
            }
        }
        edges.sort_by(|a, b| a.0.total_cmp(&b.0));

        // 2. Arbre couvrant minimal (Kruskal) : relie les villages par les trajets les plus plats et rapides
        let mut parent: Vec<usize> = (0..nv).collect();
        let mut mst_pairs: Vec<(usize, usize)> = Vec::new();
        for &(_cost, a, b) in &edges {
            let ra = uf_find(&mut parent, a);
            let rb = uf_find(&mut parent, b);
            if ra != rb {
                parent[ra] = rb;
                mst_pairs.push((a, b));
            }
        }

        let mut road_dirs: Vec<Vec<f32>> = vec![Vec::new(); nv];

        // 3. Trace chaque route en raccordant proprement sur l'axe existant (embranchements en T)
        for (idx_edge, (a, b)) in mst_pairs.into_iter().enumerate() {
            let va = &self.villages[a];
            let vb = &self.villages[b];
            let share = idx_edge > 0;
            let Some((grid_path, _)) = self.astar_road((va.gx, va.gy), (vb.gx, vb.gy), share) else {
                continue;
            };
            if max_consecutive_wet(&self.wet, &grid_path) > MAX_BRIDGE_CELLS {
                continue;
            }

            // Détermine quels points sont nouveaux vs déjà couverts par l'axe d'une route existante
            let m = grid_path.len();
            let shared: Vec<bool> = grid_path
                .iter()
                .map(|&(px, py)| self.road_center[py * LW_W + px])
                .collect();
            let mut draw_cell = vec![true; m];
            for i in 0..m {
                if shared[i] {
                    let touches_new = (i > 0 && !shared[i - 1]) || (i + 1 < m && !shared[i + 1]);
                    draw_cell[i] = touches_new;
                }
            }

            for &(px, py) in &grid_path {
                self.road_center[py * LW_W + px] = true;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let nx = (px as i32 + dx).clamp(0, LW_W as i32 - 1) as usize;
                        let ny = (py as i32 + dy).clamp(0, LW_H as i32 - 1) as usize;
                        self.road_mask[ny * LW_W + nx] = true;
                    }
                }
            }

            // Calcule la VRAIE pente longitudinale le long de la route (jamais la pente latérale vers la mer !)
            let raw_pts: Vec<RoadPoint> = grid_path
                .iter()
                .enumerate()
                .map(|(i, &(px, py))| {
                    let idx = py * LW_W + px;
                    let (p0x, p0y) = grid_path[i.saturating_sub(1)];
                    let (p1x, p1y) = grid_path[(i + 1).min(m - 1)];
                    let span = ((p1x as f32 - p0x as f32).hypot(p1y as f32 - p0y as f32)).max(1.0);
                    let long_grade =
                        (self.elev[p1y * LW_W + p1x] - self.elev[p0y * LW_W + p0x]).abs() / span;
                    RoadPoint {
                        x: (px as f32 + 0.5) / LW_W as f32,
                        y: (py as f32 + 0.5) / LW_H as f32,
                        is_bridge: self.wet[idx],
                        slope: long_grade,
                        flooded: false,
                        is_pass: 0,
                        draw: draw_cell[i],
                    }
                })
                .collect();

            // Injecte de vrais lacets de col UNIQUEMENT sur fortes montées en altitude
            let with_passes = self.inject_mountain_switchbacks(&raw_pts);
            let smoothed = smooth_road_chaikin(&with_passes, true);
            if smoothed.len() >= 3 {
                let p0 = &smoothed[0];
                let p1 = &smoothed[1.min(smoothed.len() - 1)];
                let pn = &smoothed[smoothed.len() - 1];
                let pn1 = &smoothed[smoothed.len().saturating_sub(2)];
                road_dirs[a].push((p1.y - p0.y).atan2(p1.x - p0.x));
                road_dirs[b].push((pn1.y - pn.y).atan2(pn1.x - pn.x));

                self.villages[a].road_links = self.villages[a].road_links.saturating_add(1);
                self.villages[b].road_links = self.villages[b].road_links.saturating_add(1);
                self.roads.push(Road {
                    v_a: a,
                    v_b: b,
                    points: smoothed,
                });
            }
        }

        // Aligne l'axe organique de chaque village sur sa route principale (ou sur son quai si port isolé)
        for (i, v) in self.villages.iter_mut().enumerate() {
            if let Some(&first_ang) = road_dirs[i].first() {
                v.road_angle = first_ang;
            } else if v.kind == 1 || v.kind == 3 {
                v.road_angle = v.dock_angle + std::f32::consts::FRAC_PI_2;
            }
        }
    }

    /// Transforme UNIQUEMENT les vraies montées/descentes raides en altitude en col de montagne
    /// avec de grands virages en lacets espacés (jamais sur route côtière ou chemin plat !).
    fn inject_mountain_switchbacks(&self, pts: &[RoadPoint]) -> Vec<RoadPoint> {
        if pts.len() < 5 {
            return pts.to_vec();
        }
        let mut out = Vec::with_capacity(pts.len() * 2);
        out.push(pts[0].clone());

        let mut switch_side = 1.0f32;
        let mut since_bend = 2usize; // espace les épingles (1 virage toutes les ~3 cellules)
        let mut max_pass_elev = f32::NEG_INFINITY;
        let mut summit_out_idx: Option<usize> = None;
        let mut steep_count = 0usize;

        for i in 1..(pts.len() - 1) {
            let prev = &pts[i - 1];
            let cur = &pts[i];
            let next = &pts[i + 1];

            if !cur.draw || cur.is_bridge {
                out.push(cur.clone());
                since_bend = 2;
                continue;
            }

            let gx = ((cur.x * LW_W as f32).floor() as usize).min(LW_W - 1);
            let gy = ((cur.y * LW_H as f32).floor() as usize).min(LW_H - 1);
            let e_cur = self.elev[gy * LW_W + gx];

            // Vrai col : altitude >= 45 mm ET vraie pente longitudinale (montée/descente le long de la route)
            let is_true_mountain_climb =
                (e_cur >= 45.0 && cur.slope >= 5.2) || (e_cur >= 92.0 && cur.slope >= 2.8);
            if !is_true_mountain_climb {
                out.push(cur.clone());
                since_bend = 2;
                continue;
            }

            steep_count += 1;
            since_bend += 1;

            let mut p_marked = cur.clone();
            p_marked.is_pass = 1;

            // Injecte une épingle ample tous les 3 pas en forte montée (éviter l'effet ressort serré)
            if since_bend >= 3 && i >= 2 && i + 2 < pts.len() && cur.slope >= 5.8 {
                let dx = next.x - prev.x;
                let dy = next.y - prev.y;
                let len = dx.hypot(dy).max(1e-4);
                let nx = -dy / len;
                let ny = dx / len;
                let amp = (0.016 + (cur.slope - 5.5).max(0.0) * 0.0009).clamp(0.016, 0.024);
                let wx = (cur.x + nx * amp * switch_side).clamp(0.04, 0.96);
                let wy = (cur.y + ny * amp * switch_side).clamp(0.04, 0.96);
                let wgx = ((wx * LW_W as f32).floor() as usize).min(LW_W - 1);
                let wgy = ((wy * LW_H as f32).floor() as usize).min(LW_H - 1);
                let e_bend = self.elev[wgy * LW_W + wgx];
                if !self.wet[wgy * LW_W + wgx] && (e_bend - e_cur).abs() < 28.0 {
                    p_marked.x = wx;
                    p_marked.y = wy;
                    switch_side = -switch_side;
                    since_bend = 0;
                }
            }

            if e_cur > max_pass_elev {
                max_pass_elev = e_cur;
                summit_out_idx = Some(out.len());
            }
            out.push(p_marked);
        }

        out.push(pts[pts.len() - 1].clone());
        if steep_count >= 3 && max_pass_elev >= 60.0 {
            if let Some(si) = summit_out_idx {
                if let Some(pt) = out.get_mut(si) {
                    pt.is_pass = 2; // Sommet du vrai col de montagne
                }
            }
        }
        out
    }

    /// A* rapide sur la grille 60×45 : cherche la route la plus plate et la plus rapide.
    /// Si `share_existing == true`, privilégie le raccordement EXACT sur `road_center` (embranchements en T)
    /// tout en évitant les routes parallèles collées à côté.
    fn astar_road(
        &self,
        start: (usize, usize),
        goal: (usize, usize),
        share_existing: bool,
    ) -> Option<(Vec<(usize, usize)>, f32)> {
        let n = LW_W * LW_H;
        let s_idx = start.1 * LW_W + start.0;
        let g_idx = goal.1 * LW_W + goal.0;

        let mut g_score = vec![f32::INFINITY; n];
        let mut came_from = vec![u16::MAX; n];
        let mut heap = BinaryHeap::new();

        g_score[s_idx] = 0.0;
        heap.push(AStarNode {
            f: octile_dist(start.0, start.1, goal.0, goal.1),
            idx: s_idx,
        });

        const DIRS: [(i32, i32, f32); 8] = [
            (-1, 0, 1.0),
            (1, 0, 1.0),
            (0, -1, 1.0),
            (0, 1, 1.0),
            (-1, -1, 1.414),
            (1, -1, 1.414),
            (-1, 1, 1.414),
            (1, 1, 1.414),
        ];

        let mut expanded = 0usize;
        while let Some(cur) = heap.pop() {
            if cur.idx == g_idx {
                return Some((reconstruct_path(start, g_idx, s_idx, &came_from), g_score[g_idx]));
            }
            expanded += 1;
            if expanded > 3600 {
                return None;
            }

            let cx = cur.idx % LW_W;
            let cy = cur.idx / LW_W;
            let cur_g = g_score[cur.idx];
            let e_cur = self.elev[cur.idx];

            for &(dx, dy, step_len) in &DIRS {
                let nx = cx as i32 + dx;
                let ny = cy as i32 + dy;
                if nx < 1 || nx >= LW_W as i32 - 1 || ny < 1 || ny >= LW_H as i32 - 1 {
                    continue;
                }
                let nux = nx as usize;
                let nuy = ny as usize;
                let ni = nuy * LW_W + nux;

                let e = self.elev[ni];
                if !(-20.0..=215.0).contains(&e) {
                    continue;
                }

                let mut cell_cost = if self.wet[ni] {
                    12.5
                } else {
                    let de = (e - e_cur).abs();
                    let s = self.slope[ni];
                    // Favorise surtout un dénivelé longitudinal minimal (suivre les courbes de niveau)
                    let climb_pen = if de > 9.0 {
                        de * 0.65 + (de - 9.0) * 1.4
                    } else {
                        de * 0.45
                    };
                    let cross_pen = s * 0.14;
                    let alt_pen = if e > 70.0 { (e - 70.0) * 0.05 } else { 0.0 };
                    1.0 + climb_pen + cross_pen + alt_pen
                };

                if share_existing && !self.wet[ni] {
                    if self.road_center[ni] {
                        // Fort bonus pour emprunter l'axe EXACT de la route existante (jonction en T propre)
                        cell_cost *= 0.18;
                    } else if self.road_mask[ni] && ni != s_idx && ni != g_idx {
                        // Légère répulsion juste à côté pour ne jamais longer parallèlement une route existante
                        cell_cost *= 1.45;
                    }
                }

                let tentative = cur_g + step_len * cell_cost;
                if tentative < g_score[ni] {
                    g_score[ni] = tentative;
                    came_from[ni] = cur.idx as u16;
                    let f = tentative + octile_dist(nux, nuy, goal.0, goal.1) * 0.75;
                    heap.push(AStarNode { f, idx: ni });
                }
            }
        }
        None
    }

    /// Construit une voie ferrée de vallée UNIQUEMENT entre 2 villes suffisamment éloignées
    /// et NON déjà directement reliées par une route (sur un corridor indépendant).
    fn rebuild_railway(&mut self) {
        if self.villages.len() < 2 {
            self.railway = None;
            self.train = None;
            return;
        }

        let direct_road = |a: usize, b: usize, roads: &[Road]| -> bool {
            roads
                .iter()
                .any(|r| (r.v_a == a && r.v_b == b) || (r.v_a == b && r.v_b == a))
        };

        let mut candidates: Vec<(usize, usize, f32)> = Vec::new();
        for i in 0..self.villages.len() {
            let vi = &self.villages[i];
            if self.elev[vi.gy * LW_W + vi.gx] > 95.0 {
                continue;
            }
            for j in (i + 1)..self.villages.len() {
                if direct_road(i, j, &self.roads) {
                    continue; // Ne double jamais une route directe existante !
                }
                let vj = &self.villages[j];
                if self.elev[vj.gy * LW_W + vj.gx] > 95.0 {
                    continue;
                }
                let dist = (vi.x - vj.x).hypot(vi.y - vj.y);
                if !(0.38..=0.92).contains(&dist) {
                    continue; // Pas de train entre deux villages trop proches !
                }
                let score = (vi.growth + vj.growth) * 0.8 + dist * 1.1;
                candidates.push((i, j, score));
            }
        }
        candidates.sort_by(|a, b| b.2.total_cmp(&a.2));

        let mut chosen = None;
        for (a, b, _) in candidates {
            let va = &self.villages[a];
            let vb = &self.villages[b];
            let Some(grid_path) = self.astar_railway((va.gx, va.gy), (vb.gx, vb.gy)) else {
                continue;
            };
            if max_consecutive_wet(&self.wet, &grid_path) > MAX_VIADUCT_CELLS {
                continue;
            }
            // Refuse les tracés qui longent une route existante (> 25% de chevauchement hors gares)
            let inner = grid_path.len().saturating_sub(4).max(1);
            let overlap = grid_path
                .iter()
                .skip(2)
                .take(inner)
                .filter(|&&(px, py)| self.road_mask[py * LW_W + px])
                .count();
            if (overlap as f32) / (inner as f32) >= 0.25 {
                continue;
            }
            chosen = Some((a, b, grid_path));
            break;
        }

        let Some((a, b, grid_path)) = chosen else {
            self.railway = None;
            self.train = None;
            return;
        };
        let va = &self.villages[a];
        let vb = &self.villages[b];

        for &(px, py) in &grid_path {
            self.road_mask[py * LW_W + px] = true;
        }

        let raw_pts: Vec<RoadPoint> = grid_path
            .into_iter()
            .map(|(px, py)| {
                let idx = py * LW_W + px;
                RoadPoint {
                    x: (px as f32 + 0.5) / LW_W as f32,
                    y: (py as f32 + 0.5) / LW_H as f32,
                    is_bridge: self.wet[idx],
                    slope: self.slope[idx],
                    flooded: false,
                    is_pass: 0,
                    draw: true,
                }
            })
            .collect();

        // Double passe Chaikin pour des courbes ferroviaires très douces
        let pass1 = smooth_road_chaikin(&raw_pts, false);
        let smoothed = smooth_road_chaikin(&pass1, true);
        if smoothed.len() < 4 {
            self.railway = None;
            self.train = None;
            return;
        }

        let new_start = [va.x, va.y];
        let new_end = [vb.x, vb.y];
        let same_track = self.railway.as_ref().is_some_and(|old| {
            (old.start[0] - new_start[0]).hypot(old.start[1] - new_start[1]) < 0.06
                && (old.end[0] - new_end[0]).hypot(old.end[1] - new_end[1]) < 0.06
        });

        let total_len = polyline_length(&smoothed);
        self.railway = Some(Railway {
            start: new_start,
            end: new_end,
            points: smoothed,
        });

        if !same_track || self.train.is_none() {
            let mut train = Train {
                progress: (0.08 * total_len).min(total_len * 0.5),
                dir: 1.0,
                speed: 0.065,
                pause_timer: 0.0,
                moving: true,
                cars: Vec::with_capacity(4),
            };
            if let Some(ref rail) = self.railway {
                update_train_cars(&mut train, &rail.points);
            }
            self.train = Some(train);
        } else if let (Some(train), Some(rail)) = (&mut self.train, &self.railway) {
            train.progress = train.progress.clamp(0.0, total_len.max(0.01));
            update_train_cars(train, &rail.points);
        }
    }

    fn astar_railway(&self, start: (usize, usize), goal: (usize, usize)) -> Option<Vec<(usize, usize)>> {
        let n = LW_W * LW_H;
        let s_idx = start.1 * LW_W + start.0;
        let g_idx = goal.1 * LW_W + goal.0;

        let mut g_score = vec![f32::INFINITY; n];
        let mut came_from = vec![u16::MAX; n];
        let mut heap = BinaryHeap::new();

        g_score[s_idx] = 0.0;
        heap.push(AStarNode {
            f: octile_dist(start.0, start.1, goal.0, goal.1),
            idx: s_idx,
        });

        const DIRS: [(i32, i32, f32); 8] = [
            (-1, 0, 1.0),
            (1, 0, 1.0),
            (0, -1, 1.0),
            (0, 1, 1.0),
            (-1, -1, 1.414),
            (1, -1, 1.414),
            (-1, 1, 1.414),
            (1, 1, 1.414),
        ];

        let mut expanded = 0usize;
        while let Some(cur) = heap.pop() {
            if cur.idx == g_idx {
                return Some(reconstruct_path(start, g_idx, s_idx, &came_from));
            }
            expanded += 1;
            if expanded > 3600 {
                return None;
            }
            let cx = cur.idx % LW_W;
            let cy = cur.idx / LW_W;
            let cur_g = g_score[cur.idx];

            for &(dx, dy, step_len) in &DIRS {
                let nx = cx as i32 + dx;
                let ny = cy as i32 + dy;
                if nx < 1 || nx >= LW_W as i32 - 1 || ny < 1 || ny >= LW_H as i32 - 1 {
                    continue;
                }
                let nux = nx as usize;
                let nuy = ny as usize;
                let ni = nuy * LW_W + nux;
                let e = self.elev[ni];
                if !(-18.0..=110.0).contains(&e) {
                    continue;
                }
                let cell_cost = if self.wet[ni] {
                    14.0
                } else {
                    let s = self.slope[ni];
                    let slope_pen = if s > 10.0 {
                        s * 1.5 + (s - 10.0) * 3.2
                    } else {
                        s * 0.80
                    };
                    let alt_pen = if e > 48.0 { (e - 48.0) * 0.16 } else { 0.0 };
                    // Forte pénalité pour éviter de coller aux routes existantes
                    let road_avoid = if self.road_mask[ni] { 7.5 } else { 0.0 };
                    1.0 + slope_pen + alt_pen + road_avoid
                };
                let tentative = cur_g + step_len * cell_cost;
                if tentative < g_score[ni] {
                    g_score[ni] = tentative;
                    came_from[ni] = cur.idx as u16;
                    let f = tentative + octile_dist(nux, nuy, goal.0, goal.1);
                    heap.push(AStarNode { f, idx: ni });
                }
            }
        }
        None
    }

    fn step_train(&mut self, dt: f32, water: &WaterSim) {
        let (Some(rail), Some(train)) = (&self.railway, &mut self.train) else {
            return;
        };
        let total_len = polyline_length(&rail.points);
        if total_len < 0.08 {
            return;
        }
        if train.pause_timer > 0.0 {
            train.pause_timer = (train.pause_timer - dt).max(0.0);
            train.moving = false;
            return;
        }

        // Vérifie si la voie juste devant la locomotive est submergée par une forte crue
        let ahead_d = (train.progress + train.dir * 0.032).clamp(0.0, total_len);
        let ahead_pose = sample_polyline_at(&rail.points, ahead_d);
        if water.water_at(ahead_pose.x, ahead_pose.y) >= 13.0 {
            train.moving = false;
            return;
        }

        // Ralentit en douceur à l'approche des gares terminales
        let margin = 0.055f32;
        let dist_end = train.progress.min(total_len - train.progress).max(0.0);
        let station_factor = (0.35 + (dist_end / margin).clamp(0.0, 1.0) * 0.65).clamp(0.35, 1.0);

        train.moving = true;
        train.progress += train.dir * train.speed * station_factor * dt;

        let min_p = 0.035f32.min(total_len * 0.25);
        let max_p = (total_len - min_p).max(min_p);
        if train.progress >= max_p {
            train.progress = max_p;
            train.dir = -1.0;
            train.pause_timer = 1.8;
            train.moving = false;
        } else if train.progress <= min_p {
            train.progress = min_p;
            train.dir = 1.0;
            train.pause_timer = 1.8;
            train.moving = false;
        }
        update_train_cars(train, &rail.points);
    }

    /// Relie par bac / ferry maritime les ports ou villages côtiers séparés par la mer (sans route directe).
    fn rebuild_ferries(&mut self) {
        let prev_ferries = self.ferries.clone();
        self.ferries.clear();

        let coastal: Vec<usize> = self
            .villages
            .iter()
            .enumerate()
            .filter(|(_, v)| v.kind == 1 || v.kind == 3)
            .map(|(i, _)| i)
            .collect();
        if coastal.len() < 2 {
            return;
        }

        let road_connects = |a: usize, b: usize, roads: &[Road]| -> bool {
            roads
                .iter()
                .any(|r| (r.v_a == a && r.v_b == b) || (r.v_a == b && r.v_b == a))
        };

        for idx_a in 0..coastal.len() {
            if self.ferries.len() >= MAX_FERRIES {
                break;
            }
            for idx_b in (idx_a + 1)..coastal.len() {
                if self.ferries.len() >= MAX_FERRIES {
                    break;
                }
                let a = coastal[idx_a];
                let b = coastal[idx_b];
                if road_connects(a, b, &self.roads) {
                    continue;
                }
                let va = &self.villages[a];
                let vb = &self.villages[b];
                let dist = (va.x - vb.x).hypot(va.y - vb.y);
                if !(0.16..=0.88).contains(&dist) {
                    continue;
                }
                let Some(dock_a) = self.find_offshore_water_cell(va.gx, va.gy, va.dock_angle) else {
                    continue;
                };
                let Some(dock_b) = self.find_offshore_water_cell(vb.gx, vb.gy, vb.dock_angle) else {
                    continue;
                };
                let Some(water_path) = self.astar_water(dock_a, dock_b) else {
                    continue;
                };
                if water_path.len() < 4 {
                    continue;
                }

                let raw_pts: Vec<[f32; 2]> = water_path
                    .into_iter()
                    .map(|(px, py)| [(px as f32 + 0.5) / LW_W as f32, (py as f32 + 0.5) / LW_H as f32])
                    .collect();
                let smoothed = smooth_xy_chaikin(&raw_pts);
                if smoothed.len() < 3 {
                    continue;
                }

                let max_p = (smoothed.len() - 1) as f32;
                let (progress, dir, pause_timer) = prev_ferries
                    .iter()
                    .find(|f| (f.v_a == va.id && f.v_b == vb.id) || (f.v_a == vb.id && f.v_b == va.id))
                    .map(|f| (f.progress.clamp(0.0, max_p), f.dir, f.pause_timer))
                    .unwrap_or((0.0, 1.0, 0.0));

                let mut ferry = Ferry {
                    v_a: va.id,
                    v_b: vb.id,
                    path: smoothed,
                    progress,
                    dir,
                    pause_timer,
                    x: 0.5,
                    y: 0.5,
                    angle: 0.0,
                    moving: true,
                };
                update_ferry_pose(&mut ferry);
                self.ferries.push(ferry);
            }
        }
    }

    fn find_offshore_water_cell(&self, gx: usize, gy: usize, dock_angle: f32) -> Option<(usize, usize)> {
        for step in 2..=5 {
            let nx = (gx as f32 + dock_angle.cos() * step as f32).round() as i32;
            let ny = (gy as f32 + dock_angle.sin() * step as f32).round() as i32;
            if nx >= 1 && nx < LW_W as i32 - 1 && ny >= 1 && ny < LW_H as i32 - 1 {
                let ux = nx as usize;
                let uy = ny as usize;
                if self.elev[uy * LW_W + ux] < -2.0 {
                    return Some((ux, uy));
                }
            }
        }
        // Fallback : cellule d'eau la plus proche autour du village côtier
        let mut best: Option<(f32, usize, usize)> = None;
        for dy in -4i32..=4 {
            for dx in -4i32..=4 {
                let nx = gx as i32 + dx;
                let ny = gy as i32 + dy;
                if nx < 1 || nx >= LW_W as i32 - 1 || ny < 1 || ny >= LW_H as i32 - 1 {
                    continue;
                }
                let ux = nx as usize;
                let uy = ny as usize;
                if self.elev[uy * LW_W + ux] < -3.0 {
                    let d2 = (dx * dx + dy * dy) as f32;
                    if best.is_none_or(|b| d2 < b.0) {
                        best = Some((d2, ux, uy));
                    }
                }
            }
        }
        best.map(|(_, ux, uy)| (ux, uy))
    }

    fn astar_water(&self, start: (usize, usize), goal: (usize, usize)) -> Option<Vec<(usize, usize)>> {
        let n = LW_W * LW_H;
        let s_idx = start.1 * LW_W + start.0;
        let g_idx = goal.1 * LW_W + goal.0;

        let mut g_score = vec![f32::INFINITY; n];
        let mut came_from = vec![u16::MAX; n];
        let mut heap = BinaryHeap::new();

        g_score[s_idx] = 0.0;
        heap.push(AStarNode {
            f: octile_dist(start.0, start.1, goal.0, goal.1),
            idx: s_idx,
        });

        const DIRS: [(i32, i32, f32); 8] = [
            (-1, 0, 1.0),
            (1, 0, 1.0),
            (0, -1, 1.0),
            (0, 1, 1.0),
            (-1, -1, 1.414),
            (1, -1, 1.414),
            (-1, 1, 1.414),
            (1, 1, 1.414),
        ];

        let mut expanded = 0usize;
        while let Some(cur) = heap.pop() {
            if cur.idx == g_idx {
                return Some(reconstruct_path(start, g_idx, s_idx, &came_from));
            }
            expanded += 1;
            if expanded > 3000 {
                return None;
            }
            let cx = cur.idx % LW_W;
            let cy = cur.idx / LW_W;
            let cur_g = g_score[cur.idx];

            for &(dx, dy, step_len) in &DIRS {
                let nx = cx as i32 + dx;
                let ny = cy as i32 + dy;
                if nx < 1 || nx >= LW_W as i32 - 1 || ny < 1 || ny >= LW_H as i32 - 1 {
                    continue;
                }
                let nux = nx as usize;
                let nuy = ny as usize;
                let ni = nuy * LW_W + nux;
                if self.elev[ni] >= -1.5 && ni != g_idx {
                    continue;
                }
                let cost = if self.deep_water[ni] { 1.0 } else { 1.8 };
                let tentative = cur_g + step_len * cost;
                if tentative < g_score[ni] {
                    g_score[ni] = tentative;
                    came_from[ni] = cur.idx as u16;
                    let f = tentative + octile_dist(nux, nuy, goal.0, goal.1);
                    heap.push(AStarNode { f, idx: ni });
                }
            }
        }
        None
    }

    fn step_ferries(&mut self, dt: f32) {
        for ferry in &mut self.ferries {
            if ferry.path.len() < 2 {
                continue;
            }
            if ferry.pause_timer > 0.0 {
                ferry.pause_timer = (ferry.pause_timer - dt).max(0.0);
                ferry.moving = false;
                continue;
            }
            let max_p = (ferry.path.len() - 1) as f32;
            ferry.moving = true;
            ferry.progress += ferry.dir * 2.1 * dt;
            if ferry.progress >= max_p {
                ferry.progress = max_p;
                ferry.dir = -1.0;
                ferry.pause_timer = 2.0;
                ferry.moving = false;
            } else if ferry.progress <= 0.0 {
                ferry.progress = 0.0;
                ferry.dir = 1.0;
                ferry.pause_timer = 2.0;
                ferry.moving = false;
            }
            update_ferry_pose(ferry);
        }
    }

    /// Place de petites parcelles agricoles (blé doré / prés) autour des villages de plaine.
    fn rebuild_fields(&mut self) {
        self.fields.clear();
        for v in &self.villages {
            if v.kind == 2 {
                continue;
            }
            let offsets: [(i32, i32); 6] = [(-3, -2), (3, -2), (-3, 2), (3, 2), (0, -3), (0, 3)];
            let max_fields = if v.tier >= 2 { 3 } else { 2 };
            let mut placed = 0;
            for (k, &(ox, oy)) in offsets.iter().enumerate() {
                if placed >= max_fields {
                    break;
                }
                let fx = v.gx as i32 + ox;
                let fy = v.gy as i32 + oy;
                if fx < 3 || fx >= LW_W as i32 - 3 || fy < 3 || fy >= LW_H as i32 - 3 {
                    continue;
                }
                let idx = fy as usize * LW_W + fx as usize;
                if self.wet[idx] || self.road_mask[idx] {
                    continue;
                }
                let e = self.elev[idx];
                if (6.0..=52.0).contains(&e) && self.slope[idx] < 12.0 {
                    let angle = ((v.seed + k as u32 * 37) % 100) as f32 / 100.0 * std::f32::consts::PI;
                    self.fields.push(FieldPatch {
                        x: (fx as f32 + 0.5) / LW_W as f32,
                        y: (fy as f32 + 0.5) / LW_H as f32,
                        angle,
                        kind: ((v.seed as usize + k) % 3) as u8,
                    });
                    placed += 1;
                }
            }
        }
    }

    /// Place de petits troupeaux (moutons / vaches) dans les prairies vertes autour des fermes.
    fn rebuild_herds(&mut self) {
        self.herds.clear();
        for (i, f) in self.fields.iter().enumerate() {
            if self.herds.len() >= MAX_HERDS {
                break;
            }
            // Privilégie les prairies (kind == 1) ou un champ sur deux
            if f.kind != 1 && i % 2 != 0 {
                continue;
            }
            self.herds.push(Herd {
                x: f.x,
                y: f.y,
                kind: (i % 2) as u8, // 0=moutons, 1=vaches
                seed: ((i as u16 + 1).wrapping_mul(137)) % 1000,
            });
        }
    }

    /// Extrait des segments d'écume côtière le long du rivage (plages douces comme côtes abruptes).
    fn rebuild_coast_foam(&mut self) {
        self.coast_foam.clear();
        for gy in (2..(LW_H - 2)).step_by(2) {
            let row = gy * LW_W;
            for gx in (2..(LW_W - 2)).step_by(2) {
                let idx = row + gx;
                let e = self.elev[idx];
                if e >= -1.5 {
                    continue;
                }
                let l = self.elev[idx - 1];
                let r = self.elev[idx + 1];
                let u = self.elev[idx - LW_W];
                let d = self.elev[idx + LW_W];
                let has_land = l > 1.0 || r > 1.0 || u > 1.0 || d > 1.0;
                if has_land {
                    let gx_grad = r - l;
                    let gy_grad = d - u;
                    let mag = gx_grad.hypot(gy_grad).max(1e-4);
                    // Décale légèrement l'écume vers la ligne d'eau exacte
                    let ox = (gx_grad / mag) * 0.35;
                    let oy = (gy_grad / mag) * 0.35;
                    let tangent = (-gx_grad).atan2(gy_grad);
                    self.coast_foam.push([
                        (gx as f32 + 0.5 + ox) / LW_W as f32,
                        (gy as f32 + 0.5 + oy) / LW_H as f32,
                        tangent,
                    ]);
                    if self.coast_foam.len() >= MAX_FOAM_PTS {
                        return;
                    }
                }
            }
        }
    }

    /// Installe jusqu'à 4 éoliennes sur les crêtes ventées dégagées (68..145 mm).
    fn rebuild_windmills(&mut self) {
        self.windmills.clear();
        let min_d2 = 12.0f32 * 12.0f32;
        for gy in (5..(LW_H - 5)).step_by(3) {
            for gx in (5..(LW_W - 5)).step_by(3) {
                let idx = gy * LW_W + gx;
                if self.wet[idx] || self.road_mask[idx] {
                    continue;
                }
                let e = self.elev[idx];
                if !(68.0..=145.0).contains(&e) || self.slope[idx] > 16.0 {
                    continue;
                }
                if cell_hash(gx + 13, gy + 29) > 0.35 {
                    continue;
                }
                let near_v = self.villages.iter().any(|v| {
                    let dx = gx as f32 - v.gx as f32;
                    let dy = gy as f32 - v.gy as f32;
                    dx * dx + dy * dy < 36.0
                });
                if near_v {
                    continue;
                }
                let near_w = self.windmills.iter().any(|w| {
                    let wx = w[0] * LW_W as f32;
                    let wy = w[1] * LW_H as f32;
                    let dx = gx as f32 - wx;
                    let dy = gy as f32 - wy;
                    dx * dx + dy * dy < min_d2
                });
                if near_w {
                    continue;
                }
                self.windmills
                    .push([(gx as f32 + 0.5) / LW_W as f32, (gy as f32 + 0.5) / LW_H as f32]);
                if self.windmills.len() >= MAX_WINDMILLS {
                    return;
                }
            }
        }
    }

    fn rebuild_trees(&mut self) {
        self.trees.clear();
        for gy in 2..(LW_H - 2) {
            let row = gy * LW_W;
            for gx in 2..(LW_W - 2) {
                let idx = row + gx;
                if self.wet[idx] || self.road_mask[idx] {
                    continue;
                }
                let e = self.elev[idx];
                if self.slope[idx] > 18.0 {
                    continue;
                }

                let (kind, density) = if (2.5..=11.0).contains(&e) && self.slope[idx] < 10.0 {
                    (2u8, 0.08) // Palmiers côtiers
                } else if (18.0..=56.0).contains(&e) {
                    (0u8, 0.22) // Forêts de feuillus
                } else if (56.0..=108.0).contains(&e) {
                    (1u8, 0.28) // Sapins de montagne
                } else {
                    continue;
                };

                let h = cell_hash(gx, gy);
                if h > density {
                    continue;
                }

                let near_village = self.villages.iter().any(|v| {
                    let dx = gx as f32 - v.gx as f32;
                    let dy = gy as f32 - v.gy as f32;
                    dx * dx + dy * dy < 12.0
                });
                if near_village {
                    continue;
                }

                let jx = (cell_hash(gx + 31, gy + 17) - 0.5) * 0.72;
                let jy = (cell_hash(gx + 53, gy + 71) - 0.5) * 0.72;
                self.trees.push(Tree {
                    x: ((gx as f32 + 0.5 + jx) / LW_W as f32).clamp(0.02, 0.98),
                    y: ((gy as f32 + 0.5 + jy) / LW_H as f32).clamp(0.02, 0.98),
                    size: 0.75 + cell_hash(gx + 97, gy + 41) * 0.6,
                    kind,
                });
                if self.trees.len() >= MAX_TREES {
                    return;
                }
            }
        }
    }

    fn sync_cars(&mut self) {
        if self.roads.is_empty() {
            self.cars.clear();
            return;
        }
        let n_roads = self.roads.len();
        self.cars.retain_mut(|c| {
            if c.road_idx >= n_roads {
                return false;
            }
            let max_p = (self.roads[c.road_idx].points.len() - 1) as f32;
            c.progress = c.progress.clamp(0.0, max_p);
            true
        });

        let normal_count = self.cars.iter().filter(|c| c.kind != 2).count();
        let target = (n_roads * 3).min(MAX_CARS);
        let mut to_add = target.saturating_sub(normal_count);
        while to_add > 0 {
            let r_idx = (normal_count + to_add) % n_roads;
            let len = (self.roads[r_idx].points.len() - 1) as f32;
            let prog = self.next_rand() * len;
            let dir = if self.next_rand() > 0.5 { 1.0 } else { -1.0 };
            let is_truck = self.next_rand() > 0.72;
            let speed = if is_truck {
                3.4 + self.next_rand() * 1.3
            } else {
                4.8 + self.next_rand() * 2.4
            };
            let color_idx = (self.next_rand() * 5.0) as u8;
            let mut car = Car {
                road_idx: r_idx,
                progress: prog,
                dir,
                speed,
                color_idx,
                kind: u8::from(is_truck),
                stopped: false,
                stop_timer: 0.0,
                target_village_id: None,
                x: 0.5,
                y: 0.5,
                angle: 0.0,
            };
            update_car_pose(&mut car, &self.roads[r_idx]);
            self.cars.push(car);
            to_add -= 1;
        }
    }

    /// Envoie un véhicule de secours (gyrophare) depuis un village sec relié vers chaque village inondé.
    fn sync_rescue_cars(&mut self) {
        let flooded_ids: Vec<u32> = self
            .villages
            .iter()
            .filter(|v| v.flooded)
            .map(|v| v.id)
            .collect();

        // Retire les véhicules de secours dont la mission est terminée (décrue ou route disparue)
        let n_roads = self.roads.len();
        self.cars.retain(|c| {
            if c.kind != 2 {
                return true;
            }
            if c.road_idx >= n_roads {
                return false;
            }
            c.target_village_id
                .is_some_and(|vid| flooded_ids.contains(&vid))
        });

        // Déploie un secours pour chaque village inondé relié à un village sec
        for (vi, v) in self.villages.iter().enumerate() {
            if !v.flooded {
                continue;
            }
            let already_sent = self
                .cars
                .iter()
                .any(|c| c.kind == 2 && c.target_village_id == Some(v.id));
            if already_sent {
                continue;
            }
            // Cherche une route reliant ce village inondé à un village sec
            let found = self.roads.iter().enumerate().find_map(|(ri, r)| {
                if r.points.len() < 2 {
                    return None;
                }
                if r.v_a == vi && !self.villages.get(r.v_b).is_some_and(|o| o.flooded) {
                    // Départ du bout v_b -> vers v_a (dir = -1)
                    Some((ri, (r.points.len() - 1) as f32, -1.0f32))
                } else if r.v_b == vi && !self.villages.get(r.v_a).is_some_and(|o| o.flooded) {
                    // Départ du bout v_a -> vers v_b (dir = +1)
                    Some((ri, 0.0f32, 1.0f32))
                } else {
                    None
                }
            });

            if let Some((r_idx, start_prog, dir)) = found {
                let mut rescue = Car {
                    road_idx: r_idx,
                    progress: start_prog,
                    dir,
                    speed: 7.4,
                    color_idx: 0,
                    kind: 2,
                    stopped: false,
                    stop_timer: 0.0,
                    target_village_id: Some(v.id),
                    x: 0.5,
                    y: 0.5,
                    angle: 0.0,
                };
                update_car_pose(&mut rescue, &self.roads[r_idx]);
                self.cars.push(rescue);
            }
        }
    }

    fn step_cars(&mut self, dt: f32) {
        for car in &mut self.cars {
            let Some(road) = self.roads.get(car.road_idx) else {
                continue;
            };
            if road.points.len() < 2 {
                continue;
            }
            let max_p = (road.points.len() - 1) as f32;
            let idx0 = (car.progress.floor() as usize).min(road.points.len() - 2);
            let local_slope = road.points[idx0].slope;

            // Regarde 1 à 2 segments devant le véhicule pour détecter une route / un pont coupé par la crue
            let ahead_idx = (car.progress + car.dir * 1.4).round().clamp(0.0, max_p) as usize;
            let behind_idx = (car.progress - car.dir * 1.4).round().clamp(0.0, max_p) as usize;
            let blocked_ahead = road.points[ahead_idx].flooded;

            if car.kind == 2 {
                // Véhicule de secours : roule jusqu'au village inondé, s'arrête juste devant une route coupée
                // ou stationne en intervention arrivé au village
                let at_dest = (car.dir > 0.0 && car.progress >= max_p - 0.8)
                    || (car.dir < 0.0 && car.progress <= 0.8);
                if blocked_ahead || at_dest {
                    car.stopped = true;
                    update_car_pose(car, road);
                    continue;
                }
                car.stopped = false;
                let slope_factor = (1.0 / (1.0 + local_slope * 0.04)).clamp(0.50, 1.0);
                car.progress = (car.progress + car.dir * car.speed * slope_factor * dt).clamp(0.0, max_p);
                update_car_pose(car, road);
                continue;
            }

            // Trafic civil : freine devant l'eau puis fait demi-tour si la voie inverse est dégagée
            if blocked_ahead {
                car.stopped = true;
                car.stop_timer += dt;
                if car.stop_timer >= 0.65 && !road.points[behind_idx].flooded {
                    car.dir = -car.dir;
                    car.stop_timer = 0.0;
                    car.stopped = false;
                }
                update_car_pose(car, road);
                continue;
            }

            car.stopped = false;
            car.stop_timer = 0.0;

            // Ralentissement réaliste sur pentes alpines et virages serrés
            let slope_factor = (1.0 / (1.0 + local_slope * 0.055)).clamp(0.36, 1.0);
            let turn_factor = road_curvature_factor(&road.points, idx0);
            car.progress += car.dir * car.speed * slope_factor * turn_factor * dt;

            if car.progress >= max_p {
                car.progress = max_p;
                car.dir = -1.0;
            } else if car.progress <= 0.0 {
                car.progress = 0.0;
                car.dir = 1.0;
            }
            update_car_pose(car, road);
        }
    }

    fn sync_boats(&mut self) {
        self.boats.retain(|b| {
            let gx = (b.x.clamp(0.0, 0.999) * LW_W as f32) as usize;
            let gy = (b.y.clamp(0.0, 0.999) * LW_H as f32) as usize;
            self.deep_water[gy * LW_W + gx]
        });

        let mut deep_cells = Vec::new();
        for gy in 3..(LW_H - 3) {
            for gx in 3..(LW_W - 3) {
                if self.deep_water[gy * LW_W + gx] {
                    deep_cells.push((gx, gy));
                }
            }
        }
        let target = (deep_cells.len() / 55).min(MAX_BOATS);
        while self.boats.len() < target && !deep_cells.is_empty() {
            let pick = (self.next_rand() * deep_cells.len() as f32) as usize;
            let (gx, gy) = deep_cells[pick.min(deep_cells.len() - 1)];
            let angle = self.next_rand() * std::f32::consts::TAU;
            let speed = 0.025 + self.next_rand() * 0.018;
            let color_idx = (self.next_rand() * 4.0) as u8;
            self.boats.push(Boat {
                x: (gx as f32 + 0.5) / LW_W as f32,
                y: (gy as f32 + 0.5) / LW_H as f32,
                angle,
                speed,
                color_idx,
            });
        }
    }

    fn step_boats(&mut self, dt: f32) {
        let harbors: Vec<[f32; 2]> = self
            .villages
            .iter()
            .filter(|v| v.kind == 3)
            .map(|v| [v.x, v.y])
            .collect();

        for i in 0..self.boats.len() {
            let (bx, by, bang) = (self.boats[i].x, self.boats[i].y, self.boats[i].angle);
            let ahead_x = bx + bang.cos() * 0.045;
            let ahead_y = by + bang.sin() * 0.045;
            let in_bounds = (0.04..=0.96).contains(&ahead_x) && (0.04..=0.96).contains(&ahead_y);
            let ahead_ok = in_bounds && {
                let gx = (ahead_x * LW_W as f32) as usize;
                let gy = (ahead_y * LW_H as f32) as usize;
                self.deep_water[gy.min(LW_H - 1) * LW_W + gx.min(LW_W - 1)]
            };

            let mut turn = if !ahead_ok {
                1.8 * dt
            } else {
                (self.next_rand() - 0.5) * 0.7 * dt
            };
            if ahead_ok && !harbors.is_empty() {
                if let Some(h) = harbors.iter().min_by(|a, c| {
                    let da = (a[0] - bx).hypot(a[1] - by);
                    let dc = (c[0] - bx).hypot(c[1] - by);
                    da.total_cmp(&dc)
                }) {
                    let dist = (h[0] - bx).hypot(h[1] - by);
                    if dist > 0.12 && dist < 0.55 {
                        let desired = (h[1] - by).atan2(h[0] - bx);
                        let mut diff = desired - bang;
                        while diff > std::f32::consts::PI {
                            diff -= std::f32::consts::TAU;
                        }
                        while diff < -std::f32::consts::PI {
                            diff += std::f32::consts::TAU;
                        }
                        turn += diff.clamp(-0.9, 0.9) * 0.55 * dt;
                    }
                }
            }

            let b_mut = &mut self.boats[i];
            b_mut.angle += turn;
            let nx = (b_mut.x + b_mut.angle.cos() * b_mut.speed * dt).clamp(0.03, 0.97);
            let ny = (b_mut.y + b_mut.angle.sin() * b_mut.speed * dt).clamp(0.03, 0.97);
            let gx = (nx * LW_W as f32) as usize;
            let gy = (ny * LW_H as f32) as usize;
            if self.deep_water[gy.min(LW_H - 1) * LW_W + gx.min(LW_W - 1)] {
                b_mut.x = nx;
                b_mut.y = ny;
            } else {
                b_mut.angle += 1.4;
            }
        }
    }

    fn step_birds(&mut self, dt: f32) {
        for b in &mut self.birds {
            b.phase = (b.phase + b.speed * dt) % std::f32::consts::TAU;
            b.x = (b.cx + b.radius * b.phase.cos()).clamp(0.04, 0.96);
            b.y = (b.cy + b.radius * 0.75 * b.phase.sin()).clamp(0.04, 0.96);
            let dx = -b.radius * b.phase.sin();
            let dy = b.radius * 0.75 * b.phase.cos();
            b.angle = dy.atan2(dx);
        }
    }

    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(8192);
        out.push_str("{\"villages\":[");
        for (i, v) in self.villages.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "[{:.3},{:.3},{},{},{},{:.2},{},{},{:.2}]",
                v.x,
                v.y,
                v.size,
                v.seed % 1000,
                v.kind,
                v.dock_angle,
                usize::from(v.flooded),
                v.tier,
                v.road_angle
            ));
        }
        out.push_str("],\"fields\":[");
        for (i, f) in self.fields.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{:.3},{:.3},{:.2},{}]", f.x, f.y, f.angle, f.kind));
        }
        out.push_str("],\"herds\":[");
        for (i, h) in self.herds.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{:.3},{:.3},{},{}]", h.x, h.y, h.kind, h.seed));
        }
        out.push_str("],\"foam\":[");
        for (i, fm) in self.coast_foam.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{:.3},{:.3},{:.2}]", fm[0], fm[1], fm[2]));
        }
        out.push_str("],\"windmills\":[");
        for (i, w) in self.windmills.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{:.3},{:.3}]", w[0], w[1]));
        }
        out.push_str("],\"roads\":[");
        let mut road_seg_count = 0usize;
        for r in &self.roads {
            let mut i = 0usize;
            while i < r.points.len() {
                while i < r.points.len() && !r.points[i].draw {
                    i += 1;
                }
                let start = i;
                while i < r.points.len() && r.points[i].draw {
                    i += 1;
                }
                if i - start >= 2 {
                    if road_seg_count > 0 {
                        out.push(',');
                    }
                    road_seg_count += 1;
                    out.push('[');
                    for (pi, p) in r.points[start..i].iter().enumerate() {
                        if pi > 0 {
                            out.push(',');
                        }
                        out.push_str(&format!(
                            "[{:.3},{:.3},{},{},{}]",
                            p.x,
                            p.y,
                            usize::from(p.is_bridge),
                            usize::from(p.flooded),
                            p.is_pass
                        ));
                    }
                    out.push(']');
                }
            }
        }
        out.push_str("],\"rail\":");
        if let Some(ref rail) = self.railway {
            out.push('[');
            for (pi, p) in rail.points.iter().enumerate() {
                if pi > 0 {
                    out.push(',');
                }
                out.push_str(&format!(
                    "[{:.3},{:.3},{}]",
                    p.x,
                    p.y,
                    usize::from(p.is_bridge)
                ));
            }
            out.push(']');
        } else {
            out.push_str("null");
        }
        out.push_str(",\"train\":");
        if let Some(ref tr) = self.train {
            out.push_str("{\"moving\":");
            out.push_str(if tr.moving { "1" } else { "0" });
            out.push_str(",\"cars\":[");
            for (ci, c) in tr.cars.iter().enumerate() {
                if ci > 0 {
                    out.push(',');
                }
                out.push_str(&format!("[{:.3},{:.3},{:.2}]", c.x, c.y, c.angle));
            }
            out.push_str("]}");
        } else {
            out.push_str("null");
        }
        out.push_str(",\"ferries\":[");
        for (fi, f) in self.ferries.iter().enumerate() {
            if fi > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"x\":{:.3},\"y\":{:.3},\"a\":{:.2},\"m\":{},\"p\":[",
                f.x,
                f.y,
                f.angle,
                usize::from(f.moving)
            ));
            for (pi, pt) in f.path.iter().enumerate() {
                if pi > 0 {
                    out.push(',');
                }
                out.push_str(&format!("[{:.3},{:.3}]", pt[0], pt[1]));
            }
            out.push_str("]}");
        }
        out.push_str("],\"trees\":[");
        for (i, t) in self.trees.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{:.3},{:.3},{:.2},{}]", t.x, t.y, t.size, t.kind));
        }
        out.push_str("],\"cars\":[");
        for (i, c) in self.cars.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "[{:.3},{:.3},{:.2},{},{},{}]",
                c.x,
                c.y,
                c.angle,
                c.color_idx,
                c.kind,
                usize::from(c.stopped)
            ));
        }
        out.push_str("],\"boats\":[");
        for (i, b) in self.boats.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "[{:.3},{:.3},{:.2},{}]",
                b.x, b.y, b.angle, b.color_idx
            ));
        }
        out.push_str("],\"birds\":[");
        for (i, b) in self.birds.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{:.3},{:.3},{:.2}]", b.x, b.y, b.angle));
        }
        out.push_str("]}");
        out
    }
}

fn growth_to_tier(g: f32) -> u8 {
    if g >= 0.72 {
        2
    } else if g >= 0.36 {
        1
    } else {
        0
    }
}

fn growth_to_size(g: f32) -> u8 {
    let tier = growth_to_tier(g);
    match tier {
        0 => (2 + (g * 4.0).round() as u8).clamp(2, 3),
        1 => (5 + ((g - 0.36) * 6.0).round() as u8).clamp(5, 7),
        _ => (11 + ((g - 0.72) * 11.0).round() as u8).clamp(11, 14),
    }
}

fn uf_find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn max_consecutive_wet(wet: &[bool], path: &[(usize, usize)]) -> usize {
    let mut cur = 0usize;
    let mut best = 0usize;
    for &(px, py) in path {
        if wet[py * LW_W + px] {
            cur += 1;
            best = best.max(cur);
        } else {
            cur = 0;
        }
    }
    best
}

fn reconstruct_path(start: (usize, usize), g_idx: usize, s_idx: usize, came_from: &[u16]) -> Vec<(usize, usize)> {
    let n = came_from.len();
    let mut rev = Vec::new();
    let mut c = g_idx;
    while c != s_idx && c < n {
        rev.push((c % LW_W, c / LW_W));
        let p = came_from[c] as usize;
        if p == u16::MAX as usize {
            break;
        }
        c = p;
    }
    rev.push(start);
    rev.reverse();
    rev
}

/// Lissage de courbe Chaikin (conserve les points dans les lacets de col et aux jonctions en T).
fn smooth_road_chaikin(pts: &[RoadPoint], decimate: bool) -> Vec<RoadPoint> {
    if pts.len() < 4 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len() * 2);
    out.push(pts[0].clone());
    for w in pts.windows(2) {
        let a = &w[0];
        let b = &w[1];
        out.push(RoadPoint {
            x: a.x * 0.75 + b.x * 0.25,
            y: a.y * 0.75 + b.y * 0.25,
            is_bridge: a.is_bridge,
            slope: a.slope * 0.75 + b.slope * 0.25,
            flooded: a.flooded,
            is_pass: a.is_pass,
            draw: a.draw,
        });
        out.push(RoadPoint {
            x: a.x * 0.25 + b.x * 0.75,
            y: a.y * 0.25 + b.y * 0.75,
            is_bridge: b.is_bridge,
            slope: a.slope * 0.25 + b.slope * 0.75,
            flooded: b.flooded,
            is_pass: if b.is_pass == 2 { 1 } else { b.is_pass },
            draw: b.draw,
        });
    }
    out.push(pts[pts.len() - 1].clone());
    if !decimate {
        return out;
    }
    let mut decimated = Vec::with_capacity(out.len() / 2 + 2);
    decimated.push(out[0].clone());
    for i in 1..(out.len() - 1) {
        let pt = &out[i];
        let is_junction = out[i - 1].draw != pt.draw || out[i + 1].draw != pt.draw;
        if i % 2 == 1 || pt.is_pass > 0 || is_junction {
            decimated.push(pt.clone());
        }
    }
    decimated.push(out[out.len() - 1].clone());
    decimated
}

fn smooth_xy_chaikin(pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
    if pts.len() < 4 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len() * 2);
    out.push(pts[0]);
    for w in pts.windows(2) {
        out.push([w[0][0] * 0.75 + w[1][0] * 0.25, w[0][1] * 0.75 + w[1][1] * 0.25]);
        out.push([w[0][0] * 0.25 + w[1][0] * 0.75, w[0][1] * 0.25 + w[1][1] * 0.75]);
    }
    out.push(pts[pts.len() - 1]);
    let mut dec = Vec::with_capacity(out.len() / 2 + 2);
    dec.push(out[0]);
    for i in (1..(out.len() - 1)).step_by(2) {
        dec.push(out[i]);
    }
    dec.push(out[out.len() - 1]);
    dec
}

fn polyline_length(pts: &[RoadPoint]) -> f32 {
    pts.windows(2)
        .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
        .sum()
}

fn sample_polyline_at(pts: &[RoadPoint], dist: f32) -> TrainCarPose {
    if pts.len() < 2 {
        let p = pts.first().map(|p| (p.x, p.y)).unwrap_or((0.5, 0.5));
        return TrainCarPose {
            x: p.0,
            y: p.1,
            angle: 0.0,
        };
    }
    let mut acc = 0.0f32;
    for w in pts.windows(2) {
        let dx = w[1].x - w[0].x;
        let dy = w[1].y - w[0].y;
        let seg = dx.hypot(dy).max(1e-5);
        if acc + seg >= dist {
            let t = ((dist - acc) / seg).clamp(0.0, 1.0);
            return TrainCarPose {
                x: w[0].x + dx * t,
                y: w[0].y + dy * t,
                angle: dy.atan2(dx),
            };
        }
        acc += seg;
    }
    let a = &pts[pts.len() - 2];
    let b = &pts[pts.len() - 1];
    TrainCarPose {
        x: b.x,
        y: b.y,
        angle: (b.y - a.y).atan2(b.x - a.x),
    }
}

fn update_train_cars(train: &mut Train, pts: &[RoadPoint]) {
    let total_len = polyline_length(pts);
    let spacing = 0.022f32;
    train.cars.clear();
    for i in 0..4 {
        let d = (train.progress - train.dir * (i as f32 * spacing)).clamp(0.0, total_len);
        let mut pose = sample_polyline_at(pts, d);
        if train.dir < 0.0 {
            pose.angle += std::f32::consts::PI;
        }
        train.cars.push(pose);
    }
}

fn update_ferry_pose(ferry: &mut Ferry) {
    let n = ferry.path.len();
    if n < 2 {
        return;
    }
    let idx0 = (ferry.progress.floor() as usize).min(n - 2);
    let t = (ferry.progress - idx0 as f32).clamp(0.0, 1.0);
    let p0 = ferry.path[idx0];
    let p1 = ferry.path[idx0 + 1];
    let dx = (p1[0] - p0[0]) * ferry.dir;
    let dy = (p1[1] - p0[1]) * ferry.dir;
    ferry.angle = dy.atan2(dx);
    ferry.x = p0[0] + (p1[0] - p0[0]) * t;
    ferry.y = p0[1] + (p1[1] - p0[1]) * t;
}

fn road_curvature_factor(pts: &[RoadPoint], idx0: usize) -> f32 {
    if idx0 == 0 || idx0 + 2 >= pts.len() {
        return 1.0;
    }
    let ax = pts[idx0].x - pts[idx0 - 1].x;
    let ay = pts[idx0].y - pts[idx0 - 1].y;
    let bx = pts[idx0 + 1].x - pts[idx0].x;
    let by = pts[idx0 + 1].y - pts[idx0].y;
    let al = ax.hypot(ay).max(1e-5);
    let bl = bx.hypot(by).max(1e-5);
    let dot = ((ax * bx + ay * by) / (al * bl)).clamp(-1.0, 1.0);
    // Ralentit dans les virages serrés (lacets)
    (0.55 + dot.max(0.0) * 0.45).clamp(0.55, 1.0)
}

fn update_car_pose(car: &mut Car, road: &Road) {
    let n = road.points.len();
    let idx0 = (car.progress.floor() as usize).min(n - 2);
    let t = (car.progress - idx0 as f32).clamp(0.0, 1.0);
    let p0 = &road.points[idx0];
    let p1 = &road.points[idx0 + 1];

    let dx = (p1.x - p0.x) * car.dir;
    let dy = (p1.y - p0.y) * car.dir;
    let len = (dx * dx + dy * dy).sqrt().max(1e-5);
    car.angle = dy.atan2(dx);

    // Décalage voie de droite
    let rx = -dy / len * 0.0046;
    let ry = dx / len * 0.0046;
    car.x = p0.x + (p1.x - p0.x) * t + rx;
    car.y = p0.y + (p1.y - p0.y) * t + ry;
}

#[derive(Copy, Clone, PartialEq)]
struct AStarNode {
    f: f32,
    idx: usize,
}

impl Eq for AStarNode {}

impl Ord for AStarNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.total_cmp(&self.f)
    }
}

impl PartialOrd for AStarNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn octile_dist(x0: usize, y0: usize, x1: usize, y1: usize) -> f32 {
    let dx = (x0 as f32 - x1 as f32).abs();
    let dy = (y0 as f32 - y1 as f32).abs();
    let (lo, hi) = if dx < dy { (dx, dy) } else { (dy, dx) };
    lo * 1.414 + (hi - lo)
}

fn cell_hash(gx: usize, gy: usize) -> f32 {
    let mut h = (gx as u32).wrapping_mul(374761393) ^ (gy as u32).wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawns_villages_roads_bridges_train_herds_foam_trees_cars_and_boats() {
        let mut elev = vec![24.0f32; LW_W * LW_H];
        for y in 0..LW_H {
            for x in 0..LW_W {
                let idx = y * LW_W + x;
                if y >= 34 {
                    elev[idx] = -40.0; // mer profonde (bateaux + écume)
                } else if (29..=31).contains(&x) {
                    elev[idx] = -10.0; // rivière étroite (3 cellules <= MAX_BRIDGE_CELLS → pont & viaduc)
                } else if y < 12 {
                    elev[idx] = 82.0; // crêtes / collines boisées (forêts + éoliennes)
                }
            }
        }
        let tv = TerrainView {
            width: LW_W,
            height: LW_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: LW_W,
            roi_h: LW_H,
            elev_mm: &elev,
        };
        let water = WaterSim::new();
        let mut world = LivingWorldSim::new();
        world.step(0.033, &tv, &water, &[]);

        assert!(world.villages.len() >= 2, "villages={}", world.villages.len());
        assert!(!world.roads.is_empty(), "des routes doivent relier les villages");
        assert!(world.railway.is_some(), "une voie ferrée de vallée doit relier 2 villes");
        assert!(
            world.train.as_ref().is_some_and(|t| t.cars.len() == 4),
            "un train articulé (loco + 3 wagons) doit circuler"
        );
        assert!(!world.fields.is_empty(), "des champs doivent entourer les villages de plaine");
        assert!(!world.herds.is_empty(), "des troupeaux doivent paître dans les prairies");
        assert!(!world.coast_foam.is_empty(), "de l'écume côtière doit border le rivage");
        assert!(!world.trees.is_empty(), "des forêts doivent pousser");
        assert!(!world.cars.is_empty(), "du trafic doit circuler sur les routes");
        assert!(!world.boats.is_empty(), "des bateaux doivent naviguer en mer");
        assert!(!world.birds.is_empty(), "des oiseaux doivent planer");

        let has_bridge = world
            .roads
            .iter()
            .any(|r| r.points.iter().any(|p| p.is_bridge));
        assert!(has_bridge, "un pont doit traverser la rivière étroite");

        // Vérifie la croissance dynamique et la hiérarchie claire (Hameau vs Bourg vs Grande Ville)
        let initial_growth: f32 = world.villages.iter().map(|v| v.growth).sum();
        for _ in 0..220 {
            world.step(0.05, &tv, &water, &[]);
        }
        let later_growth: f32 = world.villages.iter().map(|v| v.growth).sum();
        assert!(
            later_growth > initial_growth + 0.25,
            "les villages connectés doivent croître dynamiquement ({initial_growth:.2} -> {later_growth:.2})"
        );
        assert!(
            world.villages.iter().any(|v| v.tier == 2),
            "au moins une Grande Ville (tier=2) doit émerger"
        );
        assert!(
            world.villages.iter().any(|v| v.tier == 0),
            "les villages périphériques doivent rester de petits Hameaux (tier=0) pour un vrai contraste"
        );

        // Pose un cube Village (ID 0) et un cube Port/Phare (ID 6)
        let markers = [
            TrackedMarker {
                id: 0,
                role: MarkerRole::Village,
                nx: 0.25,
                ny: 0.45,
                angle_rad: 0.0,
                size_norm: 0.06,
                is_virtual: false,
            },
            TrackedMarker {
                id: 6,
                role: MarkerRole::Harbor,
                nx: 0.72,
                ny: 0.68,
                angle_rad: 1.25,
                size_norm: 0.06,
                is_virtual: false,
            },
        ];
        world.step(0.033, &tv, &water, &markers);
        assert!(
            world.villages.iter().any(|v| v.pinned_marker_id == Some(0) && (v.x - 0.25).abs() < 0.02),
            "Le village ArUco #0 doit être ancré à sa position"
        );
        assert!(
            world.villages.iter().any(|v| v.pinned_marker_id == Some(6) && v.kind == 3),
            "Le port/phare ArUco #6 doit être ancré avec kind=3"
        );
    }

    #[test]
    fn ferries_connect_islands_separated_by_wide_sea() {
        // Deux îles séparées par un large détroit maritime (14 cellules d'eau > MAX_BRIDGE_CELLS)
        let mut elev = vec![-30.0f32; LW_W * LW_H];
        for y in 12..34 {
            for x in 6..21 {
                elev[y * LW_W + x] = 24.0;
            }
            for x in 38..54 {
                elev[y * LW_W + x] = 24.0;
            }
        }
        let tv = TerrainView {
            width: LW_W,
            height: LW_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: LW_W,
            roi_h: LW_H,
            elev_mm: &elev,
        };
        let water = WaterSim::new();
        let mut world = LivingWorldSim::new();
        let markers = [
            TrackedMarker {
                id: 6,
                role: MarkerRole::Harbor,
                nx: 0.32,
                ny: 0.50,
                angle_rad: 0.0,
                size_norm: 0.06,
                is_virtual: true,
            },
            TrackedMarker {
                id: 7,
                role: MarkerRole::Harbor,
                nx: 0.66,
                ny: 0.50,
                angle_rad: std::f32::consts::PI,
                size_norm: 0.06,
                is_virtual: true,
            },
        ];
        world.step(0.033, &tv, &water, &markers);
        assert!(
            !world.ferries.is_empty(),
            "Un ferry maritime doit relier les deux ports séparés par un large bras de mer"
        );
        let x0 = world.ferries[0].x;
        for _ in 0..30 {
            world.step(0.05, &tv, &water, &markers);
        }
        assert!(
            (world.ferries[0].x - x0).abs() > 0.02,
            "Le ferry doit naviguer entre les deux ports"
        );
    }

    #[test]
    fn alpine_village_connects_and_rescue_dispatches_on_flood() {
        let mut elev = vec![24.0f32; LW_W * LW_H];
        for y in 0..LW_H {
            for x in 0..LW_W {
                let dx = x as f32 - 30.0;
                let dy = y as f32 - 22.0;
                let peak = 135.0 * (-((dx * dx + dy * dy) / 70.0)).exp();
                elev[y * LW_W + x] = 22.0 + peak;
            }
        }
        let tv = TerrainView {
            width: LW_W,
            height: LW_H,
            roi_x: 0,
            roi_y: 0,
            roi_w: LW_W,
            roi_h: LW_H,
            elev_mm: &elev,
        };
        let mut water = WaterSim::new();
        water.enabled = true;
        let mut world = LivingWorldSim::new();
        let markers = [TrackedMarker {
            id: 1,
            role: MarkerRole::Village,
            nx: 0.50,
            ny: 0.49,
            angle_rad: 0.0,
            size_norm: 0.06,
            is_virtual: true,
        }];
        world.step(0.033, &tv, &water, &markers);

        // Vérifie qu'une route en col de montagne (lacets + sommet) atteint bien le village alpin (~155 mm)
        let alpine_road = world.roads.iter().find(|r| {
            let p0 = &r.points[0];
            let p1 = &r.points[r.points.len() - 1];
            (p0.x - 0.50).hypot(p0.y - 0.49) < 0.05 || (p1.x - 0.50).hypot(p1.y - 0.49) < 0.05
        });
        let alpine_road = alpine_road.expect("Le village en altitude (155 mm) doit être relié par une route");
        assert!(
            alpine_road.points.iter().any(|p| p.is_pass > 0),
            "La route de montagne raide doit passer en col avec lacets (is_pass > 0)"
        );

        // Simule une forte pluie sur un village de plaine relié par route
        let plain_v = world
            .villages
            .iter()
            .find(|v| v.pinned_marker_id.is_none() && v.road_links >= 1)
            .expect("village de plaine relié")
            .clone();
        water.add_rain_at(plain_v.x, plain_v.y, 0.07, 25.0);
        for _ in 0..25 {
            world.step(0.033, &tv, &water, &markers);
        }
        let after = world
            .villages
            .iter()
            .find(|v| v.id == plain_v.id)
            .expect("Le village inondé doit rester en place sans déménager");
        assert!(after.flooded, "Le village sous la pluie forte doit être marqué flooded=true");

        // Vérifie qu'un véhicule de secours (kind == 2) est déployé vers le village inondé
        let rescue_sent = world
            .cars
            .iter()
            .any(|c| c.kind == 2 && c.target_village_id == Some(plain_v.id));
        assert!(
            rescue_sent,
            "Un véhicule de secours doit être envoyé vers le village inondé"
        );
    }
}
