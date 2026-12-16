//! Module des jeux, thèmes vivants et addons pédagogiques de Magic Sand v2.
//!
//! - Jeu 1 : *Les Animaux et leurs Mamans* (`BoidMode::Mothers`)
//! - Jeu 2 : *Les Animaux du bac — 2 Joueurs* (`BoidMode::TwoPlayers`)
//! - Jeu 3 : *Façonne une Île* (`IslandGame`, 9 îles officielles + rotation & échelle auto)
//! - Thème : *Monde Vivant* (`LivingWorldSim` : forêts, villages, routes/ponts, voitures & bateaux)
//! - Addon : *Pluie & Rivières* (`WaterSim` : Shallow-Water léger, écume, sources, nuage sous la main)

pub mod boids;
pub mod island;
pub mod islands_data;
pub mod living_world;
pub mod water;

use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub use boids::{BoidGame, BoidMode, TerrainView};
pub use island::{IslandGame, IslandPhase, IslandRotationMode};
pub use islands_data::ISLANDS;
pub use living_world::LivingWorldSim;
pub use water::{WaterSim, WATER_H, WATER_W};

/// Jeu actuellement actif sur le bac à sable.
pub enum ActiveGame {
    None,
    Boids(BoidGame),
    Island(IslandGame),
}

/// Coordinateur central des 3 jeux + Monde Vivant + addon Pluie/Eau + persistance des records d'îles.
pub struct GameEngine {
    pub active: ActiveGame,
    pub water: WaterSim,
    pub living_world: LivingWorldSim,
    pub living_world_active: bool,
    /// Ligne de coupe topographique 2D `[ax, ay, bx, by]` normalisée ROI (optionnellement projetée sur le bac).
    pub profile_line: Option<[f32; 4]>,
    pub island_high_scores: HashMap<String, f32>,
    seed_counter: u32,
}

impl Default for GameEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl GameEngine {
    pub fn new() -> Self {
        Self {
            active: ActiveGame::None,
            water: WaterSim::new(),
            living_world: LivingWorldSim::new(),
            living_world_active: false,
            profile_line: None,
            island_high_scores: HashMap::new(),
            seed_counter: 1337,
        }
    }

    fn next_seed(&mut self) -> u32 {
        self.seed_counter = self.seed_counter.wrapping_mul(1664525).wrapping_add(1013904223);
        self.seed_counter.max(1)
    }

