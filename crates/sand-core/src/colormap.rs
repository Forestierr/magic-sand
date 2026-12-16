//! Palettes de couleurs topographiques (ColorMaps) compatibles avec les fichiers XML de `Magic-Sand-old`.

use std::fs;
use std::path::Path;

/// Un point clé de couleur associé à une altitude en millimètres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorStop {
    pub height_mm: f32,
    pub rgb: [u8; 3],
}

/// Palette de couleurs nommée, interpolée linéairement entre ses points clés.
#[derive(Debug, Clone)]
pub struct ColorMap {
    pub id: String,
    pub name: String,
    pub stops: Vec<ColorStop>,
}

impl ColorMap {
    /// Parse un fichier XML au format `Magic-Sand-old` (`HeightColorMap.xml`, `Sandy.xml`).
    pub fn from_xml(id: impl Into<String>, name: impl Into<String>, xml: &str) -> Option<Self> {
        let mut stops = Vec::new();
        let mut rest = xml;

        while let Some(start) = rest.find("<key>") {
            let after_start = &rest[start + 5..];
            let end = after_start.find("</key>")?;
            let block = &after_start[..end];
            rest = &after_start[end + 6..];

            let h = extract_tag(block, "height")?.trim().parse::<f32>().ok()?;
            let r = extract_tag(block, "color-r")?.trim().parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
            let g = extract_tag(block, "color-g")?.trim().parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
            let b = extract_tag(block, "color-b")?.trim().parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;

            stops.push(ColorStop {
                height_mm: h,
                rgb: [r, g, b],
            });
        }

        if stops.len() < 2 {
            return None;
        }
        stops.sort_by(|a, b| a.height_mm.total_cmp(&b.height_mm));
        Some(Self {
            id: id.into(),
            name: name.into(),
            stops,
        })
    }

    /// Charge une palette depuis un fichier XML sur disque.
    pub fn load_xml_file(id: impl Into<String>, name: impl Into<String>, path: &Path) -> Option<Self> {
        let content = fs::read_to_string(path).ok()?;
        Self::from_xml(id, name, &content)
    }

    /// Échantillonne la couleur RGB à une altitude donnée (en mm).
    pub fn sample(&self, height_mm: f32) -> [u8; 3] {
        if self.stops.is_empty() {
            return [128, 128, 128];
        }
        if height_mm <= self.stops[0].height_mm {
            return self.stops[0].rgb;
        }
        let last = self.stops[self.stops.len() - 1];
        if height_mm >= last.height_mm {
            return last.rgb;
        }
        for w in self.stops.windows(2) {
            let a = w[0];
            let b = w[1];
            if height_mm <= b.height_mm {
                let span = (b.height_mm - a.height_mm).max(f32::EPSILON);
                let t = ((height_mm - a.height_mm) / span).clamp(0.0, 1.0);
                return [
                    (a.rgb[0] as f32 + (b.rgb[0] as f32 - a.rgb[0] as f32) * t).round() as u8,
                    (a.rgb[1] as f32 + (b.rgb[1] as f32 - a.rgb[1] as f32) * t).round() as u8,
                    (a.rgb[2] as f32 + (b.rgb[2] as f32 - a.rgb[2] as f32) * t).round() as u8,
                ];
            }
        }
        last.rgb
    }

    /// Génère une table LUT 1D de `size` texels RGBA sur `[min_mm..max_mm]` pour le shader WebGL2.
    pub fn build_lut_rgba(&self, size: usize, min_mm: f32, max_mm: f32) -> Vec<u8> {
        let mut lut = Vec::with_capacity(size * 4);
        let denom = (size.saturating_sub(1)).max(1) as f32;
        for i in 0..size {
            let t = i as f32 / denom;
            let h = min_mm + t * (max_mm - min_mm);
            let [r, g, b] = self.sample(h);
            lut.extend_from_slice(&[r, g, b, 255]);
        }
        lut
    }
}

fn extract_tag<'a>(src: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = src.find(&open)? + open.len();
    let end = src[start..].find(&close)? + start;
    Some(&src[start..end])
}

