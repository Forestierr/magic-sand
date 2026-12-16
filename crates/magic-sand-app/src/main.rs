//! Application autonome temps réel Magic Sand v2.
//!
//! - Embarque l'interface web + palettes XML + masques des 9 îles directement dans le binaire
//! - Ouvre une fenêtre native (et une 2e fenêtre native pour le vidéoprojecteur, plein écran auto)
//! - Fallback navigateur disponible via `--browser` (ou mode serveur seul `--no-browser`)
//! - Diffuse la carte d'élévation filtrée (`640×480` @ 30 Hz), l'eau (`120×90`) et l'état des 3 jeux via WebSocket
//! - Gère la calibration automatique par 4 cibles lumineuses + sauvegarde automatique des réglages & records

#[cfg(feature = "native-window")]
mod native_ui;
mod paths;
mod state;
mod ws;

#[derive(Debug, Clone, Copy)]
pub enum UiCommand {
    OpenProjector,
    CloseProjector,
    ToggleProjectorFullscreen,
    ExitProjectorFullscreen,
    Quit,
}

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use kinect_freenect::{
    DepthFormat, KinectConfig, KinectMotorHandle, KinectStream, StreamStatus, KINECT_HEIGHT,
    KINECT_PIXELS, KINECT_WIDTH,
};
use sand_core::games::{WATER_H, WATER_W};
use sand_core::{
    builtin_colormaps, detect_bright_spot, solve_from_four_spots, ActiveGame, BasePlane, ColorMap,
    DepthFilter, DetectedSpot, GameEngine, IslandRotationMode, QuadCorners, Roi, TerrainView,
    VirtualSandbox,
};

use paths::{
    embedded_web_file, open_in_browser, user_scores_path, user_settings_path, EMBED_CLASSIC_XML,
    EMBED_SANDY_XML,
};
use state::{
    build_state_message, json_bool, json_f32, json_str, AppSettings, ProjectorMode, SourceMode,
};
use ws::{compute_accept_key, read_ws_frame, write_ws_binary, write_ws_pong, write_ws_text, WsMessage};

const PACKET_ELEVATION_I16: u8 = 0x01;
const PACKET_RGB_HALF: u8 = 0x02;
const PACKET_WATER_U8: u8 = 0x03;
const INVALID_ELEVATION_I16: i16 = i16::MIN;

struct ClientSlot {
    is_projector: bool,
    want_rgb: Arc<AtomicBool>,
    pending_text: Arc<Mutex<Vec<String>>>,
    pending_game: Arc<Mutex<Option<String>>>,
    pending_elev: Arc<Mutex<Option<Arc<Vec<u8>>>>>,
    pending_water: Arc<Mutex<Option<Arc<Vec<u8>>>>>,
    pending_rgb: Arc<Mutex<Option<Arc<Vec<u8>>>>>,
    alive: Arc<AtomicBool>,
}

/// Machine à états pour la calibration automatique par 4 cibles lumineuses.
struct AutoCalibRunner {
    step: usize,
    step_started: Instant,
    dark_rgb: Option<Vec<u8>>,
    spots: Vec<DetectedSpot>,
    prev_mode: ProjectorMode,
}

impl AutoCalibRunner {
    fn new(prev_mode: ProjectorMode) -> Self {
        Self {
            step: 0,
            step_started: Instant::now(),
            dark_rgb: None,
            spots: Vec::with_capacity(4),
            prev_mode,
        }
    }

    fn current_projector_mode(&self) -> ProjectorMode {
        match self.step {
            0 => ProjectorMode::CalibDark,
            1 => ProjectorMode::CalibSpot0,
            2 => ProjectorMode::CalibSpot1,
            3 => ProjectorMode::CalibSpot2,
            _ => ProjectorMode::CalibSpot3,
        }
    }

