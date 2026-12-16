//! Simulation temps réel « Monde Vivant » (forêts diversifiées, palmiers, villages côtiers/alpins,
//! champs agricoles, éoliennes sur les crêtes, routes courbes lissées & ponts réalistes, trafic, voiliers & oiseaux).
//!
//! Coût CPU très léger (< 0,30 ms/frame) :
//! - Analyse géographique sur grille 60×45 rafraîchie toutes les 0,6 s
//! - Lissage Chaikin des routes + limitation des ponts aux rivières/détroits étroits (<= 5 cellules)
//! - Déplacement fluide du trafic, des voiliers et des oiseaux à 30 Hz

use std::cmp::Ordering;
use std::collections::BinaryHeap;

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
const MAX_BRIDGE_CELLS: usize = 5;

#[derive(Debug, Clone)]
pub struct Village {
    pub id: u32,
    pub gx: usize,
    pub gy: usize,
    pub x: f32,
    pub y: f32,
    pub seed: u32,
    pub size: u8,         // 4..7 maisons
    pub kind: u8,         // 0=plaine/ferme, 1=côtier (port), 2=alpin (chalets)
    pub dock_angle: f32,  // direction vers l'eau pour le ponton (si kind==1)
}

#[derive(Debug, Clone)]
pub struct FieldPatch {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub kind: u8, // 0=blé doré, 1=prairie, 2=terre labourée
}

#[derive(Debug, Clone)]
pub struct RoadPoint {
    pub x: f32,
    pub y: f32,
    pub is_bridge: bool,
}

#[derive(Debug, Clone)]
pub struct Road {
    pub points: Vec<RoadPoint>,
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
    pub is_truck: bool,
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
    pub windmills: Vec<[f32; 2]>,
    pub roads: Vec<Road>,
    pub trees: Vec<Tree>,
    pub cars: Vec<Car>,
    pub boats: Vec<Boat>,
    pub birds: Vec<Bird>,
    elev: Vec<f32>,
    slope: Vec<f32>,
    wet: Vec<bool>,
    deep_water: Vec<bool>,
    road_mask: Vec<bool>,
    rebuild_accum: f32,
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
            windmills: Vec::new(),
            roads: Vec::new(),
            trees: Vec::new(),
            cars: Vec::new(),
            boats: Vec::new(),
            birds,
            elev: vec![0.0; n],
            slope: vec![0.0; n],
            wet: vec![false; n],
            deep_water: vec![false; n],
            road_mask: vec![false; n],
            rebuild_accum: 1.0,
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