/// Retourne toutes les palettes intégrées (incluant celles de `Magic-Sand-old` + thèmes classe).
pub fn builtin_colormaps(assets_dir: Option<&Path>) -> Vec<ColorMap> {
    let mut maps = Vec::new();

    // 1. Topographie classique (Magic-Sand-old HeightColorMap.xml)
    let classic = assets_dir
        .and_then(|d| ColorMap::load_xml_file("classic", "Topographie (Magic-Sand)", &d.join("colorMaps/HeightColorMap.xml")))
        .unwrap_or_else(default_classic_colormap);
    maps.push(classic);

    // 2. Sandy (Magic-Sand-old Sandy.xml)
    if let Some(sandy) = assets_dir
        .and_then(|d| ColorMap::load_xml_file("sandy", "Sable naturel (Sandy)", &d.join("colorMaps/Sandy.xml")))
    {
        maps.push(sandy);
    }

    // 3. Thème Volcan & Lave
    maps.push(ColorMap {
        id: "volcano".to_string(),
        name: "Volcan & Lave".to_string(),
        stops: vec![
            ColorStop { height_mm: -200.0, rgb: [18, 4, 8] },
            ColorStop { height_mm: -40.0, rgb: [90, 12, 8] },
            ColorStop { height_mm: -2.0, rgb: [215, 58, 12] },
            ColorStop { height_mm: 0.0, rgb: [255, 165, 20] },
            ColorStop { height_mm: 12.0, rgb: [42, 34, 34] },
            ColorStop { height_mm: 70.0, rgb: [82, 68, 62] },
            ColorStop { height_mm: 140.0, rgb: [148, 134, 128] },
            ColorStop { height_mm: 210.0, rgb: [240, 236, 232] },
        ],
    });

    // 4. Thème Banquise / Arctique
    maps.push(ColorMap {
        id: "arctic".to_string(),
        name: "Banquise & Océan".to_string(),
        stops: vec![
            ColorStop { height_mm: -200.0, rgb: [4, 18, 56] },
            ColorStop { height_mm: -60.0, rgb: [12, 64, 132] },
            ColorStop { height_mm: -2.0, rgb: [46, 152, 204] },
            ColorStop { height_mm: 0.0, rgb: [170, 232, 248] },
            ColorStop { height_mm: 35.0, rgb: [212, 244, 255] },
            ColorStop { height_mm: 110.0, rgb: [236, 248, 255] },
            ColorStop { height_mm: 200.0, rgb: [255, 255, 255] },
        ],
    });

    // 5. Thème Monde Vivant (océan, plage, plaines, forêts, roche, sommets enneigés + villages/routes/trafic)
    maps.push(ColorMap {
        id: "living_world".to_string(),
        name: "Monde Vivant".to_string(),
        stops: vec![
            ColorStop { height_mm: -200.0, rgb: [10, 42, 92] },
            ColorStop { height_mm: -75.0, rgb: [18, 86, 148] },
            ColorStop { height_mm: -14.0, rgb: [42, 158, 186] },
            ColorStop { height_mm: -1.5, rgb: [165, 222, 232] },
            ColorStop { height_mm: 0.0, rgb: [226, 206, 150] },
            ColorStop { height_mm: 9.0, rgb: [176, 188, 108] },
            ColorStop { height_mm: 24.0, rgb: [106, 162, 74] },
            ColorStop { height_mm: 58.0, rgb: [56, 114, 52] },
            ColorStop { height_mm: 96.0, rgb: [78, 102, 62] },
            ColorStop { height_mm: 128.0, rgb: [122, 118, 110] },
            ColorStop { height_mm: 162.0, rgb: [168, 164, 160] },
            ColorStop { height_mm: 185.0, rgb: [232, 238, 246] },
            ColorStop { height_mm: 220.0, rgb: [255, 255, 255] },
        ],
    });

    maps
}

fn default_classic_colormap() -> ColorMap {
    ColorMap {
        id: "classic".to_string(),
        name: "Topographie (Magic-Sand)".to_string(),
        stops: vec![
            ColorStop { height_mm: -220.0, rgb: [0, 0, 0] },
            ColorStop { height_mm: -200.0, rgb: [0, 0, 80] },
            ColorStop { height_mm: -170.0, rgb: [0, 30, 100] },
            ColorStop { height_mm: -150.0, rgb: [0, 50, 102] },
            ColorStop { height_mm: -125.0, rgb: [19, 108, 160] },
            ColorStop { height_mm: -7.5, rgb: [24, 140, 205] },
            ColorStop { height_mm: -2.5, rgb: [135, 206, 250] },
            ColorStop { height_mm: -0.5, rgb: [176, 226, 255] },
            ColorStop { height_mm: 0.0, rgb: [0, 97, 71] },
            ColorStop { height_mm: 2.5, rgb: [16, 122, 47] },
            ColorStop { height_mm: 25.0, rgb: [232, 215, 125] },
            ColorStop { height_mm: 60.0, rgb: [161, 67, 0] },
            ColorStop { height_mm: 90.0, rgb: [130, 30, 30] },
            ColorStop { height_mm: 140.0, rgb: [161, 161, 161] },
            ColorStop { height_mm: 200.0, rgb: [206, 206, 206] },
            ColorStop { height_mm: 220.0, rgb: [255, 255, 255] },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_magic_sand_xml_colormap() {
        let xml = r#"
        <keys>
            <key><height>-100.0</height><color-r>0</color-r><color-g>0</color-g><color-b>200</color-b></key>
            <key><height>0.0</height><color-r>0</color-r><color-g>180</color-g><color-b>0</color-b></key>
            <key><height>100.0</height><color-r>255</color-r><color-g>255</color-g><color-b>255</color-b></key>
        </keys>"#;
        let cm = ColorMap::from_xml("test", "Test", xml).expect("parse xml");
        assert_eq!(cm.stops.len(), 3);
        assert_eq!(cm.sample(-100.0), [0, 0, 200]);
        assert_eq!(cm.sample(0.0), [0, 180, 0]);
        assert_eq!(cm.sample(50.0), [128, 218, 128]);
    }
}
