//! État applicatif, persistance des réglages (`settings.json`) et protocole JSON.

use std::fs;
use std::path::Path;

use kinect_freenect::{KINECT_HEIGHT, KINECT_WIDTH};
use sand_core::{BasePlane, ColorMap, FilterConfig, QuadCorners, Roi};

/// Source de profondeur active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceMode {
    /// Utilise la Kinect si elle est connectée, sinon bascule sur le bac virtuel.
    Auto,
    /// Force l'utilisation de la Kinect réelle.
    Kinect,
    /// Force l'utilisation du bac à sable virtuel interactif.
    Virtual,
}

impl SourceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Kinect => "kinect",
            Self::Virtual => "virtual",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Self::Auto),
            "kinect" => Some(Self::Kinect),
            "virtual" => Some(Self::Virtual),
            _ => None,
        }
    }
}

/// Mode d'affichage de la fenêtre projecteur (reprend Setup/Run + Pause classe + Mire + Cibles auto).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectorMode {
    /// Projection topographique temps réel (équivalent Run de Magic-Sand-old).
    Topo,
    /// Écran blanc uni (équivalent Setup de Magic-Sand-old pour positionner le projecteur).
    SetupWhite,
    /// Écran noir (pause en classe pour capter l'attention des élèves).
    PauseBlack,
    /// Mire de cadrage avec coins ajustables à la souris sur le projecteur.
    CalibrationGrid,
    /// Écran noir de référence pendant la calibration automatique par cibles.
    CalibDark,
    /// Cible lumineuse 0..3 (TL, TR, BR, BL) pendant la calibration automatique.
    CalibSpot0,
    CalibSpot1,
    CalibSpot2,
    CalibSpot3,
}

impl ProjectorMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Topo => "topo",
            Self::SetupWhite => "setup_white",
            Self::PauseBlack => "pause_black",
            Self::CalibrationGrid => "calibration_grid",
            Self::CalibDark => "calib_dark",
            Self::CalibSpot0 => "calib_spot_0",
            Self::CalibSpot1 => "calib_spot_1",
            Self::CalibSpot2 => "calib_spot_2",
            Self::CalibSpot3 => "calib_spot_3",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "topo" => Some(Self::Topo),
            "setup_white" => Some(Self::SetupWhite),
            "pause_black" => Some(Self::PauseBlack),
            "calibration_grid" => Some(Self::CalibrationGrid),
            "calib_dark" => Some(Self::CalibDark),
            "calib_spot_0" => Some(Self::CalibSpot0),
            "calib_spot_1" => Some(Self::CalibSpot1),
            "calib_spot_2" => Some(Self::CalibSpot2),
            "calib_spot_3" => Some(Self::CalibSpot3),
            _ => None,
        }
    }

    pub fn is_auto_calib(self) -> bool {
        matches!(
            self,
            Self::CalibDark
                | Self::CalibSpot0
                | Self::CalibSpot1
                | Self::CalibSpot2
                | Self::CalibSpot3
        )
    }
}

/// Tous les réglages persistants de Magic Sand v2.
#[derive(Debug, Clone)]
pub struct AppSettings {
    pub source_mode: SourceMode,
    pub projector_mode: ProjectorMode,
    pub colormap_id: String,
    pub sea_level_mm: f32,
    pub elevation_min_mm: f32,
    pub elevation_max_mm: f32,
    pub draw_contours: bool,
    pub contour_interval_mm: f32,
    pub hillshade: bool,
    pub show_roi_on_projector: bool,
    pub roi: Roi,
    pub base_plane: BasePlane,
    pub quad: QuadCorners,
    pub filter: FilterConfig,
    pub kinect_tilt_deg: f32,
    pub aruco_enabled: bool,
    pub aruco_rgb_offset_x: f32,
    pub aruco_rgb_offset_y: f32,
    pub aruco_projector_pad: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            source_mode: SourceMode::Auto,
            projector_mode: ProjectorMode::Topo,
            colormap_id: "classic".to_string(),
            sea_level_mm: 0.0,
            elevation_min_mm: -220.0,
            elevation_max_mm: 220.0,
            draw_contours: true,
            contour_interval_mm: 20.0,
            hillshade: true,
            show_roi_on_projector: false,
            roi: Roi::full(KINECT_WIDTH, KINECT_HEIGHT),
            base_plane: BasePlane::default(),
            quad: QuadCorners::default(),
            filter: FilterConfig::default(),
            kinect_tilt_deg: 0.0,
            aruco_enabled: true,
            aruco_rgb_offset_x: 0.0,
            aruco_rgb_offset_y: 0.0,
            aruco_projector_pad: true,
        }
    }
}

