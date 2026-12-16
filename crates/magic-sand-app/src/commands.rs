//! Routeur des commandes WebSocket reçues du Tableau de bord et de la fenêtre Projecteur.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use kinect_freenect::{KINECT_HEIGHT, KINECT_WIDTH};
use sand_core::{
    ActiveGame, BasePlane, DepthFilter, IslandRotationMode, QuadCorners, Roi, TerrainView,
};

use crate::app::{AutoCalibRunner, SharedApp};
use crate::state::{json_bool, json_f32, json_str, AppSettings, ProjectorMode};
use crate::UiCommand;

pub fn handle_client_command(txt: &str, want_rgb: &AtomicBool, shared: &Arc<Mutex<SharedApp>>) {
    let Some(cmd) = json_str(txt, "cmd") else {
        return;
    };

    if cmd == "subscribe_rgb" {
        if let Some(enabled) = json_bool(txt, "enabled") {
            want_rgb.store(enabled, Ordering::Relaxed);
        }
        return;
    }

    let mut app = shared.lock().unwrap();
    match cmd.as_str() {
        "update_settings" => {
            let prev_filter = app.settings.filter;
            let prev_roi = app.settings.roi;
            let prev_cmap = app.settings.colormap_id.clone();
            app.settings.apply_kv_json(txt);
            let new_filter = app.settings.filter;
            let new_roi = app.settings.roi;
            if new_filter != prev_filter {
                app.filter.set_config(new_filter);
            }
            if new_roi != prev_roi {
                app.filter.set_roi(new_roi);
            }
            if app.settings.colormap_id != prev_cmap {
                app.game_dirty = true;
            }
            app.save_dirty_since = Some(Instant::now());
            app.state_dirty = true;
        }
        "calibrate_base_plane" => {
            if app.using_virtual {
                app.settings.base_plane = BasePlane {
                    slope_x: 0.0,
                    slope_y: 0.0,
                    intercept_mm: 1000.0,
                    calibrated: true,
                };
                app.settings.sea_level_mm = 0.0;
                app.save_dirty_since = Some(Instant::now());
                app.pending_notice = Some("Plan de base calibré (mode bac virtuel).".to_string());
            } else {
                let roi = app.settings.roi;
                if let Some(plane) = BasePlane::fit_from_depth(
                    &app.last_filtered_mm,
                    KINECT_WIDTH,
                    KINECT_HEIGHT,
                    roi,
                ) {
                    let center_dist = plane.expected_depth_mm(
                        roi.x as f32 + roi.width as f32 * 0.5,
                        roi.y as f32 + roi.height as f32 * 0.5,
                    );
                    app.settings.base_plane = plane;
                    app.settings.sea_level_mm = 0.0;
                    let auto_ceiling = (center_dist - 320.0).clamp(350.0, 1200.0);
                    app.settings.filter.ceiling_depth_mm = auto_ceiling;
                    let new_filter = app.settings.filter;
                    app.filter.set_config(new_filter);
                    let path = app.settings_path.clone();
                    let _ = app.settings.save(&path);
                    app.save_dirty_since = None;
                    app.pending_notice = Some(format!(
                        "Sol plat calibré à {:.0} cm ! (Plafond mains réglé à {:.0} cm)",
                        center_dist / 10.0,
                        auto_ceiling / 10.0
                    ));
                } else {
                    app.pending_notice = Some(
                        "Impossible de calibrer : pas assez de pixels valides dans la zone du bac."
                            .to_string(),
                    );
                }
            }
            app.state_dirty = true;
        }
        "run_auto_spot_calibration" => {
            if app.using_virtual {
                app.pending_notice = Some(
                    "La calibration par cibles lumineuses nécessite la Kinect réelle + la fenêtre Projecteur ouverte."
                        .to_string(),
                );
            } else if app.projector_clients == 0 {
                app.pending_notice = Some(
                    "Ouvrez d'abord la fenêtre Projecteur en plein écran sur le bac avant de lancer la calibration auto."
                        .to_string(),
                );
            } else {
                let prev = app.settings.projector_mode;
                let runner = AutoCalibRunner::new(prev);
                app.settings.projector_mode = runner.current_projector_mode();
                app.auto_calib = Some(runner);
            }
            app.state_dirty = true;
        }
        "cancel_auto_calib" => {
            if let Some(runner) = app.auto_calib.take() {
                app.settings.projector_mode = runner.prev_mode;
                app.pending_notice = Some("Calibration automatique annulée.".to_string());
                app.state_dirty = true;
            }
        }
        "reset_roi" => {
            let full_roi = Roi::full(KINECT_WIDTH, KINECT_HEIGHT);
            app.settings.roi = full_roi;
            app.filter.set_roi(full_roi);
            app.save_dirty_since = Some(Instant::now());
            app.state_dirty = true;
        }
        "reset_quad" => {
            app.settings.quad = QuadCorners::default();
            app.save_dirty_since = Some(Instant::now());
            app.state_dirty = true;
        }
        "save_settings" => {
            let path = app.settings_path.clone();
            match app.settings.save(&path) {
                Ok(()) => {
                    app.save_dirty_since = None;
                    app.pending_notice = Some("Réglages sauvegardés !".to_string());
                }
                Err(e) => {
                    app.pending_notice = Some(format!("Erreur de sauvegarde : {e}"));
                }
            }
            app.state_dirty = true;
        }
        "reset_settings" => {
            app.settings = AppSettings::default();
            app.filter = DepthFilter::new(
                KINECT_WIDTH,
                KINECT_HEIGHT,
                app.settings.filter,
                app.settings.roi,
            );
            app.save_dirty_since = Some(Instant::now());
            app.pending_notice = Some("Réglages remis par défaut.".to_string());
            app.state_dirty = true;
        }
        "sculpt" => {
            if let (Some(nx), Some(ny), Some(radius), Some(delta)) = (
                json_f32(txt, "nx"),
                json_f32(txt, "ny"),
                json_f32(txt, "radius"),
                json_f32(txt, "delta_mm"),
            ) {
                app.simulator.sculpt(nx, ny, radius, delta);
            }
        }
        "sim_reset" => {
            app.simulator.reset_scenic();
            app.pending_notice = Some("Paysage virtuel réinitialisé.".to_string());
            app.state_dirty = true;
        }
        "sim_flatten" => {
            app.simulator.flatten();
            app.pending_notice = Some("Sable virtuel aplati.".to_string());
            app.state_dirty = true;
        }
        // --- Commandes des 3 Jeux, Addon Pluie/Eau & Pions ArUco ---
        "game_stop" => {
            let scores_path = app.scores_path.clone();
            app.game.stop_game();
            app.game.save_scores(&scores_path);
            app.game_dirty = true;
            app.pending_notice = Some("Retour en mode Topographie libre.".to_string());
            app.state_dirty = true;
        }
        "game_start_mothers" => {
            let roi = app.settings.roi;
            {
                let a = &mut *app;
                let tv = TerrainView {
                    width: KINECT_WIDTH as usize,
                    height: KINECT_HEIGHT as usize,
                    roi_x: roi.x as usize,
                    roi_y: roi.y as usize,
                    roi_w: roi.width as usize,
                    roi_h: roi.height as usize,
                    elev_mm: &a.last_elev_mm,
                };
                a.game.start_mothers(&tv);
            }
            app.settings.projector_mode = ProjectorMode::Topo;
            app.game_dirty = true;
            app.pending_notice = Some("Jeu lancé : Les Animaux et leurs Mamans !".to_string());
            app.state_dirty = true;
        }
        "game_relocate_mothers" => {
            let roi = app.settings.roi;
            {
                let a = &mut *app;
                let tv = TerrainView {
                    width: KINECT_WIDTH as usize,
                    height: KINECT_HEIGHT as usize,
                    roi_x: roi.x as usize,
                    roi_y: roi.y as usize,
                    roi_w: roi.width as usize,
                    roi_h: roi.height as usize,
                    elev_mm: &a.last_elev_mm,
                };
                if let ActiveGame::Boids(ref mut b) = a.game.active {
                    b.relocate_mothers(&tv);
                }
            }
            app.game_dirty = true;
        }
        "game_start_sandimals" => {
            let diff = json_f32(txt, "difficulty").unwrap_or(2.0).round().clamp(0.0, 3.0) as u8;
            let dur = json_f32(txt, "duration_secs").unwrap_or(300.0).clamp(30.0, 900.0);
            let roi = app.settings.roi;
            {
                let a = &mut *app;
                let tv = TerrainView {
                    width: KINECT_WIDTH as usize,
                    height: KINECT_HEIGHT as usize,
                    roi_x: roi.x as usize,
                    roi_y: roi.y as usize,
                    roi_w: roi.width as usize,
                    roi_h: roi.height as usize,
                    elev_mm: &a.last_elev_mm,
                };
                a.game.start_sandimals_2p(&tv, diff, dur);
            }
            app.settings.projector_mode = ProjectorMode::Topo;
            app.game_dirty = true;
            let label = match diff {
                0 => "Débutant",
                1 => "Novice",
                2 => "Standard",
                _ => "Expert",
            };
            app.pending_notice = Some(format!("Jeu 2 joueurs lancé ({label}) !"));
            app.state_dirty = true;
        }
        "game_start_island" => {
            let id_opt = json_str(txt, "island_id").filter(|s| !s.is_empty() && s != "random");
            let free = json_bool(txt, "free_practice").unwrap_or(false);
            let rot_mode = json_str(txt, "rotation_mode")
                .and_then(|s| IslandRotationMode::parse(&s));
            app.game.start_island(id_opt.as_deref(), free);
            if let (Some(mode), ActiveGame::Island(ref mut ig)) = (rot_mode, &mut app.game.active) {
                ig.set_rotation_mode(mode);
            }
            app.settings.projector_mode = ProjectorMode::Topo;
            app.game_dirty = true;
            let mode_txt = if free { "mode libre" } else { "mode chronométré" };
            app.pending_notice = Some(format!("Jeu « Façonne une Île » lancé ({mode_txt}) !"));
            app.state_dirty = true;
        }
        "game_island_select" => {
            if let Some(id) = json_str(txt, "island_id") {
                if let ActiveGame::Island(ref mut ig) = app.game.active {
                    ig.select_island(&id);
                    app.game_dirty = true;
                }
            }
        }
        "game_island_rotate_90" => {
            if let ActiveGame::Island(ref mut ig) = app.game.active {
                ig.rotate_90();
                app.game_dirty = true;
            }
        }
        "game_island_rotation_mode" => {
            if let Some(mode) =
                json_str(txt, "mode").and_then(|s| IslandRotationMode::parse(&s))
            {
                if let ActiveGame::Island(ref mut ig) = app.game.active {
                    ig.set_rotation_mode(mode);
                    app.game_dirty = true;
                }
            }
        }
        "game_island_next" => {
            let scores_path = app.scores_path.clone();
            if let ActiveGame::Island(ref mut ig) = app.game.active {
                ig.next_phase();
            }
            app.game.save_scores(&scores_path);
            app.game_dirty = true;
        }
        "water_toggle" => {
            if let Some(en) = json_bool(txt, "enabled") {
                app.game.water.enabled = en;
                if !en {
                    app.game.water.rain_continuous = false;
                    app.game.water.mountain_springs = false;
                }
            }
            if let Some(r) = json_bool(txt, "rain") {
                app.game.water.rain_continuous = r;
                if r {
                    app.game.water.enabled = true;
                } else {
                    app.game.water.weather_clouds.clear();
                }
            }
            if let Some(hr) = json_bool(txt, "hand_rain") {
                app.game.water.hand_rain = hr;
            }
            if let Some(sp) = json_bool(txt, "springs") {
                app.game.water.mountain_springs = sp;
                if sp {
                    app.game.water.enabled = true;
                }
            }
            app.game_dirty = true;
        }
        "water_rainstorm" => {
            app.game.water.trigger_rainstorm();
            app.game_dirty = true;
            app.pending_notice = Some("Averse déclenchée sur le bac !".to_string());
            app.state_dirty = true;
        }
        "water_flood" => {
            app.game.water.trigger_flood();
            app.game_dirty = true;
            app.pending_notice = Some("Crue progressive lancée depuis les sommets !".to_string());
            app.state_dirty = true;
        }
        "water_clear" => {
            app.game.water.clear();
            app.game_dirty = true;
        }
        "water_drop" => {
            if let (Some(nx), Some(ny)) = (json_f32(txt, "nx"), json_f32(txt, "ny")) {
                app.game.water.enabled = true;
                app.game.water.add_rain_at(nx, ny, 0.055, 22.0);
            }
        }
        "aruco_upsert_virtual" => {
            if let (Some(id), Some(nx), Some(ny)) = (
                json_f32(txt, "id").map(|v| v.round().clamp(0.0, 49.0) as u16),
                json_f32(txt, "nx"),
                json_f32(txt, "ny"),
            ) {
                let angle_rad = json_f32(txt, "angle_deg").unwrap_or(0.0).to_radians();
                app.aruco_tracker.upsert_virtual(id, nx, ny, angle_rad);
                app.game_dirty = true;
            }
        }
        "aruco_rotate_virtual" => {
            if let Some(id) = json_f32(txt, "id").map(|v| v.round().clamp(0.0, 49.0) as u16) {
                let delta = json_f32(txt, "delta_deg").unwrap_or(45.0).to_radians();
                app.aruco_tracker.rotate_virtual(id, delta);
                app.game_dirty = true;
            }
        }
        "aruco_remove_virtual" => {
            if let Some(id) = json_f32(txt, "id").map(|v| v.round().clamp(0.0, 49.0) as u16) {
                app.aruco_tracker.remove_virtual(id);
                app.game_dirty = true;
            }
        }
        "aruco_clear_virtual" => {
            app.aruco_tracker.clear_virtual();
            app.game_dirty = true;
        }
        "set_profile_line" => {
            if json_bool(txt, "enabled") == Some(false) {
                app.game.profile_line = None;
            } else if let (Some(ax), Some(ay), Some(bx), Some(by)) = (
                json_f32(txt, "ax"),
                json_f32(txt, "ay"),
                json_f32(txt, "bx"),
                json_f32(txt, "by"),
            ) {
                app.game.profile_line = Some([
                    ax.clamp(0.0, 1.0),
                    ay.clamp(0.0, 1.0),
                    bx.clamp(0.0, 1.0),
                    by.clamp(0.0, 1.0),
                ]);
            }
            app.game_dirty = true;
        }
        "set_kinect_tilt" => {
            if let Some(angle) = json_f32(txt, "angle_deg") {
                let clamped = angle.round().clamp(-27.0, 27.0);
                app.settings.kinect_tilt_deg = clamped;
                if let Some(ref motor) = app.kinect_motor_handle {
                    motor.set_tilt_degs(clamped as f64);
                }
                app.save_dirty_since = Some(Instant::now());
                app.state_dirty = true;
            }
        }
        "open_projector" => {
            if let Some(sender) = app.ui_sender.clone() {
                drop(app);
                sender(UiCommand::OpenProjector);
            }
        }
        "close_projector" => {
            if let Some(sender) = app.ui_sender.clone() {
                drop(app);
                sender(UiCommand::CloseProjector);
            }
        }
        "toggle_projector_fullscreen" => {
            if let Some(sender) = app.ui_sender.clone() {
                drop(app);
                sender(UiCommand::ToggleProjectorFullscreen);
            }
        }
        "exit_projector_fullscreen" => {
            if let Some(sender) = app.ui_sender.clone() {
                drop(app);
                sender(UiCommand::ExitProjectorFullscreen);
            }
        }
        "shutdown" => {
            if !app.shutdown.swap(true, Ordering::SeqCst) {
                let path = app.settings_path.clone();
                let sp = app.scores_path.clone();
                let _ = app.settings.save(&path);
                app.game.save_scores(&sp);
                println!("Magic Sand v{} arrêté proprement.", env!("CARGO_PKG_VERSION"));
            }
            if let Some(sender) = app.ui_sender.clone() {
                drop(app);
                sender(UiCommand::Quit);
            }
        }
        _ => {}
    }
}
