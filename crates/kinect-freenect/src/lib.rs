//! Wrapper Rust sûr et ergonomique autour de `libfreenect` pour la Kinect Xbox 360.

pub mod error;
#[cfg(feature = "freenect")]
mod ffi;
pub mod stream;

pub use error::KinectError;
pub use stream::{KinectMotorHandle, KinectStream, StreamSnapshot, StreamStatus};

/// Largeur standard des flux VGA de la Kinect Xbox 360.
pub const KINECT_WIDTH: u32 = 640;
/// Hauteur standard des flux VGA de la Kinect Xbox 360.
pub const KINECT_HEIGHT: u32 = 480;
/// Nombre total de pixels par image VGA.
pub const KINECT_PIXELS: usize = (KINECT_WIDTH * KINECT_HEIGHT) as usize;

/// Format de mesure du capteur de profondeur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepthFormat {
    /// Profondeur en millimètres, alignée pixel-à-pixel sur la caméra RGB (recommandé).
    RegisteredMm,
    /// Profondeur en millimètres non alignée sur l'image RGB.
    UnregisteredMm,
    /// Valeurs brutes de disparité sur 11 bits (0..2047).
    Raw11Bit,
}

impl DepthFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::RegisteredMm => "registered (mm aligné RGB)",
            Self::UnregisteredMm => "mm (brut non aligné)",
            Self::Raw11Bit => "raw11 (disparité 11 bits)",
        }
    }
}

/// Couleur / état de la LED en façade de la Kinect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedColor {
    Off,
    Green,
    Red,
    Yellow,
    BlinkGreen,
    BlinkRedYellow,
}

/// Configuration d'ouverture de la Kinect.
#[derive(Debug, Clone, Copy)]
pub struct KinectConfig {
    pub depth_format: DepthFormat,
    /// Tente d'ouvrir le moteur (LED/inclinaison) en plus de la caméra.
    /// En cas d'échec (ex. modèle 1473 sans firmware), bascule automatiquement sur caméra seule.
    pub enable_motor: bool,
    /// Active les journaux détaillés de libfreenect (utile pour le diagnostic USB).
    pub verbose: bool,
}

impl Default for KinectConfig {
    fn default() -> Self {
        Self {
            depth_format: DepthFormat::RegisteredMm,
            enable_motor: true,
            verbose: false,
        }
    }
}

/// Image couleur RGB 8 bits par canal (`width * height * 3` octets).
#[derive(Debug, Clone)]
pub struct RgbFrame {
    pub width: u32,
    pub height: u32,
    pub timestamp: u32,
    pub data: Vec<u8>,
}

/// Image de profondeur (`width * height` valeurs `u16`).
/// En mode `RegisteredMm` / `UnregisteredMm`, `0` indique un pixel invalide / hors portée.
#[derive(Debug, Clone)]
pub struct DepthFrame {
    pub width: u32,
    pub height: u32,
    pub timestamp: u32,
    pub format: DepthFormat,
    pub data: Vec<u16>,
}

/// Paire synchronisée (RGB + Profondeur) capturée depuis la Kinect.
#[derive(Debug, Clone)]
pub struct CapturedPair {
    pub rgb: RgbFrame,
    pub depth: DepthFrame,
}

/// Retourne le nombre de Kinects Xbox 360 actuellement détectées sur le bus USB.
pub fn device_count() -> Result<usize, KinectError> {
    #[cfg(not(feature = "freenect"))]
    {
        Err(KinectError::FreenectDisabled)
    }

    #[cfg(feature = "freenect")]
    {
        let mut ctx: *mut ffi::freenect_context = std::ptr::null_mut();
        let rc = unsafe { ffi::freenect_init(&mut ctx, std::ptr::null_mut()) };
        if rc < 0 || ctx.is_null() {
            return Err(KinectError::InitFailed(rc));
        }
        unsafe {
            ffi::freenect_set_log_level(ctx, ffi::FREENECT_LOG_WARNING);
        }
        let count = unsafe { ffi::freenect_num_devices(ctx) };
        unsafe {
            ffi::freenect_shutdown(ctx);
        }
        if count < 0 {
            return Err(KinectError::InitFailed(count));
        }
        Ok(count as usize)
    }
}