impl AppSettings {
    /// Charge les réglages depuis `path` s'il existe, sinon retourne les valeurs par défaut.
    pub fn load_or_default(path: &Path) -> Self {
        let mut s = Self::default();
        if let Ok(content) = fs::read_to_string(path) {
            s.apply_kv_json(&content);
        }
        // Ne jamais redémarrer bloqué sur une cible de calibration temporaire.
        if s.projector_mode.is_auto_calib() {
            s.projector_mode = ProjectorMode::Topo;
        }
        // Migration de l'ancien thème "mars" vers "living_world"
        if s.colormap_id == "mars" {
            s.colormap_id = "living_world".to_string();
        }
        s
    }

    /// Sauvegarde atomique des réglages au format JSON lisible (`.tmp` → `rename`, anti-corruption).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut to_save = self.clone();
        if to_save.projector_mode.is_auto_calib() {
            to_save.projector_mode = ProjectorMode::Topo;
        }
        let content = to_save.to_json_pretty();
        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, content.as_bytes())?;
        if fs::rename(&tmp_path, path).is_err() {
            // Fallback Windows si le fichier destination existe déjà
            fs::write(path, content.as_bytes())?;
            let _ = fs::remove_file(&tmp_path);
        }
        Ok(())
    }

    pub fn to_json_pretty(&self) -> String {
        format!(
            "{{\n\
  \"source_mode\": \"{}\",\n\
  \"projector_mode\": \"{}\",\n\
  \"colormap_id\": \"{}\",\n\
  \"sea_level_mm\": {:.2},\n\
  \"elevation_min_mm\": {:.2},\n\
  \"elevation_max_mm\": {:.2},\n\
  \"draw_contours\": {},\n\
  \"contour_interval_mm\": {:.2},\n\
  \"hillshade\": {},\n\
  \"show_roi_on_projector\": {},\n\
  \"roi_x\": {},\n\
  \"roi_y\": {},\n\
  \"roi_w\": {},\n\
  \"roi_h\": {},\n\
  \"plane_slope_x\": {:.6},\n\
  \"plane_slope_y\": {:.6},\n\
  \"plane_intercept_mm\": {:.3},\n\
  \"plane_calibrated\": {},\n\
  \"quad_tl_x\": {:.5},\n\
  \"quad_tl_y\": {:.5},\n\
  \"quad_tr_x\": {:.5},\n\
  \"quad_tr_y\": {:.5},\n\
  \"quad_br_x\": {:.5},\n\
  \"quad_br_y\": {:.5},\n\
  \"quad_bl_x\": {:.5},\n\
  \"quad_bl_y\": {:.5},\n\
  \"flip_x\": {},\n\
  \"flip_y\": {},\n\
  \"num_averaging_slots\": {},\n\
  \"spatial_filtering\": {},\n\
  \"follow_big_changes\": {},\n\
  \"inpaint_outliers\": {},\n\
  \"full_frame_filtering\": {},\n\
  \"ceiling_depth_mm\": {:.1},\n\
  \"hysteresis_mm\": {:.2},\n\
  \"kinect_tilt_deg\": {:.1},\n\
  \"aruco_enabled\": {},\n\
  \"aruco_rgb_offset_x\": {:.1},\n\
  \"aruco_rgb_offset_y\": {:.1},\n\
  \"aruco_projector_pad\": {}\n\
}}\n",
            self.source_mode.as_str(),
            self.projector_mode.as_str(),
            escape_json(&self.colormap_id),
            self.sea_level_mm,
            self.elevation_min_mm,
            self.elevation_max_mm,
            self.draw_contours,
            self.contour_interval_mm,
            self.hillshade,
            self.show_roi_on_projector,
            self.roi.x,
            self.roi.y,
            self.roi.width,
            self.roi.height,
            self.base_plane.slope_x,
            self.base_plane.slope_y,
            self.base_plane.intercept_mm,
            self.base_plane.calibrated,
            self.quad.tl[0],
            self.quad.tl[1],
            self.quad.tr[0],
            self.quad.tr[1],
            self.quad.br[0],
            self.quad.br[1],
            self.quad.bl[0],
            self.quad.bl[1],
            self.quad.flip_x,
            self.quad.flip_y,
            self.filter.num_averaging_slots,
            self.filter.spatial_filtering,
            self.filter.follow_big_changes,
            self.filter.inpaint_outliers,
            self.filter.full_frame_filtering,
            self.filter.ceiling_depth_mm,
            self.filter.hysteresis_mm,
            self.kinect_tilt_deg,
            self.aruco_enabled,
            self.aruco_rgb_offset_x,
            self.aruco_rgb_offset_y,
            self.aruco_projector_pad,
        )
    }

    /// Met à jour les champs présents dans un objet JSON plat (clé -> valeur).
    pub fn apply_kv_json(&mut self, json: &str) {
        if let Some(v) = json_str(json, "source_mode").and_then(|s| SourceMode::parse(&s)) {
            self.source_mode = v;
        }
        if let Some(v) = json_str(json, "projector_mode").and_then(|s| ProjectorMode::parse(&s)) {
            self.projector_mode = v;
        }
        if let Some(v) = json_str(json, "colormap_id") {
            self.colormap_id = v;
        }
        if let Some(v) = json_f32(json, "sea_level_mm") {
            self.sea_level_mm = v.clamp(-300.0, 300.0);
        }
        if let Some(v) = json_f32(json, "elevation_min_mm") {
            self.elevation_min_mm = v.clamp(-500.0, -10.0);
        }
        if let Some(v) = json_f32(json, "elevation_max_mm") {
            self.elevation_max_mm = v.clamp(10.0, 500.0);
        }
        if let Some(v) = json_bool(json, "draw_contours") {
            self.draw_contours = v;
        }
        if let Some(v) = json_f32(json, "contour_interval_mm") {
            self.contour_interval_mm = v.clamp(5.0, 100.0);
        }
        if let Some(v) = json_bool(json, "hillshade") {
            self.hillshade = v;
        }
        if let Some(v) = json_bool(json, "show_roi_on_projector") {
            self.show_roi_on_projector = v;
        }

        let mut roi = self.roi;
        let mut roi_changed = false;
        if let Some(v) = json_f32(json, "roi_x") {
            roi.x = v.max(0.0) as u32;
            roi_changed = true;
        }
        if let Some(v) = json_f32(json, "roi_y") {
            roi.y = v.max(0.0) as u32;
            roi_changed = true;
        }
        if let Some(v) = json_f32(json, "roi_w") {
            roi.width = v.max(16.0) as u32;
            roi_changed = true;
        }
        if let Some(v) = json_f32(json, "roi_h") {
            roi.height = v.max(16.0) as u32;
            roi_changed = true;
        }
        if roi_changed {
            self.roi = roi.clamped(KINECT_WIDTH, KINECT_HEIGHT);
        }

        if let Some(v) = json_f32(json, "plane_slope_x") {
            self.base_plane.slope_x = v;
        }
        if let Some(v) = json_f32(json, "plane_slope_y") {
            self.base_plane.slope_y = v;
        }
        if let Some(v) = json_f32(json, "plane_intercept_mm") {
            self.base_plane.intercept_mm = v;
        }
        if let Some(v) = json_bool(json, "plane_calibrated") {
            self.base_plane.calibrated = v;
        }

        if let Some(v) = json_f32(json, "quad_tl_x") {
            self.quad.tl[0] = v.clamp(-0.3, 1.3);
        }
        if let Some(v) = json_f32(json, "quad_tl_y") {
            self.quad.tl[1] = v.clamp(-0.3, 1.3);
        }
        if let Some(v) = json_f32(json, "quad_tr_x") {
            self.quad.tr[0] = v.clamp(-0.3, 1.3);
        }
        if let Some(v) = json_f32(json, "quad_tr_y") {
            self.quad.tr[1] = v.clamp(-0.3, 1.3);
        }
        if let Some(v) = json_f32(json, "quad_br_x") {
            self.quad.br[0] = v.clamp(-0.3, 1.3);
        }
        if let Some(v) = json_f32(json, "quad_br_y") {
            self.quad.br[1] = v.clamp(-0.3, 1.3);
        }
        if let Some(v) = json_f32(json, "quad_bl_x") {
            self.quad.bl[0] = v.clamp(-0.3, 1.3);
        }
        if let Some(v) = json_f32(json, "quad_bl_y") {
            self.quad.bl[1] = v.clamp(-0.3, 1.3);
        }
        if let Some(v) = json_bool(json, "flip_x") {
            self.quad.flip_x = v;
        }
        if let Some(v) = json_bool(json, "flip_y") {
            self.quad.flip_y = v;
        }

        if let Some(v) = json_f32(json, "num_averaging_slots") {
            self.filter.num_averaging_slots = (v.round() as usize).clamp(1, 40);
        }
        if let Some(v) = json_bool(json, "spatial_filtering") {
            self.filter.spatial_filtering = v;
        }
        if let Some(v) = json_bool(json, "follow_big_changes") {
            self.filter.follow_big_changes = v;
        }
        if let Some(v) = json_bool(json, "inpaint_outliers") {
            self.filter.inpaint_outliers = v;
        }
        if let Some(v) = json_bool(json, "full_frame_filtering") {
            self.filter.full_frame_filtering = v;
        }
        if let Some(v) = json_f32(json, "ceiling_depth_mm") {
            self.filter.ceiling_depth_mm = v.clamp(0.0, 2000.0);
        }
        if let Some(v) = json_f32(json, "hysteresis_mm") {
            self.filter.hysteresis_mm = v.clamp(0.0, 10.0);
        }
        if let Some(v) = json_f32(json, "kinect_tilt_deg") {
            self.kinect_tilt_deg = v.clamp(-27.0, 27.0);
        }
        if let Some(v) = json_bool(json, "aruco_enabled") {
            self.aruco_enabled = v;
        }
        if let Some(v) = json_f32(json, "aruco_rgb_offset_x") {
            self.aruco_rgb_offset_x = v.clamp(-50.0, 50.0);
        }
        if let Some(v) = json_f32(json, "aruco_rgb_offset_y") {
            self.aruco_rgb_offset_y = v.clamp(-50.0, 50.0);
        }
        if let Some(v) = json_bool(json, "aruco_projector_pad") {
            self.aruco_projector_pad = v;
        }
    }
}

