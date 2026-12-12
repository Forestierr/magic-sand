//! Bindings FFI minimaux et fidèles à l'ABI C d'OpenKinect `libfreenect.h`.

#![allow(non_camel_case_types, dead_code)]

use std::ffi::{c_double, c_int, c_long, c_void};

#[repr(C)]
pub struct freenect_context {
    _private: [u8; 0],
}

#[repr(C)]
pub struct freenect_device {
    _private: [u8; 0],
}

pub type freenect_usb_context = c_void;

pub type freenect_depth_cb =
    Option<unsafe extern "C" fn(dev: *mut freenect_device, depth: *mut c_void, timestamp: u32)>;
pub type freenect_video_cb =
    Option<unsafe extern "C" fn(dev: *mut freenect_device, video: *mut c_void, timestamp: u32)>;

// freenect_device_flags
pub const FREENECT_DEVICE_MOTOR: c_int = 0x01;
pub const FREENECT_DEVICE_CAMERA: c_int = 0x02;
pub const FREENECT_DEVICE_AUDIO: c_int = 0x04;

// freenect_resolution
pub const FREENECT_RESOLUTION_LOW: c_int = 0;
pub const FREENECT_RESOLUTION_MEDIUM: c_int = 1;
pub const FREENECT_RESOLUTION_HIGH: c_int = 2;

// freenect_video_format
pub const FREENECT_VIDEO_RGB: c_int = 0;
pub const FREENECT_VIDEO_BAYER: c_int = 1;
pub const FREENECT_VIDEO_IR_8BIT: c_int = 2;

// freenect_depth_format
pub const FREENECT_DEPTH_11BIT: c_int = 0;
pub const FREENECT_DEPTH_10BIT: c_int = 1;
pub const FREENECT_DEPTH_REGISTERED: c_int = 4;
pub const FREENECT_DEPTH_MM: c_int = 5;

// freenect_led_options
pub const LED_OFF: c_int = 0;
pub const LED_GREEN: c_int = 1;
pub const LED_RED: c_int = 2;
pub const LED_YELLOW: c_int = 3;
pub const LED_BLINK_GREEN: c_int = 4;
pub const LED_BLINK_RED_YELLOW: c_int = 6;

// freenect_loglevel
pub const FREENECT_LOG_FATAL: c_int = 0;
pub const FREENECT_LOG_ERROR: c_int = 1;
pub const FREENECT_LOG_WARNING: c_int = 2;
pub const FREENECT_LOG_NOTICE: c_int = 3;
pub const FREENECT_LOG_INFO: c_int = 4;
pub const FREENECT_LOG_DEBUG: c_int = 5;

/// Représentation exacte de `freenect_frame_mode` (24 octets, alignement 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct freenect_frame_mode {
    pub reserved: u32,
    pub resolution: c_int,
    pub format: i32,
    pub bytes: i32,
    pub width: i16,
    pub height: i16,
    pub data_bits_per_pixel: i8,
    pub padding_bits_per_pixel: i8,
    pub framerate: i8,
    pub is_valid: i8,
}

/// Représentation multiplateforme de `struct timeval`.
#[cfg(all(unix, not(target_os = "macos")))]
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct TimeVal {
    pub tv_sec: c_long,
    pub tv_usec: c_long,
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct TimeVal {
    pub tv_sec: c_long,
    pub tv_usec: i32,
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct TimeVal {
    pub tv_sec: c_long,
    pub tv_usec: c_long,
}

impl TimeVal {
    pub fn from_millis(ms: u64) -> Self {
        let secs = ms / 1000;
        let usecs = (ms % 1000) * 1000;
        #[cfg(target_os = "macos")]
        {
            Self {
                tv_sec: secs as c_long,
                tv_usec: usecs as i32,
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self {
                tv_sec: secs as c_long,
                tv_usec: usecs as c_long,
            }
        }
    }
}

extern "C" {
    pub fn freenect_init(
        ctx: *mut *mut freenect_context,
        usb_ctx: *mut freenect_usb_context,
    ) -> c_int;
    pub fn freenect_shutdown(ctx: *mut freenect_context) -> c_int;
    pub fn freenect_set_log_level(ctx: *mut freenect_context, level: c_int);

    pub fn freenect_process_events(ctx: *mut freenect_context) -> c_int;
    pub fn freenect_process_events_timeout(
        ctx: *mut freenect_context,
        timeout: *mut TimeVal,
    ) -> c_int;

    pub fn freenect_num_devices(ctx: *mut freenect_context) -> c_int;
    pub fn freenect_select_subdevices(ctx: *mut freenect_context, subdevs: c_int);
    pub fn freenect_open_device(
        ctx: *mut freenect_context,
        dev: *mut *mut freenect_device,
        index: c_int,
    ) -> c_int;
    pub fn freenect_close_device(dev: *mut freenect_device) -> c_int;

    pub fn freenect_set_user(dev: *mut freenect_device, user: *mut c_void);
    pub fn freenect_get_user(dev: *mut freenect_device) -> *mut c_void;

    pub fn freenect_set_depth_callback(dev: *mut freenect_device, cb: freenect_depth_cb);
    pub fn freenect_set_video_callback(dev: *mut freenect_device, cb: freenect_video_cb);

    pub fn freenect_start_depth(dev: *mut freenect_device) -> c_int;
    pub fn freenect_start_video(dev: *mut freenect_device) -> c_int;
    pub fn freenect_stop_depth(dev: *mut freenect_device) -> c_int;
    pub fn freenect_stop_video(dev: *mut freenect_device) -> c_int;

    pub fn freenect_find_video_mode(resolution: c_int, fmt: c_int) -> freenect_frame_mode;
    pub fn freenect_set_video_mode(dev: *mut freenect_device, mode: freenect_frame_mode) -> c_int;
    pub fn freenect_find_depth_mode(resolution: c_int, fmt: c_int) -> freenect_frame_mode;
    pub fn freenect_set_depth_mode(dev: *mut freenect_device, mode: freenect_frame_mode) -> c_int;

    pub fn freenect_set_led(dev: *mut freenect_device, option: c_int) -> c_int;
    pub fn freenect_set_tilt_degs(dev: *mut freenect_device, angle: c_double) -> c_int;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, size_of};

    #[test]
    fn frame_mode_layout_matches_c_abi() {
        assert_eq!(size_of::<freenect_frame_mode>(), 24);
        assert_eq!(align_of::<freenect_frame_mode>(), 4);
    }
}
