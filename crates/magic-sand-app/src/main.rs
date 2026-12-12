//! Serveur temps réel Magic Sand v2.
//!
//! - Diffuse la carte d'élévation filtrée (`640×480` @ 30 Hz) + aperçu RGB (`320×240`) via WebSocket
//! - Sert l'interface de contrôle (`/`) et la fenêtre projecteur WebGL2 (`/projector`)
//! - Persiste automatiquement la calibration et les préférences dans `config/settings.json`

mod state;
mod ws;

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
    DepthFormat, KinectConfig, KinectStream, StreamStatus, KINECT_HEIGHT, KINECT_PIXELS,
    KINECT_WIDTH,
};
use sand_core::{
    builtin_colormaps, BasePlane, ColorMap, DepthFilter, QuadCorners, Roi, VirtualSandbox,
};

use state::{
    build_state_message, default_settings_path, json_bool, json_f32, json_str, AppSettings,
    SourceMode,
};
use ws::{compute_accept_key, read_ws_frame, write_ws_binary, write_ws_pong, write_ws_text, WsMessage};

/// Paquet binaire diffusé aux clients WebSocket.
const PACKET_ELEVATION_I16: u8 = 0x01;
const PACKET_RGB_HALF: u8 = 0x02;
const INVALID_ELEVATION_I16: i16 = i16::MIN;

struct ClientSlot {
    want_rgb: Arc<AtomicBool>,
    pending_text: Arc<Mutex<Vec<String>>>,
    pending_elev: Arc<Mutex<Option<Arc<Vec<u8>>>>>,
    pending_rgb: Arc<Mutex<Option<Arc<Vec<u8>>>>>,
    alive: Arc<AtomicBool>,
}

struct SharedApp {
    settings: AppSettings,
    colormaps: Vec<ColorMap>,
    filter: DepthFilter,
    simulator: VirtualSandbox,
    settings_path: PathBuf,
    kinect_status: String,
    kinect_connected: bool,
    kinect_fps: f32,
    using_virtual: bool,
    last_filtered_mm: Vec<f32>,
    state_dirty: bool,
    pending_notice: Option<String>,
}

fn resolve_dir(candidates: &[&str]) -> PathBuf {
    for c in candidates {
        let p = PathBuf::from(c);
        if p.exists() {
            return p;
        }
    }
    PathBuf::from(candidates[0])
}