/// Construit le message JSON complet d'état envoyé aux clients WebSocket (contrôle + projecteur).
#[allow(clippy::too_many_arguments)]
pub fn build_state_message(
    settings: &AppSettings,
    colormaps: &[ColorMap],
    kinect_status: &str,
    kinect_connected: bool,
    kinect_motor: bool,
    kinect_fps: f32,
    using_virtual: bool,
    projector_clients: usize,
    auto_calib_status: Option<&str>,
    notice: Option<&str>,
) -> String {
    let active_cm = colormaps
        .iter()
        .find(|c| c.id == settings.colormap_id)
        .unwrap_or(&colormaps[0]);

    let lut = active_cm.build_lut_rgba(
        256,
        settings.elevation_min_mm,
        settings.elevation_max_mm,
    );

    let mut lut_str = String::with_capacity(lut.len() * 4);
    lut_str.push('[');
    for (i, b) in lut.iter().enumerate() {
        if i > 0 {
            lut_str.push(',');
        }
        lut_str.push_str(&b.to_string());
    }
    lut_str.push(']');

    let mut maps_json = String::from("[");
    for (i, cm) in colormaps.iter().enumerate() {
        if i > 0 {
            maps_json.push(',');
        }
        let mut grad = String::from("[");
        for s in 0..8 {
            if s > 0 {
                grad.push(',');
            }
            let h = settings.elevation_min_mm
                + (s as f32 / 7.0) * (settings.elevation_max_mm - settings.elevation_min_mm);
            let [r, g, b] = cm.sample(h);
            grad.push_str(&format!("\"rgb({r},{g},{b})\""));
        }
        grad.push(']');
        maps_json.push_str(&format!(
            "{{\"id\":\"{}\",\"name\":\"{}\",\"preview\":{}}}",
            escape_json(&cm.id),
            escape_json(&cm.name),
            grad
        ));
    }
    maps_json.push(']');

    let notice_json = match notice {
        Some(msg) => format!("\"{}\"", escape_json(msg)),
        None => "null".to_string(),
    };
    let calib_status_json = match auto_calib_status {
        Some(msg) => format!("\"{}\"", escape_json(msg)),
        None => "null".to_string(),
    };

    let islands_json = sand_core::GameEngine::islands_catalog_json();

    format!(
        "{{\"type\":\"state\",\"kinect_status\":\"{}\",\"kinect_connected\":{},\"kinect_motor\":{},\"kinect_fps\":{:.1},\"using_virtual\":{},\"projector_clients\":{},\"auto_calib_status\":{},\"notice\":{},\"settings\":{},\"colormaps\":{},\"islands\":{},\"lut\":{}}}",
        escape_json(kinect_status),
        kinect_connected,
        kinect_motor,
        kinect_fps,
        using_virtual,
        projector_clients,
        calib_status_json,
        notice_json,
        settings.to_json_pretty().replace('\n', ""),
        maps_json,
        islands_json,
        lut_str
    )
}

