//! Boucle pipeline temps réel (30 Hz) : capture Kinect/virtuel, détection ArUco hors verrou,
//! simulation des jeux/eau/Monde Vivant et diffusion WebSocket optimisée.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use kinect_freenect::{KinectStream, StreamStatus, KINECT_HEIGHT, KINECT_PIXELS, KINECT_WIDTH};
use sand_core::games::{WATER_H, WATER_W};
use sand_core::{ActiveGame, ArucoConfig, ArucoDetector, BasePlane, TerrainView};

use crate::app::{
    step_auto_calib, ClientSlot, SharedApp, INVALID_ELEVATION_I16, PACKET_ELEVATION_I16,
    PACKET_RGB_HALF, PACKET_WATER_U8,
};
use crate::state::{build_state_message, SourceMode};

pub fn run_pipeline_loop(
    kinect_stream: Option<KinectStream>,
    shared: Arc<Mutex<SharedApp>>,
    clients: Arc<Mutex<Vec<ClientSlot>>>,
    shutdown: Arc<AtomicBool>,
) {
    let mut tick = 0u64;
    let mut last_kinect_seq = 0u64;
    let mut last_state_broadcast = Instant::now();
    let mut last_tick_time = Instant::now();
    // Détecteur ArUco possédé localement par le thread pipeline : s'exécute HORS verrou SharedApp !
    let mut aruco_detector = ArucoDetector::new();

    while !shutdown.load(Ordering::Relaxed) {
        let frame_start = Instant::now();
        let dt = last_tick_time.elapsed().as_secs_f32().clamp(0.01, 0.08);
        last_tick_time = frame_start;
        tick += 1;

        let snap = kinect_stream.as_ref().map(|k| k.snapshot());

        // Inspecte les clients actifs sans bloquer longtemps (évite d'encoder des trames inutiles si 0 client)
        let (total_clients, active_projectors, any_want_rgb) = clients
            .lock()
            .map(|list| {
                let mut tot = 0usize;
                let mut proj = 0usize;
                let mut rgb = false;
                for c in list.iter() {
                    if c.alive.load(Ordering::Relaxed) {
                        tot += 1;
                        if c.is_projector {
                            proj += 1;
                        }
                        if c.want_rgb.load(Ordering::Relaxed) {
                            rgb = true;
                        }
                    }
                }
                (tot, proj, rgb)
            })
            .unwrap_or((0, 0, false));

        // Phase 1 (sous verrou court) : statut Kinect, filtrage profondeur, auto-calib, et prise d'un snapshot RGB pour ArUco
        let aruco_job = {
            let mut app = shared.lock().unwrap();

            if app.projector_clients != active_projectors {
                app.projector_clients = active_projectors;
                app.state_dirty = true;
            }

            let (k_connected, k_motor, k_fps, k_status) = match &snap {
                Some(s) => match &s.status {
                    StreamStatus::Connected => (
                        true,
                        s.motor_available,
                        s.fps,
                        "Kinect 1414 connectée".to_string(),
                    ),
                    StreamStatus::Searching => (
                        false,
                        false,
                        0.0,
                        "Kinect non détectée (vérifiez câble USB + prise secteur 12 V)".to_string(),
                    ),
                    StreamStatus::Disabled => (
                        false,
                        false,
                        0.0,
                        "Compilé sans libfreenect (mode bac virtuel)".to_string(),
                    ),
                    StreamStatus::Error(msg) => (false, false, 0.0, msg.clone()),
                },
                None => (false, false, 0.0, "Mode bac virtuel (--mock)".to_string()),
            };

            let just_reconnected = !app.kinect_connected && k_connected;
            if app.kinect_connected != k_connected
                || app.kinect_motor != k_motor
                || app.kinect_status != k_status
            {
                app.state_dirty = true;
            }
            app.kinect_connected = k_connected;
            app.kinect_motor = k_motor;
            app.kinect_fps = k_fps;
            app.kinect_status = k_status;

            // Réapplique automatiquement l'angle moteur sauvegardé après un branchement/rebranchement USB
            if just_reconnected && k_motor {
                if let Some(ref motor) = app.kinect_motor_handle {
                    motor.set_tilt_degs(app.settings.kinect_tilt_deg as f64);
                }
            }

            let use_virtual = match app.settings.source_mode {
                SourceMode::Virtual => true,
                SourceMode::Kinect => false,
                SourceMode::Auto => !k_connected,
            };
            if app.using_virtual != use_virtual {
                app.using_virtual = use_virtual;
                app.filter.reset();
                app.state_dirty = true;
            }

            let mut has_new_depth = false;
            let mut want_rgb_frame = false;

            if use_virtual {
                let a = &mut *app;
                a.last_filtered_mm.resize(KINECT_PIXELS, 0.0);
                let raw = a.simulator.depth_u16();
                for (dst, &src) in a.last_filtered_mm.iter_mut().zip(raw.iter()) {
                    *dst = src as f32;
                }
                has_new_depth = true;
                if any_want_rgb && tick.is_multiple_of(2) {
                    a.last_rgb_full = Some(a.simulator.rgb_preview().to_vec());
                    want_rgb_frame = true;
                }
            } else if let Some(ref s) = snap {
                if s.frame_seq != last_kinect_seq {
                    last_kinect_seq = s.frame_seq;
                    let a = &mut *app;
                    if let Some(ref depth_frame) = s.depth {
                        let filtered = a.filter.process(&depth_frame.data);
                        a.last_filtered_mm.resize(filtered.len(), 0.0);
                        a.last_filtered_mm.copy_from_slice(filtered);
                        has_new_depth = true;
                    }
                    if let Some(ref rgb_frame) = s.rgb {
                        a.last_rgb_full = Some(rgb_frame.data.clone());
                        if any_want_rgb && tick.is_multiple_of(2) {
                            want_rgb_frame = true;
                        }
                    }
                }
            }

            step_auto_calib(&mut app);

            if let Some(since) = app.save_dirty_since {
                if since.elapsed() >= Duration::from_millis(1200) {
                    let path = app.settings_path.clone();
                    let _ = app.settings.save(&path);
                    app.save_dirty_since = None;
                }
            }

            let run_aruco = app.settings.aruco_enabled
                && !use_virtual
                && app.auto_calib.is_none()
                && tick.is_multiple_of(4);
            let aruco_input = if run_aruco {
                app.last_rgb_full.clone().map(|rgb| {
                    (
                        rgb,
                        app.settings.roi,
                        ArucoConfig {
                            enabled: true,
                            rgb_offset_x_px: app.settings.aruco_rgb_offset_x,
                            rgb_offset_y_px: app.settings.aruco_rgb_offset_y,
                            ..ArucoConfig::default()
                        },
                    )
                })
            } else {
                None
            };

            let rgb_pkt = if want_rgb_frame {
                app.last_rgb_full.as_deref().map(downsample_rgb_half)
            } else {
                None
            };

            (use_virtual, has_new_depth, aruco_input, rgb_pkt)
        };

        let (use_virtual, has_new_depth, aruco_input, rgb_pkt) = aruco_job;

        // Phase 2 (HORS verrou !) : détection ArUco (~2-3 ms sur RGB 640×480) sans jamais bloquer l'UI !
        let aruco_dets = aruco_input.map(|(rgb, roi, cfg)| {
            aruco_detector.detect(&rgb, KINECT_WIDTH, KINECT_HEIGHT, roi, &cfg)
        });

        // Phase 3 (sous verrou) : élévations, suivi ArUco, simulations & préparation des paquets clients
        let (elev_pkt, water_pkt, state_msg, game_msg) = {
            let mut app = shared.lock().unwrap();

            app.aruco_tracker.tick(dt);
            if !app.settings.aruco_enabled {
                app.aruco_tracker.clear_physical();
            } else if let Some(dets) = aruco_dets {
                app.aruco_tracker.ingest(&dets);
            }
            let active_markers = app.aruco_tracker.active_markers();

            let elev_pkt = if has_new_depth {
                let plane = if use_virtual {
                    BasePlane {
                        slope_x: 0.0,
                        slope_y: 0.0,
                        intercept_mm: 1000.0,
                        calibrated: true,
                    }
                } else {
                    app.settings.base_plane
                };
                let sea_offset = app.settings.sea_level_mm;
                let roi = app.settings.roi;
                let full = app.settings.filter.full_frame_filtering;
                let emit_pkt = total_clients > 0;

                let mut buf = if emit_pkt {
                    let mut b = Vec::with_capacity(5 + KINECT_PIXELS * 2);
                    b.push(PACKET_ELEVATION_I16);
                    b.extend_from_slice(&(KINECT_WIDTH as u16).to_le_bytes());
                    b.extend_from_slice(&(KINECT_HEIGHT as u16).to_le_bytes());
                    Some(b)
                } else {
                    None
                };

                let w = KINECT_WIDTH as usize;
                let h = KINECT_HEIGHT as usize;
                app.last_elev_mm.resize(KINECT_PIXELS, -3276.8);

                for y in 0..h {
                    let in_y = full || (y >= roi.min_y() && y < roi.max_y());
                    let row = y * w;
                    for x in 0..w {
                        let idx = row + x;
                        let in_roi = in_y && (full || (x >= roi.min_x() && x < roi.max_x()));
                        let d = app.last_filtered_mm[idx];
                        let (elev_f, encoded): (f32, i16) = if !in_roi || d <= 0.0 {
                            (-3276.8, INVALID_ELEVATION_I16)
                        } else if let Some(elev) =
                            plane.elevation_mm(x as f32, y as f32, d, sea_offset)
                        {
                            let enc = (elev * 10.0).round().clamp(-32000.0, 32000.0) as i16;
                            (elev, enc)
                        } else {
                            (-3276.8, INVALID_ELEVATION_I16)
                        };
                        app.last_elev_mm[idx] = elev_f;
                        if let Some(ref mut b) = buf {
                            b.extend_from_slice(&encoded.to_le_bytes());
                        }
                    }
                }
                buf.map(Arc::new)
            } else {
                None
            };

            // Emprunt disjoint : évite tout .clone() de last_elev_mm (1,2 Mo/frame économisés !)
            let roi = app.settings.roi;
            let enable_living_world = app.settings.colormap_id == "living_world";
            {
                let app_ref = &mut *app;
                let terrain = TerrainView {
                    width: KINECT_WIDTH as usize,
                    height: KINECT_HEIGHT as usize,
                    roi_x: roi.x as usize,
                    roi_y: roi.y as usize,
                    roi_w: roi.width as usize,
                    roi_h: roi.height as usize,
                    elev_mm: &app_ref.last_elev_mm,
                };
                app_ref.game.step(
                    dt,
                    &terrain,
                    enable_living_world,
                    !use_virtual,
                    &active_markers,
                );
            }

            let water_pkt = if total_clients > 0 && app.game.water.enabled {
                let mut wbuf = Vec::with_capacity(5 + WATER_W * WATER_H * 2);
                wbuf.push(PACKET_WATER_U8);
                wbuf.extend_from_slice(&(WATER_W as u16).to_le_bytes());
                wbuf.extend_from_slice(&(WATER_H as u16).to_le_bytes());
                wbuf.extend_from_slice(&app.game.water.encode_rg8());
                Some(Arc::new(wbuf))
            } else {
                None
            };

            let has_active_overlay = !matches!(app.game.active, ActiveGame::None)
                || app.game.living_world_active
                || app.game.water.enabled
                || app.game.profile_line.is_some()
                || !active_markers.is_empty();
            let game_msg =
                if total_clients > 0 && (has_active_overlay || app.game_dirty || tick.is_multiple_of(15))
                {
                    app.game_dirty = false;
                    Some(app.game.frame_json(&active_markers))
                } else {
                    None
                };

            let state_msg = if total_clients > 0
                && (app.state_dirty || last_state_broadcast.elapsed() >= Duration::from_millis(500))
            {
                app.state_dirty = false;
                last_state_broadcast = Instant::now();
                let notice = app.pending_notice.take();
                let calib_status = app.auto_calib.as_ref().map(|c| c.status_label());
                Some(build_state_message(
                    &app.settings,
                    &app.colormaps,
                    &app.kinect_status,
                    app.kinect_connected,
                    app.kinect_motor,
                    app.kinect_fps,
                    app.using_virtual,
                    app.projector_clients,
                    calib_status,
                    notice.as_deref(),
                ))
            } else {
                None
            };

            (elev_pkt, water_pkt, state_msg, game_msg)
        };

        if let Ok(mut list) = clients.lock() {
            list.retain(|c| c.alive.load(Ordering::Relaxed));
            for c in list.iter() {
                if let Some(ref msg) = state_msg {
                    if let Ok(mut q) = c.pending_text.lock() {
                        if q.len() < 8 {
                            q.push(msg.clone());
                        }
                    }
                }
                if let Some(ref gmsg) = game_msg {
                    if let Ok(mut slot) = c.pending_game.lock() {
                        *slot = Some(gmsg.clone());
                    }
                }
                if let Some(ref pkt) = elev_pkt {
                    if let Ok(mut slot) = c.pending_elev.lock() {
                        *slot = Some(Arc::clone(pkt));
                    }
                }
                if let Some(ref wpkt) = water_pkt {
                    if let Ok(mut slot) = c.pending_water.lock() {
                        *slot = Some(Arc::clone(wpkt));
                    }
                }
                if c.want_rgb.load(Ordering::Relaxed) {
                    if let Some(ref pkt) = rgb_pkt {
                        if let Ok(mut slot) = c.pending_rgb.lock() {
                            *slot = Some(Arc::clone(pkt));
                        }
                    }
                }
            }
        }

        let elapsed = frame_start.elapsed();
        let target = Duration::from_millis(33);
        if elapsed < target {
            thread::sleep(target - elapsed);
        }
    }
}

fn downsample_rgb_half(rgb: &[u8]) -> Arc<Vec<u8>> {
    let dw = (KINECT_WIDTH / 2) as usize;
    let dh = (KINECT_HEIGHT / 2) as usize;
    let mut buf = Vec::with_capacity(5 + dw * dh * 3);
    buf.push(PACKET_RGB_HALF);
    buf.extend_from_slice(&(dw as u16).to_le_bytes());
    buf.extend_from_slice(&(dh as u16).to_le_bytes());
    let sw = KINECT_WIDTH as usize;
    for y in 0..dh {
        let sy = y * 2;
        for x in 0..dw {
            let idx = (sy * sw + x * 2) * 3;
            buf.extend_from_slice(&rgb[idx..idx + 3]);
        }
    }
    Arc::new(buf)
}