fn main() {
    let mut port: u16 = 8765;
    let mut force_mock = false;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                if let Some(p) = args.next().and_then(|v| v.parse::<u16>().ok()) {
                    port = p;
                }
            }
            "--mock" => force_mock = true,
            "-h" | "--help" => {
                println!(
                    "Magic Sand v2 — Application temps réel\n\
                     Options :\n\
                     \x20 --port <port>   Port HTTP/WebSocket local (défaut : 8765)\n\
                     \x20 --mock          Force le mode Bac Virtuel sans ouvrir la Kinect"
                );
                return;
            }
            other => eprintln!("Option ignorée : {other}"),
        }
    }

    let web_dir = resolve_dir(&["app/web", "../app/web", "../../app/web"]);
    let assets_dir = resolve_dir(&["assets", "../assets", "../../assets"]);
    let settings_path = default_settings_path();

    let mut settings = AppSettings::load_or_default(&settings_path);
    if force_mock {
        settings.source_mode = SourceMode::Virtual;
    }

    let colormaps = builtin_colormaps(Some(&assets_dir));
    let filter = DepthFilter::new(KINECT_WIDTH, KINECT_HEIGHT, settings.filter, settings.roi);
    let simulator = VirtualSandbox::new(KINECT_WIDTH, KINECT_HEIGHT);

    let shared = Arc::new(Mutex::new(SharedApp {
        settings,
        colormaps,
        filter,
        simulator,
        settings_path,
        kinect_status: if force_mock {
            "Mode bac virtuel".to_string()
        } else {
            "Recherche de la Kinect...".to_string()
        },
        kinect_connected: false,
        kinect_fps: 0.0,
        using_virtual: true,
        last_filtered_mm: vec![0.0; KINECT_PIXELS],
        state_dirty: true,
        pending_notice: None,
    }));

    let clients: Arc<Mutex<Vec<ClientSlot>>> = Arc::new(Mutex::new(Vec::new()));

    // Lance le thread Kinect en arrière-plan (sauf si --mock).
    let kinect_stream = if force_mock {
        None
    } else {
        Some(KinectStream::spawn(KinectConfig {
            depth_format: DepthFormat::RegisteredMm,
            enable_motor: true,
            verbose: false,
        }))
    };

    // Thread pipeline 30 Hz (Kinect / Simulateur -> DepthFilter -> BasePlane -> Broadcast WebSocket).
    {
        let shared_bg = Arc::clone(&shared);
        let clients_bg = Arc::clone(&clients);
        thread::Builder::new()
            .name("sand-pipeline".to_string())
            .spawn(move || run_pipeline_loop(kinect_stream, shared_bg, clients_bg))
            .expect("Impossible de lancer le thread pipeline");
    }

    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).unwrap_or_else(|e| {
        eprintln!("[ERREUR] Impossible d'écouter sur {addr} : {e}");
        std::process::exit(1);
    });

    println!("=========================================================");
    println!("  Magic Sand v2 est prêt !");
    println!("  Interface Enseignant : http://{addr}/");
    println!("  Fenêtre Projecteur   : http://{addr}/projector");
    println!("  Dossier web          : {}", web_dir.display());
    println!("=========================================================");
    println!("Appuyez sur Ctrl+C pour arrêter.");

    let mut next_client_id = 1u64;
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let id = next_client_id;
                next_client_id += 1;
                let web_dir_c = web_dir.clone();
                let shared_c = Arc::clone(&shared);
                let clients_c = Arc::clone(&clients);
                thread::spawn(move || {
                    handle_connection(id, stream, &web_dir_c, shared_c, clients_c);
                });
            }
            Err(e) => eprintln!("Erreur accept TCP : {e}"),
        }
    }
}