#[cfg(feature = "freenect")]
pub(crate) struct CallbackState {
    pub(crate) rgb_buf: Vec<u8>,
    pub(crate) rgb_timestamp: u32,
    pub(crate) rgb_count: usize,
    pub(crate) depth_buf: Vec<u16>,
    pub(crate) depth_timestamp: u32,
    pub(crate) depth_count: usize,
}

#[cfg(feature = "freenect")]
unsafe extern "C" fn video_callback(
    dev: *mut ffi::freenect_device,
    video: *mut std::ffi::c_void,
    timestamp: u32,
) {
    if dev.is_null() || video.is_null() {
        return;
    }
    let user = ffi::freenect_get_user(dev) as *mut CallbackState;
    if user.is_null() {
        return;
    }
    let state = &mut *user;
    let src = std::slice::from_raw_parts(video as *const u8, KINECT_PIXELS * 3);
    state.rgb_buf.copy_from_slice(src);
    state.rgb_timestamp = timestamp;
    state.rgb_count = state.rgb_count.saturating_add(1);
}

#[cfg(feature = "freenect")]
unsafe extern "C" fn depth_callback(
    dev: *mut ffi::freenect_device,
    depth: *mut std::ffi::c_void,
    timestamp: u32,
) {
    if dev.is_null() || depth.is_null() {
        return;
    }
    let user = ffi::freenect_get_user(dev) as *mut CallbackState;
    if user.is_null() {
        return;
    }
    let state = &mut *user;
    let src = std::slice::from_raw_parts(depth as *const u16, KINECT_PIXELS);
    state.depth_buf.copy_from_slice(src);
    state.depth_timestamp = timestamp;
    state.depth_count = state.depth_count.saturating_add(1);
}

/// Connexion active vers une Kinect Xbox 360.
#[cfg(feature = "freenect")]
pub struct KinectDevice {
    pub(crate) ctx: *mut ffi::freenect_context,
    dev: *mut ffi::freenect_device,
    pub(crate) state: *mut CallbackState,
    config: KinectConfig,
    motor_enabled: bool,
    streaming: bool,
}