    pub fn load_scores(&mut self, path: &Path) {
        if let Ok(content) = fs::read_to_string(path) {
            for line in content.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    if let Ok(score) = v.trim().parse::<f32>() {
                        self.island_high_scores.insert(k.trim().to_string(), score);
                    }
                }
            }
        }
    }

    pub fn save_scores(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut txt = String::new();
        for (k, v) in &self.island_high_scores {
            txt.push_str(&format!("{k}={v:.1}\n"));
        }
        let _ = fs::write(path, txt);
    }

    pub fn stop_game(&mut self) {
        if let ActiveGame::Island(ref ig) = self.active {
            self.island_high_scores = ig.high_scores.clone();
        }
        self.active = ActiveGame::None;
    }

    pub fn start_mothers(&mut self, terrain: &TerrainView<'_>) {
        self.stop_game();
        let seed = self.next_seed();
        self.active = ActiveGame::Boids(BoidGame::start_mothers(terrain, seed));
    }

    pub fn start_sandimals_2p(&mut self, terrain: &TerrainView<'_>, difficulty: u8, duration_secs: f32) {
        self.stop_game();
        let seed = self.next_seed();
        self.active = ActiveGame::Boids(BoidGame::start_two_players(
            terrain,
            difficulty,
            duration_secs,
            seed,
        ));
    }

    pub fn start_island(&mut self, island_id: Option<&str>, free_practice: bool) {
        self.stop_game();
        let seed = self.next_seed();
        let scores = self.island_high_scores.clone();
        self.active = ActiveGame::Island(IslandGame::start(island_id, free_practice, scores, seed));
    }

    pub fn step(
        &mut self,
        dt: f32,
        terrain: &TerrainView<'_>,
        enable_living_world: bool,
        allow_hand_detect: bool,
        markers: &[crate::aruco::TrackedMarker],
    ) {
        self.water.step(dt, terrain, allow_hand_detect, markers);
        self.living_world_active = enable_living_world && matches!(self.active, ActiveGame::None);
        if self.living_world_active {
            self.living_world.step(dt, terrain, &self.water, markers);
        }
        match &mut self.active {
            ActiveGame::None => {}
            ActiveGame::Boids(b) => b.step(dt, terrain),
            ActiveGame::Island(ig) => {
                ig.step(dt, terrain);
                self.island_high_scores = ig.high_scores.clone();
            }
        }
    }

    pub fn active_kind(&self) -> &'static str {
        match &self.active {
            ActiveGame::None => "none",
            ActiveGame::Boids(b) => match b.mode {
                BoidMode::Mothers => "mothers",
                BoidMode::TwoPlayers => "sandimals_2p",
            },
            ActiveGame::Island(_) => "island",
        }
    }

    /// Sérialise la liste des îles disponibles (envoyée dans l'état global).
    pub fn islands_catalog_json() -> String {
        let mut s = String::from("[");
        for (i, d) in ISLANDS.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!("{{\"id\":\"{}\",\"name\":\"{}\"}}", d.id, d.name));
        }
        s.push(']');
        s
    }

    /// Sérialise la liste générique des pions ArUco actifs pour le tableau de bord et le projecteur.
    fn markers_json(markers: &[crate::aruco::TrackedMarker]) -> String {
        let mut s = String::from("[");
        for (i, m) in markers.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"id\":{},\"role\":\"{}\",\"label\":\"{}\",\"x\":{:.3},\"y\":{:.3},\"angle\":{:.3},\"size\":{:.3},\"virtual\":{}}}",
                m.id,
                m.role.as_str(),
                m.role.label_fr(),
                m.nx,
                m.ny,
                m.angle_rad,
                m.size_norm,
                m.is_virtual
            ));
        }
        s.push(']');
        s
    }

    /// Message JSON temps réel envoyé aux clients pour dessiner les animaux / îles / Monde Vivant / nuages / ArUco / coupe 2D.
    pub fn frame_json(&self, markers: &[crate::aruco::TrackedMarker]) -> String {
        let water_json = self.water.json_state();
        let markers_json = Self::markers_json(markers);
        let profile_json = match self.profile_line {
            Some([ax, ay, bx, by]) => format!("[{ax:.3},{ay:.3},{bx:.3},{by:.3}]"),
            None => "null".to_string(),
        };
        match &self.active {
            ActiveGame::None => {
                if self.living_world_active {
                    format!(
                        "{{\"type\":\"game\",\"kind\":\"none\",\"water\":{water_json},\"markers\":{markers_json},\"profile\":{profile_json},\"living_world\":{}}}",
                        self.living_world.to_json()
                    )
                } else {
                    format!("{{\"type\":\"game\",\"kind\":\"none\",\"water\":{water_json},\"markers\":{markers_json},\"profile\":{profile_json}}}")
                }
            }
            ActiveGame::Boids(b) => format!(
                "{{\"type\":\"game\",\"kind\":\"{}\",\"water\":{water_json},\"markers\":{markers_json},\"profile\":{profile_json},\"boids\":{}}}",
                self.active_kind(),
                b.to_json()
            ),
            ActiveGame::Island(ig) => format!(
                "{{\"type\":\"game\",\"kind\":\"island\",\"water\":{water_json},\"markers\":{markers_json},\"profile\":{profile_json},\"island\":{}}}",
                ig.to_json()
            ),
        }
    }
}
