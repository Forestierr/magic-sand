//! Flux continu temps réel (thread dédié + reconnexion automatique) pour la Kinect Xbox 360.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::{DepthFormat, DepthFrame, KinectConfig, RgbFrame, KINECT_HEIGHT, KINECT_PIXELS, KINECT_WIDTH};

/// État courant de la connexion Kinect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamStatus {
    /// Recherche d'une Kinect branchée (tentative automatique toutes les 2,5 s).
    Searching,
    /// Kinect connectée et en cours de diffusion.
    Connected,
    /// Support libfreenect désactivé à la compilation.
    Disabled,
    /// Erreur temporaire avant prochaine tentative.
    Error(String),
}

/// Dernière paire d'images brutes reçues par le thread Kinect.
#[derive(Debug, Clone)]
pub struct StreamSnapshot {
    pub status: StreamStatus,
    pub fps: f32,
    pub frame_seq: u64,
    pub rgb: Option<Arc<RgbFrame>>,
    pub depth: Option<Arc<DepthFrame>>,
}

impl Default for StreamSnapshot {
    fn default() -> Self {
        Self {
            status: StreamStatus::Searching,
            fps: 0.0,
            frame_seq: 0,
            rgb: None,
            depth: None,
        }
    }
}

/// Gestionnaire de flux continu en arrière-plan (reconnexion automatique + arrêt propre).
pub struct KinectStream {
    stop: Arc<AtomicBool>,
    shared: Arc<Mutex<StreamSnapshot>>,
    handle: Option<JoinHandle<()>>,
}

impl KinectStream {
    /// Démarre le thread d'acquisition Kinect en arrière-plan.
    pub fn spawn(config: KinectConfig) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(StreamSnapshot::default()));

        let stop_bg = Arc::clone(&stop);
        let shared_bg = Arc::clone(&shared);

        let handle = thread::Builder::new()
            .name("kinect-stream".to_string())
            .spawn(move || run_stream_loop(config, stop_bg, shared_bg))
            .expect("Impossible de créer le thread kinect-stream");

        Self {
            stop,
            shared,
            handle: Some(handle),
        }
    }

    /// Retourne un instantané (sans copie des buffers grâce à `Arc`) des dernières images.
    pub fn snapshot(&self) -> StreamSnapshot {
        self.shared
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

impl Drop for KinectStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(not(feature = "freenect"))]
fn run_stream_loop(
    _config: KinectConfig,
    stop: Arc<AtomicBool>,
    shared: Arc<Mutex<StreamSnapshot>>,
) {
    if let Ok(mut s) = shared.lock() {
        s.status = StreamStatus::Disabled;
    }
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(feature = "freenect")]
fn run_stream_loop(
    config: KinectConfig,
    stop: Arc<AtomicBool>,
    shared: Arc<Mutex<StreamSnapshot>>,
) {
    use crate::{ffi, KinectDevice, LedColor};

    while !stop.load(Ordering::Relaxed) {
        match KinectDevice::open(0, config) {
            Ok(mut dev) => {
                let _ = dev.set_led(LedColor::Green);
                if let Err(err) = dev.start_streams() {
                    if let Ok(mut s) = shared.lock() {
                        s.status = StreamStatus::Error(err.to_string());
                        s.fps = 0.0;
                    }
                    sleep_interruptible(&stop, Duration::from_millis(2500));
                    continue;
                }

                if let Ok(mut s) = shared.lock() {
                    s.status = StreamStatus::Connected;
                }

                let mut last_depth_count = 0usize;
                let mut last_rgb_count = 0usize;
                let mut fps_window_start = Instant::now();
                let mut fps_frame_count = 0u32;
                let mut current_fps = 0.0f32;
                let mut last_frame_time = Instant::now();
                let mut frame_seq = shared.lock().map(|s| s.frame_seq).unwrap_or(0);

                while !stop.load(Ordering::Relaxed) {
                    let mut tv = ffi::TimeVal::from_millis(40);
                    let rc = unsafe { ffi::freenect_process_events_timeout(dev.ctx, &mut tv) };
                    if rc < 0 {
                        if let Ok(mut s) = shared.lock() {
                            s.status = StreamStatus::Error(format!(
                                "Flux USB interrompu (code {rc}), reconnexion..."
                            ));
                            s.fps = 0.0;
                        }
                        break;
                    }

                    let (rgb_count, depth_count) = unsafe {
                        let st = &*dev.state;
                        (st.rgb_count, st.depth_count)
                    };

                    if depth_count > last_depth_count || rgb_count > last_rgb_count {
                        let new_depth = depth_count > last_depth_count;
                        let new_rgb = rgb_count > last_rgb_count;
                        last_depth_count = depth_count;
                        last_rgb_count = rgb_count;
                        last_frame_time = Instant::now();

                        if new_depth {
                            fps_frame_count += 1;
                            let dt = fps_window_start.elapsed().as_secs_f32();
                            if dt >= 1.0 {
                                current_fps = (fps_frame_count as f32) / dt;
                                fps_frame_count = 0;
                                fps_window_start = Instant::now();
                            }
                        }

                        let depth_arc = if new_depth {
                            let (data, ts) = unsafe {
                                let st = &*dev.state;
                                (st.depth_buf.clone(), st.depth_timestamp)
                            };
                            Some(Arc::new(DepthFrame {
                                width: KINECT_WIDTH,
                                height: KINECT_HEIGHT,
                                timestamp: ts,
                                format: config.depth_format,
                                data,
                            }))
                        } else {
                            None
                        };

                        let rgb_arc = if new_rgb {
                            let (data, ts) = unsafe {
                                let st = &*dev.state;
                                (st.rgb_buf.clone(), st.rgb_timestamp)
                            };
                            Some(Arc::new(RgbFrame {
                                width: KINECT_WIDTH,
                                height: KINECT_HEIGHT,
                                timestamp: ts,
                                data,
                            }))
                        } else {
                            None
                        };

                        frame_seq += 1;
                        if let Ok(mut s) = shared.lock() {
                            s.status = StreamStatus::Connected;
                            s.fps = current_fps;
                            s.frame_seq = frame_seq;
                            if let Some(d) = depth_arc {
                                s.depth = Some(d);
                            }
                            if let Some(r) = rgb_arc {
                                s.rgb = Some(r);
                            }
                        }
                    } else if last_frame_time.elapsed() > Duration::from_secs(4) {
                        // La Kinect a cessé d'émettre : réouverture propre.
                        if let Ok(mut s) = shared.lock() {
                            s.status = StreamStatus::Searching;
                            s.fps = 0.0;
                        }
                        break;
                    }
                }

                let _ = dev.set_led(LedColor::BlinkGreen);
                drop(dev);
                if !stop.load(Ordering::Relaxed) {
                    sleep_interruptible(&stop, Duration::from_millis(1500));
                }
            }
            Err(err) => {
                if let Ok(mut s) = shared.lock() {
                    s.status = match err {
                        crate::KinectError::NoDeviceFound => StreamStatus::Searching,
                        other => StreamStatus::Error(other.to_string()),
                    };
                    s.fps = 0.0;
                }
                sleep_interruptible(&stop, Duration::from_millis(2500));
            }
        }
    }
}

fn sleep_interruptible(stop: &AtomicBool, dur: Duration) {
    let deadline = Instant::now() + dur;
    while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
}

// Empêche les warnings unused lorsque la feature freenect est désactivée.
#[allow(dead_code)]
const _CHECK_PIXELS: usize = KINECT_PIXELS;
#[allow(dead_code)]
const _CHECK_FMT: DepthFormat = DepthFormat::RegisteredMm;