#[cfg(feature = "freenect")]
impl KinectDevice {
    /// Ouvre la Kinect à l'index donné (0 pour la première Kinect branchée).
    pub fn open(index: usize, config: KinectConfig) -> Result<Self, KinectError> {
        let mut ctx: *mut ffi::freenect_context = std::ptr::null_mut();
        let rc = unsafe { ffi::freenect_init(&mut ctx, std::ptr::null_mut()) };
        if rc < 0 || ctx.is_null() {
            return Err(KinectError::InitFailed(rc));
        }

        unsafe {
            let level = if config.verbose {
                ffi::FREENECT_LOG_DEBUG
            } else {
                ffi::FREENECT_LOG_WARNING
            };
            ffi::freenect_set_log_level(ctx, level);
        }

        let available = unsafe { ffi::freenect_num_devices(ctx) };
        if available <= 0 {
            unsafe {
                ffi::freenect_shutdown(ctx);
            }
            return Err(KinectError::NoDeviceFound);
        }
        if index >= available as usize {
            unsafe {
                ffi::freenect_shutdown(ctx);
            }
            return Err(KinectError::InvalidDeviceIndex {
                requested: index,
                available: available as usize,
            });
        }

        // Ouvre caméra + moteur si demandé, avec repli sur caméra seule (compatibilité 1473).
        let mut dev: *mut ffi::freenect_device = std::ptr::null_mut();
        let mut motor_enabled = false;
        let open_rc = if config.enable_motor {
            unsafe {
                ffi::freenect_select_subdevices(
                    ctx,
                    ffi::FREENECT_DEVICE_CAMERA | ffi::FREENECT_DEVICE_MOTOR,
                );
            }
            let rc_both = unsafe { ffi::freenect_open_device(ctx, &mut dev, index as i32) };
            if rc_both == 0 && !dev.is_null() {
                motor_enabled = true;
                0
            } else {
                unsafe {
                    ffi::freenect_select_subdevices(ctx, ffi::FREENECT_DEVICE_CAMERA);
                    ffi::freenect_open_device(ctx, &mut dev, index as i32)
                }
            }
        } else {
            unsafe {
                ffi::freenect_select_subdevices(ctx, ffi::FREENECT_DEVICE_CAMERA);
                ffi::freenect_open_device(ctx, &mut dev, index as i32)
            }
        };

        if open_rc < 0 || dev.is_null() {
            unsafe {
                ffi::freenect_shutdown(ctx);
            }
            return Err(KinectError::OpenFailed {
                index,
                code: open_rc,
            });
        }

        // Configuration du flux vidéo RGB 640x480.
        let video_mode = unsafe {
            ffi::freenect_find_video_mode(ffi::FREENECT_RESOLUTION_MEDIUM, ffi::FREENECT_VIDEO_RGB)
        };
        if video_mode.is_valid == 0 {
            unsafe {
                ffi::freenect_close_device(dev);
                ffi::freenect_shutdown(ctx);
            }
            return Err(KinectError::UnsupportedMode("VIDEO_RGB 640x480"));
        }
        let rc = unsafe { ffi::freenect_set_video_mode(dev, video_mode) };
        if rc < 0 {
            unsafe {
                ffi::freenect_close_device(dev);
                ffi::freenect_shutdown(ctx);
            }
            return Err(KinectError::StreamError {
                operation: "freenect_set_video_mode",
                code: rc,
            });
        }

        // Configuration du flux de profondeur 640x480.
        let depth_fmt_c = match config.depth_format {
            DepthFormat::RegisteredMm => ffi::FREENECT_DEPTH_REGISTERED,
            DepthFormat::UnregisteredMm => ffi::FREENECT_DEPTH_MM,
            DepthFormat::Raw11Bit => ffi::FREENECT_DEPTH_11BIT,
        };
        let depth_mode =
            unsafe { ffi::freenect_find_depth_mode(ffi::FREENECT_RESOLUTION_MEDIUM, depth_fmt_c) };
        if depth_mode.is_valid == 0 {
            unsafe {
                ffi::freenect_close_device(dev);
                ffi::freenect_shutdown(ctx);
            }
            return Err(KinectError::UnsupportedMode(config.depth_format.label()));
        }
        let rc = unsafe { ffi::freenect_set_depth_mode(dev, depth_mode) };
        if rc < 0 {
            unsafe {
                ffi::freenect_close_device(dev);
                ffi::freenect_shutdown(ctx);
            }
            return Err(KinectError::StreamError {
                operation: "freenect_set_depth_mode",
                code: rc,
            });
        }

        let state = Box::into_raw(Box::new(CallbackState {
            rgb_buf: vec![0u8; KINECT_PIXELS * 3],
            rgb_timestamp: 0,
            rgb_count: 0,
            depth_buf: vec![0u16; KINECT_PIXELS],
            depth_timestamp: 0,
            depth_count: 0,
        }));

        unsafe {
            ffi::freenect_set_user(dev, state as *mut std::ffi::c_void);
            ffi::freenect_set_video_callback(dev, Some(video_callback));
            ffi::freenect_set_depth_callback(dev, Some(depth_callback));
        }

        Ok(Self {
            ctx,
            dev,
            state,
            config,
            motor_enabled,
            streaming: false,
        })
    }

    /// Indique si le sous-périphérique moteur/LED est actif.
    pub fn has_motor(&self) -> bool {
        self.motor_enabled
    }

    /// Change la couleur de la LED en façade (si le moteur est actif).
    pub fn set_led(&mut self, color: LedColor) -> Result<(), KinectError> {
        if !self.motor_enabled {
            return Ok(());
        }
        let opt = match color {
            LedColor::Off => ffi::LED_OFF,
            LedColor::Green => ffi::LED_GREEN,
            LedColor::Red => ffi::LED_RED,
            LedColor::Yellow => ffi::LED_YELLOW,
            LedColor::BlinkGreen => ffi::LED_BLINK_GREEN,
            LedColor::BlinkRedYellow => ffi::LED_BLINK_RED_YELLOW,
        };
        let rc = unsafe { ffi::freenect_set_led(self.dev, opt) };
        if rc < 0 {
            return Err(KinectError::StreamError {
                operation: "freenect_set_led",
                code: rc,
            });
        }
        Ok(())
    }