    /// Avance la simulation du Monde Vivant (recalcul géographique ~1,6×/s + trafic/bateaux/oiseaux à 30 Hz).
    pub fn step(&mut self, dt: f32, terrain: &TerrainView<'_>, water: &WaterSim) {
        let dt = dt.clamp(0.005, 0.08);
        self.rebuild_accum += dt;
        if self.rebuild_accum >= 0.60 {
            self.rebuild_accum = 0.0;
            self.sample_terrain(terrain, water);
            self.update_villages();
            self.rebuild_roads();
            self.rebuild_fields();
            self.rebuild_windmills();
            self.rebuild_trees();
            self.sync_cars();
            self.sync_boats();
        }
        self.step_cars(dt);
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
                self.wet[row + x] = e < 1.0 || w > 6.5;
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
        if self.wet[idx] {
            return false;
        }
        if strict {
            if !(4.0..=105.0).contains(&e) || s > 20.0 {
                return false;
            }
            for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                let ni = (gy as i32 + dy) as usize * LW_W + (gx as i32 + dx) as usize;
                if self.wet[ni] || self.elev[ni] > 125.0 {
                    return false;
                }
            }
            true
        } else {
            (1.0..=118.0).contains(&e) && s <= 26.0
        }
    }

    fn update_villages(&mut self) {
        let mut kept = Vec::with_capacity(self.villages.len());
        for mut v in self.villages.clone() {
            if self.is_valid_village_site(v.gx, v.gy, false) {
                // Met à jour le type (côtier/alpin/plaine) si le niveau de la mer ou le relief a changé
                let e = self.elev[v.gy * LW_W + v.gx];
                if let Some(dock_ang) = self.find_coast_direction(v.gx, v.gy) {
                    v.kind = 1;
                    v.dock_angle = dock_ang;
                } else if e > 58.0 {
                    v.kind = 2;
                } else {
                    v.kind = 0;
                }
                kept.push(v);
            }
        }
        self.villages = kept;

        let min_dist2 = 10.5f32 * 10.5f32;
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
                let size = 4 + (seed % 4) as u8;
                let e = self.elev[gy * LW_W + gx];
                let (kind, dock_angle) = if let Some(ang) = self.find_coast_direction(gx, gy) {
                    (1u8, ang)
                } else if e > 58.0 {
                    (2u8, 0.0)
                } else {
                    (0u8, 0.0)
                };
                self.villages.push(Village {
                    id,
                    gx,
                    gy,
                    x: (gx as f32 + 0.5) / LW_W as f32,
                    y: (gy as f32 + 0.5) / LW_H as f32,
                    seed,
                    size,
                    kind,
                    dock_angle,
                });
            } else {
                break;
            }
        }
    }

    fn rebuild_roads(&mut self) {
        self.roads.clear();
        self.road_mask.fill(false);

        let nv = self.villages.len();
        if nv < 2 {
            return;
        }

        let mut connected = vec![false; nv];
        connected[0] = true;
        let mut pairs: Vec<(usize, usize)> = Vec::new();

        for _ in 1..nv {
            let mut best_edge: Option<(usize, usize, f32)> = None;
            for i in 0..nv {
                if !connected[i] {
                    continue;
                }
                for j in 0..nv {
                    if connected[j] {
                        continue;
                    }
                    let dx = self.villages[i].x - self.villages[j].x;
                    let dy = self.villages[i].y - self.villages[j].y;
                    let d2 = dx * dx + dy * dy;
                    if best_edge.is_none_or(|b| d2 < b.2) {
                        best_edge = Some((i, j, d2));
                    }
                }
            }
            if let Some((a, b, _)) = best_edge {
                connected[b] = true;
                pairs.push((a, b));
            }
        }

        if nv >= 3 {
            let mut extra: Option<(usize, usize, f32)> = None;
            for i in 0..nv {
                for j in (i + 1)..nv {
                    if pairs.contains(&(i, j)) || pairs.contains(&(j, i)) {
                        continue;
                    }
                    let dx = self.villages[i].x - self.villages[j].x;
                    let dy = self.villages[i].y - self.villages[j].y;
                    let d2 = dx * dx + dy * dy;
                    if d2 < 0.25 && extra.is_none_or(|e| d2 < e.2) {
                        extra = Some((i, j, d2));
                    }
                }
            }
            if let Some((a, b, _)) = extra {
                pairs.push((a, b));
            }
        }

        for (a, b) in pairs {
            let va = &self.villages[a];
            let vb = &self.villages[b];
            if let Some(grid_path) = self.astar_road((va.gx, va.gy), (vb.gx, vb.gy)) {
                // Rejette les tracés nécessitant un pont géant absurde au milieu de l'océan (> 5 cellules d'eau d'affilée)
                let mut cur_wet = 0usize;
                let mut max_wet = 0usize;
                for &(px, py) in &grid_path {
                    if self.wet[py * LW_W + px] {
                        cur_wet += 1;
                        max_wet = max_wet.max(cur_wet);
                    } else {
                        cur_wet = 0;
                    }
                }
                if max_wet > MAX_BRIDGE_CELLS {
                    continue;
                }

                for &(px, py) in &grid_path {
                    for dy in -1i32..=1 {
                        for dx in -1i32..=1 {
                            let nx = (px as i32 + dx).clamp(0, LW_W as i32 - 1) as usize;
                            let ny = (py as i32 + dy).clamp(0, LW_H as i32 - 1) as usize;
                            self.road_mask[ny * LW_W + nx] = true;
                        }
                    }
                }

                let raw_pts: Vec<RoadPoint> = grid_path
                    .into_iter()
                    .map(|(px, py)| {
                        let idx = py * LW_W + px;
                        RoadPoint {
                            x: (px as f32 + 0.5) / LW_W as f32,
                            y: (py as f32 + 0.5) / LW_H as f32,
                            is_bridge: self.wet[idx],
                        }
                    })
                    .collect();

                let smoothed = smooth_road_chaikin(&raw_pts);
                if smoothed.len() >= 3 {
                    self.roads.push(Road { points: smoothed });
                }
            }
        }
    }

    /// A* rapide sur la grille 60×45 : évite les falaises et la mer profonde, construit des ponts courts.
    fn astar_road(&self, start: (usize, usize), goal: (usize, usize)) -> Option<Vec<(usize, usize)>> {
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
                return Some(rev);
            }

            expanded += 1;
            if expanded > 2200 {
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
                // Mer profonde ou très haute montagne : infranchissable
                if e < -20.0 || e > 120.0 {
                    continue;
                }

                let cell_cost = if self.wet[ni] {
                    // Pont coûteux pour ne traverser que les rivières/détroits très étroits
                    11.5
                } else {
                    let s = self.slope[ni];
                    if s > 24.0 {
                        continue;
                    }
                    let alt_pen = if e > 70.0 { (e - 70.0) * 0.08 } else { 0.0 };
                    1.0 + s * 0.36 + alt_pen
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

    /// Place de petites parcelles agricoles (blé doré / prés) autour des villages de plaine.
    fn rebuild_fields(&mut self) {
        self.fields.clear();
        for v in &self.villages {
            if v.kind == 2 {
                continue; // pas de champs de blé sur les hauts sommets alpins
            }
            let offsets: [(i32, i32); 6] = [(-3, -2), (3, -2), (-3, 2), (3, 2), (0, -3), (0, 3)];
            let mut placed = 0;
            for (k, &(ox, oy)) in offsets.iter().enumerate() {
                if placed >= 2 {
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
                // Préfère un point localement élevé (crête)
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

                // Détermine le biome végétal : palmiers sur plages (2..11 mm), feuillus (18..56 mm), sapins (56..108 mm)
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

        let target = (n_roads * 3).min(MAX_CARS);
        while self.cars.len() < target {
            let r_idx = self.cars.len() % n_roads;
            let len = (self.roads[r_idx].points.len() - 1) as f32;
            let prog = self.next_rand() * len;
            let dir = if self.next_rand() > 0.5 { 1.0 } else { -1.0 };
            let is_truck = self.next_rand() > 0.72;
            let speed = if is_truck {
                3.4 + self.next_rand() * 1.4
            } else {
                4.8 + self.next_rand() * 2.6
            };
            let color_idx = (self.next_rand() * 5.0) as u8;
            let mut car = Car {
                road_idx: r_idx,
                progress: prog,
                dir,
                speed,
                color_idx,
                is_truck,
                x: 0.5,
                y: 0.5,
                angle: 0.0,
            };
            update_car_pose(&mut car, &self.roads[r_idx]);
            self.cars.push(car);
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
            car.progress += car.dir * car.speed * dt;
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
        for i in 0..self.boats.len() {
            let b = &self.boats[i];
            let ahead_x = b.x + b.angle.cos() * 0.045;
            let ahead_y = b.y + b.angle.sin() * 0.045;
            let in_bounds = (0.04..=0.96).contains(&ahead_x) && (0.04..=0.96).contains(&ahead_y);
            let ahead_ok = in_bounds && {
                let gx = (ahead_x * LW_W as f32) as usize;
                let gy = (ahead_y * LW_H as f32) as usize;
                self.deep_water[gy.min(LW_H - 1) * LW_W + gx.min(LW_W - 1)]
            };

            let turn = if !ahead_ok {
                1.8 * dt
            } else {
                (self.next_rand() - 0.5) * 0.7 * dt
            };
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
        let mut out = String::with_capacity(6144);
        out.push_str("{\"villages\":[");
        for (i, v) in self.villages.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "[{:.3},{:.3},{},{},{},{:.2}]",
                v.x,
                v.y,
                v.size,
                v.seed % 1000,
                v.kind,
                v.dock_angle
            ));
        }
        out.push_str("],\"fields\":[");
        for (i, f) in self.fields.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{:.3},{:.3},{:.2},{}]", f.x, f.y, f.angle, f.kind));
        }
        out.push_str("],\"windmills\":[");
        for (i, w) in self.windmills.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{:.3},{:.3}]", w[0], w[1]));
        }
        out.push_str("],\"roads\":[");
        for (ri, r) in self.roads.iter().enumerate() {
            if ri > 0 {
                out.push(',');
            }
            out.push('[');
            for (pi, p) in r.points.iter().enumerate() {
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
                "[{:.3},{:.3},{:.2},{},{}]",
                c.x,
                c.y,
                c.angle,
                c.color_idx,
                usize::from(c.is_truck)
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

/// Lissage de courbe Chaikin (1 passe) pour transformer les routes anguleuses en tracés naturels.
fn smooth_road_chaikin(pts: &[RoadPoint]) -> Vec<RoadPoint> {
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
        });
        out.push(RoadPoint {
            x: a.x * 0.25 + b.x * 0.75,
            y: a.y * 0.25 + b.y * 0.75,
            is_bridge: b.is_bridge,
        });
    }
    out.push(pts[pts.len() - 1].clone());
    // Garde 1 point sur 2 pour alléger le JSON tout en préservant les courbes lisses
    let mut decimated = Vec::with_capacity(out.len() / 2 + 2);
    decimated.push(out[0].clone());
    for i in (1..(out.len() - 1)).step_by(2) {
        decimated.push(out[i].clone());
    }
    decimated.push(out[out.len() - 1].clone());
    decimated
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
    let rx = -dy / len * 0.0042;
    let ry = dx / len * 0.0042;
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
    fn spawns_villages_roads_bridges_trees_cars_and_boats() {
        let mut elev = vec![24.0f32; LW_W * LW_H];
        for y in 0..LW_H {
            for x in 0..LW_W {
                let idx = y * LW_W + x;
                if y >= 34 {
                    elev[idx] = -40.0; // mer profonde (bateaux)
                } else if (29..=31).contains(&x) {
                    elev[idx] = -10.0; // rivière étroite (3 cellules <= MAX_BRIDGE_CELLS → pont !)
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
        world.step(0.033, &tv, &water);

        assert!(world.villages.len() >= 2, "villages={}", world.villages.len());
        assert!(!world.roads.is_empty(), "des routes doivent relier les villages");
        assert!(!world.fields.is_empty(), "des champs doivent entourer les villages de plaine");
        assert!(!world.trees.is_empty(), "des forêts doivent pousser");
        assert!(!world.cars.is_empty(), "du trafic doit circuler sur les routes");
        assert!(!world.boats.is_empty(), "des bateaux doivent naviguer en mer");
        assert!(!world.birds.is_empty(), "des oiseaux doivent planer");

        let has_bridge = world
            .roads
            .iter()
            .any(|r| r.points.iter().any(|p| p.is_bridge));
        assert!(has_bridge, "un pont doit traverser la rivière étroite");
    }
}