    fn status_label(&self) -> &'static str {
        match self.step {
            0 => "Calibration auto : mesure du fond noir (1/5)...",
            1 => "Calibration auto : détection cible Haut-Gauche (2/5)...",
            2 => "Calibration auto : détection cible Haut-Droite (3/5)...",
            3 => "Calibration auto : détection cible Bas-Droite (4/5)...",
            _ => "Calibration auto : détection cible Bas-Gauche (5/5)...",
        }
    }
}

struct SharedApp {
    settings: AppSettings,
    colormaps: Vec<ColorMap>,
    filter: DepthFilter,
    simulator: VirtualSandbox,
    game: GameEngine,
    settings_path: PathBuf,
    scores_path: PathBuf,
    kinect_status: String,
    kinect_connected: bool,
    kinect_motor: bool,
    kinect_fps: f32,
    using_virtual: bool,
    projector_clients: usize,
    last_filtered_mm: Vec<f32>,
    last_elev_mm: Vec<f32>,
    last_rgb_full: Option<Vec<u8>>,
    state_dirty: bool,
    game_dirty: bool,
    save_dirty_since: Option<Instant>,
    pending_notice: Option<String>,
    auto_calib: Option<AutoCalibRunner>,
    shutdown: Arc<AtomicBool>,
    ui_sender: Option<Arc<dyn Fn(UiCommand) + Send + Sync>>,
    kinect_motor_handle: Option<KinectMotorHandle>,
}

fn load_all_colormaps() -> Vec<ColorMap> {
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

fn resolve_dev_web_dir() -> Option<PathBuf> {
    for c in ["app/web", "../app/web", "../../app/web"] {
        let p = PathBuf::from(c);
        if p.join("index.html").exists() {
            return Some(p);
        }
    }
    None
}

fn bind_with_fallback(preferred_port: u16) -> Result<(TcpListener, u16), std::io::Error> {
    for port in preferred_port..=preferred_port.saturating_add(15) {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) {
            return Ok((listener, port));
        }
    }
    TcpListener::bind(("127.0.0.1", 0)).map(|l| {
        let p = l.local_addr().map(|a| a.port()).unwrap_or(preferred_port);
        (l, p)
    })
}

