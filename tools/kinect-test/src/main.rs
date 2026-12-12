mod png_writer;

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
#[cfg(feature = "freenect")]
use std::time::{Duration, Instant};

use kinect_freenect::{
    CapturedPair, DepthFormat, DepthFrame, RgbFrame, KINECT_HEIGHT, KINECT_WIDTH,
};
use sand_core::{colorize_depth_topographic, generate_mock_scene, DepthStats};

struct CliArgs {
    out_dir: PathBuf,
    depth_format: DepthFormat,
    warmup: usize,
    timeout_secs: u64,
    mock: bool,
    verbose: bool,
}

impl Default for CliArgs {
    fn default() -> Self {
        Self {
            out_dir: PathBuf::from("output"),
            depth_format: DepthFormat::RegisteredMm,
            warmup: 10,
            timeout_secs: 10,
            mock: false,
            verbose: false,
        }
    }
}

fn print_help() {
    println!(
        "\
Magic Sand v2 — Outil de test Kinect Xbox 360 (RGB + Profondeur)

UTILISATION :
  cargo run -p kinect-test -- [OPTIONS]

OPTIONS :
  --out <dossier>       Dossier de sortie des PNG (défaut : output)
  --depth-mode <mode>   registered (mm aligné RGB, défaut) | mm | raw11
  --warmup <N>          Images ignorées avant capture pour stabiliser (défaut : 10)
  --timeout <sec>       Délai max d'attente en secondes (défaut : 10)
  --mock                Génère une scène synthétique sans Kinect branchée
  -v, --verbose         Affiche les journaux détaillés de libfreenect
  -h, --help            Affiche cette aide"
    );
}

fn parse_args() -> Result<Option<CliArgs>, String> {
    let mut cfg = CliArgs::default();
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(None);
            }
            "--mock" => cfg.mock = true,
            "-v" | "--verbose" => cfg.verbose = true,
            "--out" => {
                let val = args
                    .next()
                    .ok_or_else(|| "Option --out attend un chemin de dossier.".to_string())?;
                cfg.out_dir = PathBuf::from(val);
            }
            "--depth-mode" => {
                let val = args
                    .next()
                    .ok_or_else(|| "Option --depth-mode attend registered | mm | raw11.".to_string())?;
                cfg.depth_format = match val.as_str() {
                    "registered" => DepthFormat::RegisteredMm,
                    "mm" => DepthFormat::UnregisteredMm,
                    "raw11" => DepthFormat::Raw11Bit,
                    other => {
                        return Err(format!(
                            "Mode de profondeur inconnu '{other}' (attendu : registered, mm ou raw11)."
                        ));
                    }
                };
            }
            "--warmup" => {
                let val = args
                    .next()
                    .ok_or_else(|| "Option --warmup attend un entier.".to_string())?;
                cfg.warmup = val
                    .parse()
                    .map_err(|_| format!("Valeur --warmup invalide : '{val}'."))?;
            }
            "--timeout" => {
                let val = args
                    .next()
                    .ok_or_else(|| "Option --timeout attend un entier (secondes).".to_string())?;
                cfg.timeout_secs = val
                    .parse()
                    .map_err(|_| format!("Valeur --timeout invalide : '{val}'."))?;
            }
            other => return Err(format!("Option inconnue : '{other}' (essayez --help).")),
        }
    }

    Ok(Some(cfg))
}

fn capture_mock(depth_format: DepthFormat) -> CapturedPair {
    let (rgb, depth) = generate_mock_scene(KINECT_WIDTH, KINECT_HEIGHT);
    CapturedPair {
        rgb: RgbFrame {
            width: KINECT_WIDTH,
            height: KINECT_HEIGHT,
            timestamp: 0,
            data: rgb,
        },
        depth: DepthFrame {
            width: KINECT_WIDTH,
            height: KINECT_HEIGHT,
            timestamp: 0,
            format: depth_format,
            data: depth,
        },
    }
}

