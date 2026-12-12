//! Gestion multiplateforme des chemins utilisateur, des ressources embarquées et de l'ouverture navigateur.
//!
//! Permet à l'exécutable `magic-sand` d'être 100 % autonome (un seul binaire embarquant
//! l'interface web + les palettes XML), idéal pour un bundle `.app`/`.dmg` sur macOS.

use std::env;
use std::path::PathBuf;
use std::process::{Command, Stdio};

// Ressources web embarquées directement dans le binaire pour un déploiement 100 % autonome.
const EMBED_INDEX_HTML: &[u8] = include_bytes!("../../../app/web/index.html");
const EMBED_PROJECTOR_HTML: &[u8] = include_bytes!("../../../app/web/projector.html");
const EMBED_STYLE_CSS: &[u8] = include_bytes!("../../../app/web/style.css");
const EMBED_SHADER_JS: &[u8] = include_bytes!("../../../app/web/shader_renderer.js");
const EMBED_APP_JS: &[u8] = include_bytes!("../../../app/web/app.js");
const EMBED_PROJECTOR_JS: &[u8] = include_bytes!("../../../app/web/projector.js");
const EMBED_GAME_OVERLAY_JS: &[u8] = include_bytes!("../../../app/web/game_overlay.js");
const EMBED_LOGO_PNG: &[u8] = include_bytes!("../../../assets/branding/logo-128.png");

// Palettes XML de Magic-Sand-old embarquées dans le binaire.
pub const EMBED_CLASSIC_XML: &str = include_str!("../../../assets/colorMaps/HeightColorMap.xml");
pub const EMBED_SANDY_XML: &str = include_str!("../../../assets/colorMaps/Sandy.xml");

/// Retourne un fichier web embarqué (pour exécution sans dossier externe, ex. dans `Magic Sand.app`).
pub fn embedded_web_file(rel_path: &str) -> Option<(&'static str, &'static [u8])> {
    match rel_path {
        "index.html" => Some(("text/html; charset=utf-8", EMBED_INDEX_HTML)),
        "projector.html" => Some(("text/html; charset=utf-8", EMBED_PROJECTOR_HTML)),
        "style.css" => Some(("text/css; charset=utf-8", EMBED_STYLE_CSS)),
        "shader_renderer.js" => Some(("application/javascript; charset=utf-8", EMBED_SHADER_JS)),
        "app.js" => Some(("application/javascript; charset=utf-8", EMBED_APP_JS)),
        "projector.js" => Some(("application/javascript; charset=utf-8", EMBED_PROJECTOR_JS)),
        "game_overlay.js" => Some(("application/javascript; charset=utf-8", EMBED_GAME_OVERLAY_JS)),
        "logo.png" => Some(("image/png", EMBED_LOGO_PNG)),
        _ => None,
    }
}

/// Chemin de sauvegarde des records des jeux (à côté de `settings.json`).
pub fn user_scores_path(settings_path: &std::path::Path) -> PathBuf {
    settings_path
        .parent()
        .map(|p| p.join("scores.txt"))
        .unwrap_or_else(|| PathBuf::from("scores.txt"))
}

/// Dossier de configuration utilisateur standard selon l'OS (inscriptible même depuis `/Applications`).
/// - macOS   : `~/Library/Application Support/MagicSand/settings.json`
/// - Windows : `%APPDATA%\MagicSand\settings.json`
/// - Linux   : `$XDG_CONFIG_HOME/magic-sand/settings.json` ou `~/.config/magic-sand/settings.json`
pub fn user_settings_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("MagicSand")
                .join("settings.json");
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = env::var("APPDATA") {
            return PathBuf::from(appdata)
                .join("MagicSand")
                .join("settings.json");
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("magic-sand").join("settings.json");
            }
        }
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home)
                .join(".config")
                .join("magic-sand")
                .join("settings.json");
        }
    }

    PathBuf::from("config").join("settings.json")
}

/// Ouvre automatiquement l'URL dans le navigateur par défaut du système.
pub fn open_in_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    #[cfg(target_os = "windows")]
    let _ = Command::new("cmd")
        .args(["/C", "start", "", url])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = Command::new("xdg-open")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}