fn main() {
    let mut preferred_port: u16 = 8765;
    let mut force_mock = false;
    let mut use_browser = false;
    let mut no_browser = false;
    let mut dev_mode = false;
    let mut custom_settings_path: Option<PathBuf> = None;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                if let Some(p) = args.next().and_then(|v| v.parse::<u16>().ok()) {
                    preferred_port = p;
                }
            }
            "--settings" => {
                if let Some(p) = args.next() {
                    custom_settings_path = Some(PathBuf::from(p));
                }
            }
            "--mock" => force_mock = true,
            "--browser" => use_browser = true,
            "--no-browser" => no_browser = true,
            "--dev" => dev_mode = true,
            "-h" | "--help" => {
                println!(
                    "Magic Sand v2 — Application temps réel autonome\n\
                     Options :\n\
                     \x20 --port <port>       Port HTTP/WebSocket local (défaut : 8765)\n\
                     \x20 --mock              Force le mode Bac Virtuel sans ouvrir la Kinect\n\
                     \x20 --browser           Ouvre dans le navigateur web au lieu des fenêtres natives\n\
                     \x20 --no-browser        Mode serveur seul (sans fenêtre ni navigateur)\n\
                     \x20 --dev               Sert app/web depuis le disque (rechargement à chaud)\n\
                     \x20 --settings <path>   Chemin personnalisé du fichier settings.json"
                );
                return;
            }
            other if other.starts_with("-psn_") => {}
            other => eprintln!("Option ignorée : {other}"),
        }
    }

    let dev_web_dir = if dev_mode { resolve_dev_web_dir() } else { None };
    let settings_path = custom_settings_path.unwrap_or_else(user_settings_path);
    let scores_path = user_scores_path(&settings_path);
    let mut settings = AppSettings::load_or_default(&settings_path);
    if force_mock {
        settings.source_mode = SourceMode::Virtual;
    }

    let colormaps = load_all_colormaps();
    let filter = DepthFilter::new(KINECT_WIDTH, KINECT_HEIGHT, settings.filter, settings.roi);
    let simulator = VirtualSandbox::new(KINECT_WIDTH, KINECT_HEIGHT);
    let mut game = GameEngine::new();
    game.load_scores(&scores_path);
    let shutdown = Arc::new(AtomicBool::new(false));

    let kinect_stream = if force_mock {
        None
    } else {
        Some(KinectStream::spawn(KinectConfig {
            depth_format: DepthFormat::RegisteredMm,
            enable_motor: true,
            verbose: false,
        }))
    };
    let kinect_motor_handle = kinect_stream.as_ref().map(|k| k.motor_handle());

    let shared = Arc::new(Mutex::new(SharedApp {
        settings,
        colormaps,
        filter,
        simulator,
        game,
        settings_path: settings_path.clone(),
        scores_path: scores_path.clone(),
        kinect_status: if force_mock {
            "Mode bac virtuel".to_string()
        } else {
            "Recherche de la Kinect...".to_string()
        },
        kinect_connected: false,
        kinect_motor: false,
        kinect_fps: 0.0,
        using_virtual: true,
        projector_clients: 0,
        last_filtered_mm: vec![0.0; KINECT_PIXELS],
        last_elev_mm: vec![-3276.8; KINECT_PIXELS],
        last_rgb_full: None,
        state_dirty: true,
        game_dirty: true,
        save_dirty_since: None,
        pending_notice: None,
        auto_calib: None,
        shutdown: Arc::clone(&shutdown),
        ui_sender: None,
        kinect_motor_handle,
    }));

    let clients: Arc<Mutex<Vec<ClientSlot>>> = Arc::new(Mutex::new(Vec::new()));

    // Thread pipeline 30 Hz
    {
        let shared_bg = Arc::clone(&shared);
        let clients_bg = Arc::clone(&clients);
        let shutdown_bg = Arc::clone(&shutdown);
        thread::Builder::new()
            .name("sand-pipeline".to_string())
            .spawn(move || run_pipeline_loop(kinect_stream, shared_bg, clients_bg, shutdown_bg))
            .expect("Impossible de lancer le thread pipeline");
    }

    let (listener, port) = bind_with_fallback(preferred_port).unwrap_or_else(|e| {
        eprintln!("[ERREUR] Impossible d'ouvrir un port local : {e}");
        std::process::exit(1);
    });
    let _ = listener.set_nonblocking(true);

    let url = format!("http://127.0.0.1:{port}/");
    println!("=========================================================");
    println!("  Magic Sand v2 est prêt !");
    println!("  Interface Enseignant : {url}");
    println!("  Fenêtre Projecteur   : http://127.0.0.1:{port}/projector");
    println!("  Réglages             : {}", settings_path.display());
    println!(
        "  Ressources web       : {}",
        dev_web_dir
            .as_ref()
            .map(|p| format!("disque ({})", p.display()))
            .unwrap_or_else(|| "embarquées (autonome)".to_string())
    );
    println!("=========================================================");

    // Thread serveur HTTP / WebSocket
    let http_handle = {
        let dev_dir_bg = dev_web_dir.clone();
        let shared_bg = Arc::clone(&shared);
        let clients_bg = Arc::clone(&clients);
        let shutdown_bg = Arc::clone(&shutdown);
        thread::Builder::new()
            .name("http-server".to_string())
            .spawn(move || {
                while !shutdown_bg.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _addr)) => {
                            let _ = stream.set_nonblocking(false);
                            let dev_dir_c = dev_dir_bg.clone();
                            let shared_c = Arc::clone(&shared_bg);
                            let clients_c = Arc::clone(&clients_bg);
                            thread::spawn(move || {
                                handle_connection(
                                    stream,
                                    dev_dir_c.as_deref(),
                                    shared_c,
                                    clients_c,
                                );
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(25));
                        }
                        Err(e) => {
                            eprintln!("Erreur accept TCP : {e}");
                            thread::sleep(Duration::from_millis(50));
                        }
                    }
                }
            })
            .expect("Impossible de lancer le serveur HTTP/WebSocket")
    };

    let shutdown_and_save = {
        let shared_s = Arc::clone(&shared);
        let shutdown_s = Arc::clone(&shutdown);
        move || {
            if !shutdown_s.swap(true, Ordering::SeqCst) {
                if let Ok(app) = shared_s.lock() {
                    let _ = app.settings.save(&app.settings_path);
                    app.game.save_scores(&app.scores_path);
                }
                println!("Magic Sand v2 arrêté proprement.");
            }
        }
    };

    #[cfg(feature = "native-window")]
    if !use_browser && !no_browser {
        let shared_reg = Arc::clone(&shared);
        native_ui::run(
            port,
            dev_mode,
            move |sender| {
                if let Ok(mut app) = shared_reg.lock() {
                    app.ui_sender = Some(sender);
                }
            },
            shutdown_and_save,
        );
    }

    let _ = use_browser;
    if !no_browser {
        open_in_browser(&url);
    }

    let _ = http_handle.join();
    shutdown_and_save();
}