fn run_pipeline_loop(
    kinect_stream: Option<KinectStream>,
    shared: Arc<Mutex<SharedApp>>,
    clients: Arc<Mutex<Vec<ClientSlot>>>,
) {
    let mut tick = 0u64;
    let mut last_kinect_seq = 0u64;
    let mut last_state_broadcast = Instant::now();

    loop {
        let frame_start = Instant::now();
        tick += 1;

        let snap = kinect_stream.as_ref().map(|k| k.snapshot());

        // Produit les paquets binaires + texte à diffuser hors du verrou `clients`.
        let (elev_pkt, rgb_pkt, state_msg) = {
            let mut app = shared.lock().unwrap();

            let (k_connected, k_fps, k_status) = match &snap {
                Some(s) => match &s.status {
                    StreamStatus::Connected => (true, s.fps, "Kinect 1414 connectée".to_string()),
                    StreamStatus::Searching => (
                        false,
                        0.0,
                        "Kinect non détectée (vérifiez USB + alim 12V)".to_string(),
                    ),
                    StreamStatus::Disabled => (
                        false,
                        0.0,
                        "Compilé sans libfreenect (mode bac virtuel)".to_string(),
                    ),
                    StreamStatus::Error(msg) => (false, 0.0, msg.clone()),
                },
                None => (false, 0.0, "Mode bac virtuel (--mock)".to_string()),
            };

            if app.kinect_connected != k_connected || app.kinect_status != k_status {
                app.state_dirty = true;
            }
            app.kinect_connected = k_connected;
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

            // Met à jour la carte filtrée.
            let mut has_new_depth = false;
            let mut rgb_src: Option<Vec<u8>> = None;

            if use_virtual {
                // En mode virtuel, copie directe + léger filtre spatial si activé.
                let raw = app.simulator.depth_u16().to_vec();
                app.last_filtered_mm.resize(KINECT_PIXELS, 0.0);
                for (dst, &src) in app.last_filtered_mm.iter_mut().zip(raw.iter()) {
                    *dst = src as f32;
                }
                has_new_depth = true;
                if tick % 2 == 0 {
                    rgb_src = Some(app.simulator.rgb_preview().to_vec());
                }
            } else if let Some(ref s) = snap {
                if s.frame_seq != last_kinect_seq {
                    last_kinect_seq = s.frame_seq;
                    if let Some(ref depth_frame) = s.depth {
                        let filtered = app.filter.process(&depth_frame.data).to_vec();
                        app.last_filtered_mm = filtered;
                        has_new_depth = true;
                    }
                    if tick % 2 == 0 {
                        if let Some(ref rgb_frame) = s.rgb {
                            rgb_src = Some(rgb_frame.data.clone());
                        }
                    }
                }
            }

            // Encode le paquet d'élévation binaire (640x480 i16 en dixièmes de mm).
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
                for y in 0..h {
                    let in_y = full || (y >= roi.min_y() && y < roi.max_y());
                    let row = y * w;
                    for x in 0..w {
                        let in_roi = in_y && (full || (x >= roi.min_x() && x < roi.max_x()));
                        let d = app.last_filtered_mm[row + x];
                        let encoded: i16 = if !in_roi || d <= 0.0 {
                            INVALID_ELEVATION_I16
                        } else if let Some(elev) = plane.elevation_mm(x as f32, y as f32, d, sea_offset) {
                            (elev * 10.0).round().clamp(-32000.0, 32000.0) as i16
                        } else {
                            INVALID_ELEVATION_I16
                        };
                        buf.extend_from_slice(&encoded.to_le_bytes());
                    }
                }
                Some(Arc::new(buf))
            } else {
                None
            };

            // Encode l'aperçu RGB réduit 2x (320x240) si disponible.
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

            // Diffuse l'état JSON si modifié ou toutes les 500 ms (pour le compteur FPS).
            let state_msg = if app.state_dirty || last_state_broadcast.elapsed() >= Duration::from_millis(500) {
                app.state_dirty = false;
                last_state_broadcast = Instant::now();
                let notice = app.pending_notice.take();
                Some(build_state_message(
                    &app.settings,
                    &app.colormaps,
                    &app.kinect_status,
                    app.kinect_connected,
                    app.kinect_fps,
                    app.using_virtual,
                    notice.as_deref(),
                ))
            } else {
                None
            };

            (elev_pkt, rgb_pkt, state_msg)
        };

        // Distribue aux clients connectés (et nettoie les clients déconnectés).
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
                if let Some(ref pkt) = elev_pkt {
                    if let Ok(mut slot) = c.pending_elev.lock() {
                        *slot = Some(Arc::clone(pkt));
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
        let target = Duration::from_millis(33); // ~30 Hz
        if elapsed < target {
            thread::sleep(target - elapsed);
        }
    }
}

fn handle_connection(
    client_id: u64,
    mut stream: TcpStream,
    web_dir: &Path,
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
    let path_only = raw_path.split('?').next().unwrap_or("/");

    if method != "GET" {
        let _ = write_http_response(&mut stream, "405 Method Not Allowed", "text/plain", b"Method Not Allowed");
        return;
    }

    // Détecte une requête de mise à niveau WebSocket sur `/ws`.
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
            handle_websocket(client_id, stream, &key, shared, clients);
            return;
        }
    }

    // Routeur de fichiers statiques pour l'interface web (`app/web/`).
    let file_rel = match path_only {
        "/" | "/index.html" => "index.html",
        "/projector" | "/projector.html" => "projector.html",
        other => other.trim_start_matches('/'),
    };

    if file_rel.contains("..") {
        let _ = write_http_response(&mut stream, "403 Forbidden", "text/plain", b"Forbidden");
        return;
    }

    let file_path = web_dir.join(file_rel);
    match fs::read(&file_path) {
        Ok(bytes) => {
            let content_type = match file_path.extension().and_then(|e| e.to_str()) {
                Some("html") => "text/html; charset=utf-8",
                Some("css") => "text/css; charset=utf-8",
                Some("js") => "application/javascript; charset=utf-8",
                Some("json") => "application/json; charset=utf-8",
                Some("svg") => "image/svg+xml",
                Some("png") => "image/png",
                _ => "application/octet-stream",
            };
            let _ = write_http_response(&mut stream, "200 OK", content_type, &bytes);
        }
        Err(_) => {
            let _ = write_http_response(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"Not Found");
        }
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
    client_id: u64,
    mut stream: TcpStream,
    client_key: &str,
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
    let pending_elev = Arc::new(Mutex::new(None));
    let pending_rgb = Arc::new(Mutex::new(None));
    let alive = Arc::new(AtomicBool::new(true));

    // Envoie immédiatement l'état courant au nouveau client.
    if let Ok(app) = shared.lock() {
        let initial = build_state_message(
            &app.settings,
            &app.colormaps,
            &app.kinect_status,
            app.kinect_connected,
            app.kinect_fps,
            app.using_virtual,
            None,
        );
        if write_ws_text(&mut stream, &initial).is_err() {
            return;
        }
    }

    if let Ok(mut list) = clients.lock() {
        list.push(ClientSlot {
            want_rgb: Arc::clone(&want_rgb),
            pending_text: Arc::clone(&pending_text),
            pending_elev: Arc::clone(&pending_elev),
            pending_rgb: Arc::clone(&pending_rgb),
            alive: Arc::clone(&alive),
        });
    }

    loop {
        // 1. Lit les commandes entrantes (non bloquant / timeout 12 ms).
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

        // 2. Vide les messages d'état JSON en attente.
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

        // 3. Envoie la dernière trame d'élévation disponible.
        let elev = pending_elev.lock().unwrap().take();
        if let Some(pkt) = elev {
            if write_ws_binary(&mut stream, &pkt).is_err() {
                break;
            }
        }

        // 4. Envoie la dernière trame RGB si le client l'a demandée.
        if want_rgb.load(Ordering::Relaxed) {
            let rgb = pending_rgb.lock().unwrap().take();
            if let Some(pkt) = rgb {
                if write_ws_binary(&mut stream, &pkt).is_err() {
                    break;
                }
            }
        }
    }

    alive.store(false, Ordering::Relaxed);
    let _ = client_id;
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
            app.settings.apply_kv_json(txt);
            let new_filter = app.settings.filter;
            let new_roi = app.settings.roi;
            if new_filter != prev_filter {
                app.filter.set_config(new_filter);
            }
            if new_roi != prev_roi {
                app.filter.set_roi(new_roi);
            }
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
                app.pending_notice = Some("Plan de base calibré (mode bac virtuel).".to_string());
            } else {
                let roi = app.settings.roi;
                let depth_copy = app.last_filtered_mm.clone();
                if let Some(plane) =
                    BasePlane::fit_from_depth(&depth_copy, KINECT_WIDTH, KINECT_HEIGHT, roi)
                {
                    app.settings.base_plane = plane;
                    app.settings.sea_level_mm = 0.0;
                    let path = app.settings_path.clone();
                    let _ = app.settings.save(&path);
                    app.pending_notice = Some(format!(
                        "Plan de base calibré ! (Distance moyenne : {:.0} mm)",
                        plane.expected_depth_mm(
                            roi.x as f32 + roi.width as f32 * 0.5,
                            roi.y as f32 + roi.height as f32 * 0.5
                        )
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
        "reset_roi" => {
            let full_roi = Roi::full(KINECT_WIDTH, KINECT_HEIGHT);
            app.settings.roi = full_roi;
            app.filter.set_roi(full_roi);
            app.state_dirty = true;
        }
        "reset_quad" => {
            app.settings.quad = QuadCorners::default();
            app.state_dirty = true;
        }
        "save_settings" => {
            let path = app.settings_path.clone();
            match app.settings.save(&path) {
                Ok(()) => {
                    app.pending_notice =
                        Some(format!("Réglages sauvegardés dans {}.", path.display()));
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
        _ => {}
    }
}
