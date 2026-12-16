//! État partagé de l'application (`SharedApp`), gestion des clients WebSocket et machine à états d'auto-calibration.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kinect_freenect::{KinectMotorHandle, KINECT_HEIGHT, KINECT_WIDTH};
use sand_core::{
    builtin_colormaps, detect_bright_spot, solve_from_four_spots, ColorMap, DepthFilter,
    DetectedSpot, GameEngine, MarkerTracker, QuadCorners, VirtualSandbox,
};

use crate::paths::{EMBED_CLASSIC_XML, EMBED_SANDY_XML};
use crate::state::{AppSettings, ProjectorMode};
use crate::UiCommand;

pub const PACKET_ELEVATION_I16: u8 = 0x01;
pub const PACKET_RGB_HALF: u8 = 0x02;
pub const PACKET_WATER_U8: u8 = 0x03;
pub const INVALID_ELEVATION_I16: i16 = i16::MIN;

pub struct ClientSlot {
    pub is_projector: bool,
    pub want_rgb: Arc<AtomicBool>,
    pub pending_text: Arc<Mutex<Vec<String>>>,
    pub pending_game: Arc<Mutex<Option<String>>>,
    pub pending_elev: Arc<Mutex<Option<Arc<Vec<u8>>>>>,
    pub pending_water: Arc<Mutex<Option<Arc<Vec<u8>>>>>,
    pub pending_rgb: Arc<Mutex<Option<Arc<Vec<u8>>>>>,
    pub alive: Arc<AtomicBool>,
}

/// Machine à états de calibration automatique par 4 cibles lumineuses.
pub struct AutoCalibRunner {
    pub step: u8, // 0=dark, 1..4=spots 0..3
    pub step_started: Instant,
    pub dark_rgb: Option<Vec<u8>>,
    pub spots: Vec<DetectedSpot>,
    pub prev_mode: ProjectorMode,
}

impl AutoCalibRunner {
    pub fn new(prev_mode: ProjectorMode) -> Self {
        Self {
            step: 0,
            step_started: Instant::now(),
            dark_rgb: None,
            spots: Vec::with_capacity(4),
            prev_mode,
        }
    }

    pub fn current_projector_mode(&self) -> ProjectorMode {
        match self.step {
            0 => ProjectorMode::CalibDark,
            1 => ProjectorMode::CalibSpot0,
            2 => ProjectorMode::CalibSpot1,
            3 => ProjectorMode::CalibSpot2,
            _ => ProjectorMode::CalibSpot3,
        }
    }

    pub fn status_label(&self) -> &'static str {
        match self.step {
            0 => "Calibration auto : mesure du fond noir (1/5)...",
            1 => "Calibration auto : détection cible Haut-Gauche (2/5)...",
            2 => "Calibration auto : détection cible Haut-Droite (3/5)...",
            3 => "Calibration auto : détection cible Bas-Droite (4/5)...",
            _ => "Calibration auto : détection cible Bas-Gauche (5/5)...",
        }
    }
}

pub struct SharedApp {
    pub settings: AppSettings,
    pub colormaps: Vec<ColorMap>,
    pub filter: DepthFilter,
    pub simulator: VirtualSandbox,
    pub game: GameEngine,
    pub aruco_tracker: MarkerTracker,
    pub settings_path: PathBuf,
    pub scores_path: PathBuf,
    pub kinect_status: String,
    pub kinect_connected: bool,
    pub kinect_motor: bool,
    pub kinect_fps: f32,
    pub using_virtual: bool,
    pub projector_clients: usize,
    pub last_filtered_mm: Vec<f32>,
    pub last_elev_mm: Vec<f32>,
    pub last_rgb_full: Option<Vec<u8>>,
    pub state_dirty: bool,
    pub game_dirty: bool,
    pub save_dirty_since: Option<Instant>,
    pub pending_notice: Option<String>,
    pub auto_calib: Option<AutoCalibRunner>,
    pub shutdown: Arc<AtomicBool>,
    pub ui_sender: Option<Arc<dyn Fn(UiCommand) + Send + Sync>>,
    pub kinect_motor_handle: Option<KinectMotorHandle>,
}

