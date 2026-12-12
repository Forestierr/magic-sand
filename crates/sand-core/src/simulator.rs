//! Simulateur de bac à sable virtuel interactif (640×480).
//!
//! Permet de développer, démontrer et découvrir l'application même sans Kinect branchée :
//! l'utilisateur peut creuser des lacs ou élever des montagnes directement à la souris.

/// Bac à sable virtuel interactif produisant une profondeur en mm autour de `base_depth_mm`.
pub struct VirtualSandbox {
    width: u32,
    height: u32,
    base_depth_mm: f32,
    elevation_mm: Vec<f32>,
    depth_u16: Vec<u16>,
    rgb_preview: Vec<u8>,
}

impl VirtualSandbox {
    pub fn new(width: u32, height: u32) -> Self {
        let n = (width * height) as usize;
        let mut sim = Self {
            width,
            height,
            base_depth_mm: 1000.0,
            elevation_mm: vec![0.0; n],
            depth_u16: vec![1000; n],
            rgb_preview: vec![0; n * 3],
        };
        sim.reset_scenic();
        sim
    }

    /// Réinitialise avec un paysage varié (volcan, île, vallée fluviale, lac).
    pub fn reset_scenic(&mut self) {
        let wf = self.width as f32;
        let hf = self.height as f32;
        for y in 0..self.height {
            for x in 0..self.width {
                let nx = (x as f32 / wf) * 2.0 - 1.0;
                let ny = (y as f32 / hf) * 2.0 - 1.0;

                // Montagne principale + cratère
                let d1 = (nx + 0.30).powi(2) + (ny + 0.08).powi(2);
                let mountain = 210.0 * (-d1 * 4.5).exp() - 45.0 * (-d1 * 45.0).exp();

                // Colline secondaire
                let d2 = (nx - 0.38).powi(2) + (ny - 0.18).powi(2);
                let hill = 135.0 * (-d2 * 6.0).exp();

                // Lac / bassin
                let d3 = (nx - 0.18).powi(2) + (ny + 0.32).powi(2);
                let lake = -130.0 * (-d3 * 9.0).exp();

                // Niveau de base légèrement incliné + côtes douces
                let edge_falloff = -80.0 * (nx.powi(4) + ny.powi(4)).min(1.2);

                let elev = (mountain + hill + lake + edge_falloff).clamp(-220.0, 230.0);
                self.elevation_mm[(y * self.width + x) as usize] = elev;
            }
        }
        self.rebuild_buffers();
    }

    /// Aplatit tout le sable à 0 mm (utile pour tester la calibration).
    pub fn flatten(&mut self) {
        self.elevation_mm.fill(0.0);
        self.rebuild_buffers();
    }

    /// Sculpteur interactif : modifie la hauteur autour de `(nx, ny)` dans `[0..1]`.
    pub fn sculpt(&mut self, nx: f32, ny: f32, radius_norm: f32, delta_mm: f32) {
        let cx = nx.clamp(0.0, 1.0) * self.width as f32;
        let cy = ny.clamp(0.0, 1.0) * self.height as f32;
        let r = (radius_norm * self.width as f32).max(6.0);
        let r2 = r * r;

        let x0 = ((cx - r).floor().max(0.0)) as u32;
        let x1 = ((cx + r).ceil().min(self.width as f32 - 1.0)) as u32;
        let y0 = ((cy - r).floor().max(0.0)) as u32;
        let y1 = ((cy + r).ceil().min(self.height as f32 - 1.0)) as u32;

        for y in y0..=y1 {
            let dy = y as f32 - cy;
            let row = (y * self.width) as usize;
            for x in x0..=x1 {
                let dx = x as f32 - cx;
                let dist2 = dx * dx + dy * dy;
                if dist2 < r2 {
                    let w = 0.5 * (1.0 + ((dist2.sqrt() / r) * std::f32::consts::PI).cos());
                    let idx = row + x as usize;
                    self.elevation_mm[idx] = (self.elevation_mm[idx] + delta_mm * w).clamp(-240.0, 240.0);
                }
            }
        }
        self.rebuild_buffers();
    }

    fn rebuild_buffers(&mut self) {
        for y in 0..self.height {
            let row = (y * self.width) as usize;
            for x in 0..self.width {
                let idx = row + x as usize;
                let elev = self.elevation_mm[idx];
                self.depth_u16[idx] = (self.base_depth_mm - elev).clamp(500.0, 1600.0).round() as u16;

                let shade = ((elev + 160.0) / 380.0).clamp(0.0, 1.0);
                let grain = (((x.wrapping_mul(37) ^ y.wrapping_mul(91)) & 15) as f32) - 7.5;
                let base = idx * 3;
                self.rgb_preview[base] = (170.0 + shade * 62.0 + grain).clamp(0.0, 255.0) as u8;
                self.rgb_preview[base + 1] = (150.0 + shade * 55.0 + grain).clamp(0.0, 255.0) as u8;
                self.rgb_preview[base + 2] = (114.0 + shade * 42.0 + grain).clamp(0.0, 255.0) as u8;
            }
        }
    }

    pub fn depth_u16(&self) -> &[u16] {
        &self.depth_u16
    }

    pub fn rgb_preview(&self) -> &[u8] {
        &self.rgb_preview
    }
}