fn run_pipeline_loop(
    kinect_stream: Option<KinectStream>,
    shared: Arc<Mutex<SharedApp>>,
    clients: Arc<Mutex<Vec<ClientSlot>>>,
    shutdown: Arc<AtomicBool>,
) {
    let mut tick = 0u64;
    let mut last_kinect_seq = 0u64;
    let mut last_state_broadcast = Instant::now();
    let mut last_tick_time = Instant::now();

    while !shutdown.load(Ordering::Relaxed) {
        let frame_start = Instant::now();
        let dt = last_tick_time.elapsed().as_secs_f32().clamp(0.01, 0.08);
        last_tick_time = frame_start;
        tick += 1;

        let snap = kinect_stream.as_ref().map(|k| k.snapshot());

        let active_projectors = clients
            .lock()
            .map(|list| {
                list.iter()
                    .filter(|c| c.is_projector && c.alive.load(Ordering::Relaxed))
                    .count()
            })
            .unwrap_or(0);

        let (elev_pkt, water_pkt, rgb_pkt, state_msg, game_msg) = {
            let mut app = shared.lock().unwrap();

            if app.projector_clients != active_projectors {
                app.projector_clients = active_projectors;
                app.state_dirty = true;
            }

            let (k_connected, k_motor, k_fps, k_status) = match &snap {
                Some(s) => match &s.status {
                    StreamStatus::Connected => {
                        (true, s.motor_available, s.fps, "Kinect 1414 connectée".to_string())
                    }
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
            let mut rgb_src: Option<Vec<u8>> = None;

            if use_virtual {
                let raw = app.simulator.depth_u16().to_vec();
                app.last_filtered_mm.resize(KINECT_PIXELS, 0.0);
                for (dst, &src) in app.last_filtered_mm.iter_mut().zip(raw.iter()) {
                    *dst = src as f32;
                }
                has_new_depth = true;
                if tick % 2 == 0 {
                    let r = app.simulator.rgb_preview().to_vec();
                    app.last_rgb_full = Some(r.clone());
                    rgb_src = Some(r);
                }
            } else if let Some(ref s) = snap {
                if s.frame_seq != last_kinect_seq {
                    last_kinect_seq = s.frame_seq;
                    if let Some(ref depth_frame) = s.depth {
                        let filtered = app.filter.process(&depth_frame.data).to_vec();
                        app.last_filtered_mm = filtered;
                        has_new_depth = true;
                    }
                    if let Some(ref rgb_frame) = s.rgb {
                        app.last_rgb_full = Some(rgb_frame.data.clone());
                        if tick % 2 == 0 {
                            rgb_src = Some(rgb_frame.data.clone());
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

                let mut buf = Vec::with_capacity(5 + KINECT_PIXELS * 2);
                buf.push(PACKET_ELEVATION_I16);
                buf.extend_from_slice(&(KINECT_WIDTH as u16).to_le_bytes());
                buf.extend_from_slice(&(KINECT_HEIGHT as u16).to_le_bytes());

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
                        } else if let Some(elev) = plane.elevation_mm(x as f32, y as f32, d, sea_offset) {
                            let enc = (elev * 10.0).round().clamp(-32000.0, 32000.0) as i16;
                            (elev, enc)
                        } else {
                            (-3276.8, INVALID_ELEVATION_I16)
                        };
                        app.last_elev_mm[idx] = elev_f;
                        buf.extend_from_slice(&encoded.to_le_bytes());
                    }
                }
                Some(Arc::new(buf))
            } else {
                None
            };

            // Avance la simulation des 3 jeux + Monde Vivant + addon Pluie/Eau sur la carte d'élévation courante.
            let roi = app.settings.roi;
            let elev_slice = app.last_elev_mm.clone();
            let enable_living_world = app.settings.colormap_id == "living_world";
            let terrain = TerrainView {
                width: KINECT_WIDTH as usize,
                height: KINECT_HEIGHT as usize,
                roi_x: roi.x as usize,
                roi_y: roi.y as usize,
                roi_w: roi.width as usize,
                roi_h: roi.height as usize,
                elev_mm: &elev_slice,
            };
            app.game.step(dt, &terrain, enable_living_world, !use_virtual);

            // Paquet eau binaire RG8 (120x90 x 2 octets [profondeur, vitesse/écume] = 21,6 Ko) si l'addon Eau est actif.
            let water_pkt = if app.game.water.enabled {
                let mut wbuf = Vec::with_capacity(5 + WATER_W * WATER_H * 2);
                wbuf.push(PACKET_WATER_U8);
                wbuf.extend_from_slice(&(WATER_W as u16).to_le_bytes());
                wbuf.extend_from_slice(&(WATER_H as u16).to_le_bytes());
                wbuf.extend_from_slice(&app.game.water.encode_rg8());
                Some(Arc::new(wbuf))
            } else {
                None
            };

            // Trame JSON jeu / Monde Vivant / nuages (30 Hz quand actif, sinon rafraîchissement léger).
            let has_active_overlay = !matches!(app.game.active, ActiveGame::None)
                || app.game.living_world_active
                || app.game.water.enabled;
            let game_msg = if has_active_overlay || app.game_dirty || tick % 15 == 0 {
                app.game_dirty = false;
                Some(app.game.frame_json())
            } else {
                None
            };

            let rgb_pkt = rgb_src.map(|rgb| {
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
            });

            let state_msg =
                if app.state_dirty || last_state_broadcast.elapsed() >= Duration::from_millis(500) {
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

            (elev_pkt, water_pkt, rgb_pkt, state_msg, game_msg)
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

fn step_auto_calib(app: &mut SharedApp) {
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

fn handle_connection(
    mut stream: TcpStream,
    dev_web_dir: Option<&Path>,
    shared: Arc<Mutex<SharedApp>>,
    clients: Arc<Mutex<Vec<ClientSlot>>>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_nodelay(true);

    let mut req_buf = [0u8; 8192];
    let n = match stream.read(&mut req_buf) {
        Ok(0) | Err(_) => return,
        Ok(n) => n,
    };

    let req_str = String::from_utf8_lossy(&req_buf[..n]);
    let mut lines = req_str.lines();
    let request_line = match lines.next() {
        Some(l) => l,
        None => return,
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_path = parts.next().unwrap_or("/");
    let (path_only, query) = raw_path.split_once('?').unwrap_or((raw_path, ""));

    if method != "GET" {
        let _ = write_http_response(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain",
            b"Method Not Allowed",
        );
        return;
    }

    let mut ws_key: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("Sec-WebSocket-Key") {
                ws_key = Some(v.trim().to_string());
            }
        }
    }

    if path_only == "/ws" {
        if let Some(key) = ws_key {
            let is_projector = query.split('&').any(|kv| kv == "role=projector");
            handle_websocket(stream, &key, is_projector, shared, clients);
            return;
        }
    }

    let file_rel = match path_only {
        "/" | "/index.html" => "index.html",
        "/projector" | "/projector.html" => "projector.html",
        other => other.trim_start_matches('/'),
    };

    if file_rel.contains("..") {
        let _ = write_http_response(&mut stream, "403 Forbidden", "text/plain", b"Forbidden");
        return;
    }

    if let Some(dir) = dev_web_dir {
        let file_path = dir.join(file_rel);
        if let Ok(bytes) = fs::read(&file_path) {
            let ct = mime_for_path(file_rel);
            let _ = write_http_response(&mut stream, "200 OK", ct, &bytes);
            return;
        }
    }

    if let Some((ct, bytes)) = embedded_web_file(file_rel) {
        let _ = write_http_response(&mut stream, "200 OK", ct, bytes);
    } else {
        let _ = write_http_response(
            &mut stream,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"Not Found",
        );
    }
}

fn mime_for_path(rel: &str) -> &'static str {
    if rel.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if rel.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if rel.ends_with(".js") {
        "application/javascript; charset=utf-8"
    } else if rel.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if rel.ends_with(".svg") {
        "image/svg+xml"
    } else if rel.ends_with(".png") {
        "image/png"
    } else {
        "application/octet-stream"
    }
}

fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-cache\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn handle_websocket(
    mut stream: TcpStream,
    client_key: &str,
    is_projector: bool,
    shared: Arc<Mutex<SharedApp>>,
    clients: Arc<Mutex<Vec<ClientSlot>>>,
) {
    let accept = compute_accept_key(client_key);
    let handshake = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    if stream.write_all(handshake.as_bytes()).is_err() || stream.flush().is_err() {
        return;
    }

    let _ = stream.set_read_timeout(Some(Duration::from_millis(12)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let want_rgb = Arc::new(AtomicBool::new(false));
    let pending_text = Arc::new(Mutex::new(Vec::new()));
    let pending_game = Arc::new(Mutex::new(None));
    let pending_elev = Arc::new(Mutex::new(None));
    let pending_water = Arc::new(Mutex::new(None));
    let pending_rgb = Arc::new(Mutex::new(None));
    let alive = Arc::new(AtomicBool::new(true));

    if let Ok(app) = shared.lock() {
        let initial = build_state_message(
            &app.settings,
            &app.colormaps,
            &app.kinect_status,
            app.kinect_connected,
            app.kinect_motor,
            app.kinect_fps,
            app.using_virtual,
            app.projector_clients + usize::from(is_projector),
            app.auto_calib.as_ref().map(|c| c.status_label()),
            None,
        );
        if write_ws_text(&mut stream, &initial).is_err() {
            return;
        }
        let g = app.game.frame_json();
        if write_ws_text(&mut stream, &g).is_err() {
            return;
        }
    }

    if let Ok(mut list) = clients.lock() {
        list.push(ClientSlot {
            is_projector,
            want_rgb: Arc::clone(&want_rgb),
            pending_text: Arc::clone(&pending_text),
            pending_game: Arc::clone(&pending_game),
            pending_elev: Arc::clone(&pending_elev),
            pending_water: Arc::clone(&pending_water),
            pending_rgb: Arc::clone(&pending_rgb),
            alive: Arc::clone(&alive),
        });
    }

    loop {
        match read_ws_frame(&mut stream) {
            Ok(Some(WsMessage::Text(txt))) => {
                handle_client_command(&txt, &want_rgb, &shared);
            }
            Ok(Some(WsMessage::Ping(data))) => {
                if write_ws_pong(&mut stream, &data).is_err() {
                    break;
                }
            }
            Ok(Some(WsMessage::Close)) => break,
            Ok(None) => {}
            Err(_) => break,
        }

        let texts: Vec<String> = {
            let mut q = pending_text.lock().unwrap();
            std::mem::take(&mut *q)
        };
        for msg in texts {
            if write_ws_text(&mut stream, &msg).is_err() {
                alive.store(false, Ordering::Relaxed);
                return;
            }
        }

        if let Some(gmsg) = pending_game.lock().unwrap().take() {
            if write_ws_text(&mut stream, &gmsg).is_err() {
                break;
            }
        }

        if let Some(pkt) = pending_elev.lock().unwrap().take() {
            if write_ws_binary(&mut stream, &pkt).is_err() {
                break;
            }
        }

        if let Some(wpkt) = pending_water.lock().unwrap().take() {
            if write_ws_binary(&mut stream, &wpkt).is_err() {
                break;
            }
        }

        if want_rgb.load(Ordering::Relaxed) {
            if let Some(pkt) = pending_rgb.lock().unwrap().take() {
                if write_ws_binary(&mut stream, &pkt).is_err() {
                    break;
                }
            }
        }
    }

    alive.store(false, Ordering::Relaxed);
}

fn handle_client_command(txt: &str, want_rgb: &AtomicBool, shared: &Arc<Mutex<SharedApp>>) {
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
                let depth_copy = app.last_filtered_mm.clone();
                if let Some(plane) =
                    BasePlane::fit_from_depth(&depth_copy, KINECT_WIDTH, KINECT_HEIGHT, roi)
                {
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
        // --- Commandes des 3 Jeux & Addon Pluie/Eau ---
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
            let elev = app.last_elev_mm.clone();
            let tv = TerrainView {
                width: KINECT_WIDTH as usize,
                height: KINECT_HEIGHT as usize,
                roi_x: roi.x as usize,
                roi_y: roi.y as usize,
                roi_w: roi.width as usize,
                roi_h: roi.height as usize,
                elev_mm: &elev,
            };
            app.game.start_mothers(&tv);
            app.settings.projector_mode = ProjectorMode::Topo;
            app.game_dirty = true;
            app.pending_notice = Some("Jeu lancé : Les Animaux et leurs Mamans !".to_string());
            app.state_dirty = true;
        }
        "game_relocate_mothers" => {
            let roi = app.settings.roi;
            let elev = app.last_elev_mm.clone();
            let tv = TerrainView {
                width: KINECT_WIDTH as usize,
                height: KINECT_HEIGHT as usize,
                roi_x: roi.x as usize,
                roi_y: roi.y as usize,
                roi_w: roi.width as usize,
                roi_h: roi.height as usize,
                elev_mm: &elev,
            };
            if let ActiveGame::Boids(ref mut b) = app.game.active {
                b.relocate_mothers(&tv);
            }
            app.game_dirty = true;
        }
        "game_start_sandimals" => {
            let diff = json_f32(txt, "difficulty").unwrap_or(2.0).round().clamp(0.0, 3.0) as u8;
            let dur = json_f32(txt, "duration_secs").unwrap_or(300.0).clamp(30.0, 900.0);
            let roi = app.settings.roi;
            let elev = app.last_elev_mm.clone();
            let tv = TerrainView {
                width: KINECT_WIDTH as usize,
                height: KINECT_HEIGHT as usize,
                roi_x: roi.x as usize,
                roi_y: roi.y as usize,
                roi_w: roi.width as usize,
                roi_h: roi.height as usize,
                elev_mm: &elev,
            };
            app.game.start_sandimals_2p(&tv, diff, dur);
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
                .and_then(|s| IslandRotationMode::from_str(&s));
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
                json_str(txt, "mode").and_then(|s| IslandRotationMode::from_str(&s))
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
                println!("Magic Sand v2 arrêté proprement.");
            }
            if let Some(sender) = app.ui_sender.clone() {
                drop(app);
                sender(UiCommand::Quit);
            }
        }
        _ => {}
    }
}
