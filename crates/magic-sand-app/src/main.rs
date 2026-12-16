//! Point d'entrée de l'application autonome Magic Sand v2.
//!
//! Architecture modulaire :
//! - `app`      : état partagé (`SharedApp`), clients WebSocket & auto-calibration
//! - `pipeline` : boucle temps réel 30 Hz (Kinect/virtuel, ArUco hors verrou, jeux/eau)
//! - `commands` : routeur des commandes WebSocket
//! - `server`   : serveur HTTP statique (embarqué ou disque dev) + WebSocket
//! - `native_ui`: fenêtres natives multi-écrans (`tao` + `wry`)

mod app;
mod commands;
#[cfg(feature = "native-window")]
mod native_ui;
mod paths;
mod pipeline;
mod server;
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
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use kinect_freenect::{
    DepthFormat, KinectConfig, KinectStream, KINECT_HEIGHT, KINECT_PIXELS, KINECT_WIDTH,
};
use sand_core::{DepthFilter, GameEngine, MarkerTracker, VirtualSandbox};

use crate::app::{load_all_colormaps, ClientSlot, SharedApp};
use crate::paths::{open_in_browser, user_scores_path, user_settings_path};
use crate::pipeline::run_pipeline_loop;
use crate::server::{bind_with_fallback, run_http_server};
use crate::state::{AppSettings, SourceMode};

fn resolve_dev_web_dir() -> Option<PathBuf> {
    for c in ["app/web", "../app/web", "../../app/web"] {
        let p = PathBuf::from(c);
        if p.join("index.html").exists() {
            return Some(p);
        }
    }
    None
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut preferred_port: u16 = 8080;
    let mut force_mock = false;
    let mut no_browser = false;
    let mut use_browser = false;
    let mut dev_mode = false;
    let mut custom_settings_path: Option<PathBuf> = None;
    let mut custom_scores_path: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--version" | "-V" => {
                println!("magic-sand {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--mock" => force_mock = true,
            "--no-browser" => no_browser = true,
            "--browser" => use_browser = true,
            "--dev" => dev_mode = true,
            "--port" if i + 1 < args.len() => {
                if let Ok(p) = args[i + 1].parse::<u16>() {
                    preferred_port = p;
                }
                i += 1;
            }
            "--settings" if i + 1 < args.len() => {
                custom_settings_path = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--scores" if i + 1 < args.len() => {
                custom_scores_path = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--help" | "-h" => {
                println!(
                    "Magic Sand v{} — Bac à sable topographique en réalité augmentée\n\
                     Options :\n\
                     \x20 --version, -V    Affiche la version\n\
                     \x20 --port <N>       Port HTTP préféré (défaut : 8080)\n\
                     \x20 --mock           Mode bac à sable virtuel (sans Kinect)\n\
                     \x20 --browser        Ouvre dans le navigateur au lieu des fenêtres natives\n\
                     \x20 --no-browser     Mode serveur uniquement (sans fenêtre ni navigateur)\n\
                     \x20 --dev            Charge les fichiers web depuis app/web/\n\
                     \x20 --settings <P>   Chemin du fichier settings.json\n\
                     \x20 --scores <P>     Chemin du fichier des records d'îles",
                    env!("CARGO_PKG_VERSION")
                );
                return;
            }
            _ => {}
        }
        i += 1;
    }

    let settings_path = custom_settings_path.unwrap_or_else(user_settings_path);
    let scores_path = custom_scores_path.unwrap_or_else(|| user_scores_path(&settings_path));
    let mut settings = AppSettings::load_or_default(&settings_path);
    if force_mock {
        settings.source_mode = SourceMode::Virtual;
    }

    let colormaps = load_all_colormaps();
    let filter = DepthFilter::new(KINECT_WIDTH, KINECT_HEIGHT, settings.filter, settings.roi);
    let simulator = VirtualSandbox::new(KINECT_WIDTH, KINECT_HEIGHT);
    let mut game = GameEngine::new();
    game.load_scores(&scores_path);
    let dev_web_dir = if dev_mode { resolve_dev_web_dir() } else { None };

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
    if let Some(ref motor) = kinect_motor_handle {
        motor.set_tilt_degs(settings.kinect_tilt_deg as f64);
    }

    let shutdown = Arc::new(AtomicBool::new(false));
    let shared = Arc::new(Mutex::new(SharedApp {
        settings,
        colormaps,
        filter,
        simulator,
        game,
        aruco_tracker: MarkerTracker::default(),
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
    println!("  Magic Sand v{} est prêt !", env!("CARGO_PKG_VERSION"));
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

    let http_handle = {
        let dir_c = dev_web_dir.clone();
        let shared_c = Arc::clone(&shared);
        let clients_c = Arc::clone(&clients);
        let shutdown_c = Arc::clone(&shutdown);
        thread::Builder::new()
            .name("sand-http".to_string())
            .spawn(move || run_http_server(listener, dir_c, shared_c, clients_c, shutdown_c))
            .expect("Impossible de lancer le serveur HTTP")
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
                println!("Magic Sand v{} arrêté proprement.", env!("CARGO_PKG_VERSION"));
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