#[cfg(feature = "freenect")]
fn capture_real(cfg: &CliArgs) -> Result<CapturedPair, String> {
    use kinect_freenect::{device_count, KinectConfig, KinectDevice, LedColor};

    let count = device_count().map_err(|e| e.to_string())?;
    println!("Kinect(s) détectée(s) : {count}");
    if count == 0 {
        return Err(
            "Aucune Kinect détectée. Vérifiez le câble USB ET le bloc d'alimentation secteur 12V."
                .to_string(),
        );
    }

    println!(
        "Ouverture de la Kinect #0 (mode profondeur : {})...",
        cfg.depth_format.label()
    );
    let mut kinect = KinectDevice::open(
        0,
        KinectConfig {
            depth_format: cfg.depth_format,
            enable_motor: true,
            verbose: cfg.verbose,
        },
    )
    .map_err(|e| e.to_string())?;

    println!(
        "Kinect ouverte ! (Moteur/LED : {})",
        if kinect.has_motor() { "actif" } else { "désactivé" }
    );
    let _ = kinect.set_led(LedColor::BlinkGreen);

    println!(
        "Capture en cours ({} images de stabilisation, délai max {}s)...",
        cfg.warmup, cfg.timeout_secs
    );
    let t0 = Instant::now();
    let pair = kinect
        .capture_pair(cfg.warmup, Duration::from_secs(cfg.timeout_secs))
        .map_err(|e| e.to_string())?;
    let elapsed = t0.elapsed();

    let _ = kinect.set_led(LedColor::Green);
    println!("Capture réussie en {:.2} s !", elapsed.as_secs_f32());
    Ok(pair)
}

#[cfg(not(feature = "freenect"))]
fn capture_real(_cfg: &CliArgs) -> Result<CapturedPair, String> {
    Err(
        "Cette compilation a été faite sans la feature 'freenect'. Relancez sans --no-default-features (après ./scripts/setup-linux-fedora.sh) ou utilisez --mock."
            .to_string(),
    )
}

fn run() -> Result<(), String> {
    let Some(cfg) = parse_args()? else {
        return Ok(());
    };

    println!("=== Magic Sand v2 — Test de capture Kinect ===");
    let pair = if cfg.mock {
        println!("Mode simulateur (--mock) : génération d'une scène synthétique 640x480...");
        capture_mock(cfg.depth_format)
    } else {
        capture_real(&cfg)?
    };

    let invalid_max = match pair.depth.format {
        DepthFormat::Raw11Bit => Some(2047),
        _ => None,
    };
    let stats = DepthStats::compute(&pair.depth.data, invalid_max);

    let unit = match pair.depth.format {
        DepthFormat::Raw11Bit => "raw11",
        _ => "mm",
    };

    println!("\n--- Statistiques de la carte de profondeur ---");
    println!(
        "Résolution     : {}x{}",
        pair.depth.width, pair.depth.height
    );
    println!(
        "Pixels valides : {} / {} ({:.1} %)",
        stats.valid_pixels,
        stats.total_pixels,
        stats.valid_ratio * 100.0
    );
    if stats.valid_pixels > 0 {
        println!("Min / Max      : {} {unit} / {} {unit}", stats.min, stats.max);
        println!(
            "P05 / Médiane / P95 : {} / {} / {} {unit}",
            stats.p05, stats.median, stats.p95
        );
    }

    // Colorisation topographique auto-contrastée sur [p05..p95] pour un rendu immédiatement lisible.
    let (vis_min, vis_max) = if stats.p95 > stats.p05 {
        (stats.p05, stats.p95)
    } else {
        (stats.min, stats.max.max(stats.min + 1))
    };
    let depth_color_rgb = colorize_depth_topographic(
        &pair.depth.data,
        vis_min,
        vis_max,
        true,
        invalid_max,
    );

    // Création du dossier de sortie et sauvegarde des 3 PNG.
    fs::create_dir_all(&cfg.out_dir)
        .map_err(|e| format!("Impossible de créer {:?} : {e}", cfg.out_dir))?;

    let rgb_path = cfg.out_dir.join("kinect_rgb.png");
    let depth_color_path = cfg.out_dir.join("kinect_depth_color.png");
    let depth_raw_path = cfg.out_dir.join("kinect_depth_raw16.png");

    png_writer::write_rgb8_png(&rgb_path, pair.rgb.width, pair.rgb.height, &pair.rgb.data)
        .map_err(|e| format!("Erreur écriture {:?} : {e}", rgb_path))?;

    png_writer::write_rgb8_png(
        &depth_color_path,
        pair.depth.width,
        pair.depth.height,
        &depth_color_rgb,
    )
    .map_err(|e| format!("Erreur écriture {:?} : {e}", depth_color_path))?;

    // Pour que le PNG 16 bits soit aussi visible dans un visionneur standard, on garde les valeurs
    // exactes en mm (ou raw11) sans perte : 1000 mm = 1000 sur 65535.
    png_writer::write_gray16_png(
        &depth_raw_path,
        pair.depth.width,
        pair.depth.height,
        &pair.depth.data,
    )
    .map_err(|e| format!("Erreur écriture {:?} : {e}", depth_raw_path))?;

    println!("\n--- Fichiers enregistrés ---");
    println!("  RGB couleur           : {}", rgb_path.display());
    println!("  Profondeur colorisée  : {}", depth_color_path.display());
    println!("  Profondeur brute 16b  : {}", depth_raw_path.display());

    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("\n[ERREUR] {err}");
            ExitCode::FAILURE
        }
    }
}