// --- Helpers JSON plats minimalistes (zéro dépendance externe) ---

pub fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

fn find_key_value_slice<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let mut search_from = 0usize;
    while let Some(rel) = json[search_from..].find(&needle) {
        let pos = search_from + rel + needle.len();
        let rest = json[pos..].trim_start();
        if let Some(after_colon) = rest.strip_prefix(':') {
            return Some(after_colon.trim_start());
        }
        search_from = pos;
    }
    None
}

pub fn json_str(json: &str, key: &str) -> Option<String> {
    let val = find_key_value_slice(json, key)?;
    let rest = val.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(esc) = chars.next() {
                    out.push(esc);
                }
            }
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None
}

pub fn json_f32(json: &str, key: &str) -> Option<f32> {
    let val = find_key_value_slice(json, key)?;
    let end = val
        .find(|c: char| !matches!(c, '0'..='9' | '-' | '+' | '.' | 'e' | 'E'))
        .unwrap_or(val.len());
    val[..end].parse::<f32>().ok()
}

pub fn json_bool(json: &str, key: &str) -> Option<bool> {
    let val = find_key_value_slice(json, key)?;
    if val.starts_with("true") {
        Some(true)
    } else if val.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_json() {
        let s = AppSettings {
            sea_level_mm: 42.5,
            draw_contours: false,
            colormap_id: "volcano".to_string(),
            roi: Roi {
                x: 50,
                y: 40,
                width: 500,
                height: 360,
            },
            aruco_enabled: false,
            aruco_rgb_offset_x: -6.0,
            aruco_rgb_offset_y: 4.0,
            aruco_projector_pad: false,
            ..AppSettings::default()
        };
        let txt = s.to_json_pretty();
        let mut s2 = AppSettings::default();
        s2.apply_kv_json(&txt);
        assert!((s2.sea_level_mm - 42.5).abs() < 0.01);
        assert!(!s2.draw_contours);
        assert_eq!(s2.colormap_id, "volcano");
        assert_eq!(s2.roi, s.roi);
        assert!(!s2.aruco_enabled);
        assert!((s2.aruco_rgb_offset_x + 6.0).abs() < 0.01);
        assert!((s2.aruco_rgb_offset_y - 4.0).abs() < 0.01);
        assert!(!s2.aruco_projector_pad);
    }
}