    /// Règle l'angle d'inclinaison du moteur de la caméra Kinect (`-27°` à `+27°`).
    pub fn set_tilt_degs(&mut self, angle_deg: f64) -> Result<(), KinectError> {
        if !self.motor_enabled {
            return Ok(());
        }
        let clamped = angle_deg.clamp(-27.0, 27.0);
        let rc = unsafe { ffi::freenect_set_tilt_degs(self.dev, clamped) };
        if rc < 0 {
            return Err(KinectError::StreamError {
                operation: "freenect_set_tilt_degs",
                code: rc,
            });
        }
        Ok(())
    }

    /// Démarre les flux RGB et Profondeur.
    pub fn start_streams(&mut self) -> Result<(), KinectError> {
        if self.streaming {
            return Ok(());
        }
        let rc_v = unsafe { ffi::freenect_start_video(self.dev) };
        if rc_v < 0 {
            return Err(KinectError::StreamError {
                operation: "freenect_start_video",
                code: rc_v,
            });
        }
        let rc_d = unsafe { ffi::freenect_start_depth(self.dev) };
        if rc_d < 0 {
            unsafe {
                ffi::freenect_stop_video(self.dev);
            }
            return Err(KinectError::StreamError {
                operation: "freenect_start_depth",
                code: rc_d,
            });
        }
        self.streaming = true;
        Ok(())
    }

    /// Arrête les flux RGB et Profondeur.
    pub fn stop_streams(&mut self) {
        if !self.streaming {
            return;
        }
        unsafe {
            ffi::freenect_stop_depth(self.dev);
            ffi::freenect_stop_video(self.dev);
        }
        self.streaming = false;
    }

    /// Capture une paire d'images (RGB + Profondeur) après `warmup_frames` images de stabilisation.
    pub fn capture_pair(
        &mut self,
        warmup_frames: usize,
        timeout: std::time::Duration,
    ) -> Result<CapturedPair, KinectError> {
        self.start_streams()?;

        // Réinitialise les compteurs avant la boucle de capture.
        let target_frames = warmup_frames.saturating_add(1);
        let (start_rgb, start_depth) = unsafe {
            let s = &*self.state;
            (s.rgb_count, s.depth_count)
        };

        let deadline = std::time::Instant::now() + timeout;
        loop {
            let mut tv = ffi::TimeVal::from_millis(100);
            let rc = unsafe { ffi::freenect_process_events_timeout(self.ctx, &mut tv) };
            if rc < 0 {
                return Err(KinectError::StreamError {
                    operation: "freenect_process_events_timeout",
                    code: rc,
                });
            }

            let (got_rgb, got_depth) = unsafe {
                let s = &*self.state;
                (
                    s.rgb_count.saturating_sub(start_rgb),
                    s.depth_count.saturating_sub(start_depth),
                )
            };

            if got_rgb >= target_frames && got_depth >= target_frames {
                let (rgb_data, rgb_ts, depth_data, depth_ts) = unsafe {
                    let s = &*self.state;
                    (
                        s.rgb_buf.clone(),
                        s.rgb_timestamp,
                        s.depth_buf.clone(),
                        s.depth_timestamp,
                    )
                };
                return Ok(CapturedPair {
                    rgb: RgbFrame {
                        width: KINECT_WIDTH,
                        height: KINECT_HEIGHT,
                        timestamp: rgb_ts,
                        data: rgb_data,
                    },
                    depth: DepthFrame {
                        width: KINECT_WIDTH,
                        height: KINECT_HEIGHT,
                        timestamp: depth_ts,
                        format: self.config.depth_format,
                        data: depth_data,
                    },
                });
            }

            if std::time::Instant::now() >= deadline {
                return Err(KinectError::Timeout { got_rgb, got_depth });
            }
        }
    }
}

#[cfg(feature = "freenect")]
impl Drop for KinectDevice {
    fn drop(&mut self) {
        self.stop_streams();
        unsafe {
            ffi::freenect_set_video_callback(self.dev, None);
            ffi::freenect_set_depth_callback(self.dev, None);
            ffi::freenect_set_user(self.dev, std::ptr::null_mut());
            ffi::freenect_close_device(self.dev);
            ffi::freenect_shutdown(self.ctx);
            drop(Box::from_raw(self.state));
        }
    }
}