pub fn load_all_colormaps() -> Vec<ColorMap> {
    let mut maps = Vec::new();
    if let Some(c) = ColorMap::from_xml("classic", "Topographie (Magic-Sand)", EMBED_CLASSIC_XML) {
        maps.push(c);
    }
    if let Some(s) = ColorMap::from_xml("sandy", "Sable naturel (Sandy)", EMBED_SANDY_XML) {
        maps.push(s);
    }
    for extra in builtin_colormaps(None) {
        if !maps.iter().any(|m| m.id == extra.id) {
            maps.push(extra);
        }
    }
    maps
}

pub fn step_auto_calib(app: &mut SharedApp) {
    let Some(ref mut runner) = app.auto_calib else {
        return;
    };

    if runner.step_started.elapsed() < Duration::from_millis(650) {
        return;
    }

    let Some(rgb_now) = app.last_rgb_full.clone() else {
        let prev = runner.prev_mode;
        app.auto_calib = None;
        app.settings.projector_mode = prev;
        app.pending_notice = Some(
            "Calibration auto annulée : aucune image RGB reçue de la Kinect.".to_string(),
        );
        app.state_dirty = true;
        return;
    };

    if runner.step == 0 {
        runner.dark_rgb = Some(rgb_now);
        runner.step = 1;
        runner.step_started = Instant::now();
        app.settings.projector_mode = runner.current_projector_mode();
        app.state_dirty = true;
        return;
    }

    let dark = runner.dark_rgb.as_ref().unwrap();
    let spot_idx = runner.step;
    match detect_bright_spot(dark, &rgb_now, KINECT_WIDTH, KINECT_HEIGHT) {
        Some(spot) => {
            runner.spots.push(spot);
            if runner.spots.len() == 4 {
                let arr = [
                    runner.spots[0],
                    runner.spots[1],
                    runner.spots[2],
                    runner.spots[3],
                ];
                app.auto_calib = None;
                if let Some(res) = solve_from_four_spots(arr, KINECT_WIDTH, KINECT_HEIGHT) {
                    app.settings.roi = res.roi;
                    app.filter.set_roi(res.roi);
                    app.settings.quad = QuadCorners {
                        flip_x: res.flip_x,
                        flip_y: res.flip_y,
                        ..QuadCorners::default()
                    };
                    app.settings.projector_mode = ProjectorMode::Topo;
                    let path = app.settings_path.clone();
                    let _ = app.settings.save(&path);
                    app.pending_notice = Some(format!(
                        "Calibration auto réussie ! Zone : {}×{} px (miroir H:{}, V:{}).",
                        res.roi.width,
                        res.roi.height,
                        if res.flip_x { "oui" } else { "non" },
                        if res.flip_y { "oui" } else { "non" }
                    ));
                } else {
                    app.settings.projector_mode = ProjectorMode::CalibrationGrid;
                    app.pending_notice = Some(
                        "Cibles trop proches ou mal alignées : ajustez manuellement les 4 coins jaunes."
                            .to_string(),
                    );
                }
                app.state_dirty = true;
            } else {
                runner.step += 1;
                runner.step_started = Instant::now();
                app.settings.projector_mode = runner.current_projector_mode();
                app.state_dirty = true;
            }
        }
        None => {
            app.auto_calib = None;
            app.settings.projector_mode = ProjectorMode::CalibrationGrid;
            app.pending_notice = Some(format!(
                "Cible {spot_idx}/4 non détectée (salle trop lumineuse ou projecteur hors champ). Utilisez les 4 coins jaunes à la main !"
            ));
            app.state_dirty = true;
        }
    }
}
