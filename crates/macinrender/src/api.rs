use std::ffi::{c_char, c_void};
#[cfg(native_macinrender)]
use std::sync::OnceLock;

use crate::raw;

macro_rules! api {
    ($($name:ident ($($arg:ty),*) -> $result:ty;)*) => {
        #[derive(Clone)]
        #[cfg_attr(
            not(native_macinrender),
            allow(dead_code, reason = "only the linked build checks the ABI version")
        )]
        pub struct Api {
            $(pub $name: unsafe extern "C" fn($($arg),*) -> $result,)*
        }
        #[cfg(native_macinrender)]
        unsafe extern "C" {
            $(fn $name($(_: $arg),*) -> $result;)*
        }
        impl Api {
            pub fn load() -> Result<Self, String> {
                #[cfg(not(native_macinrender))]
                return Err("MacinRender is available on macOS and Windows".into());
                #[cfg(native_macinrender)]
                {
                    // The statically linked native cache lives for the process lifetime.
                    static CACHED: OnceLock<Api> = OnceLock::new();
                    if let Some(api) = CACHED.get() {
                        return Ok(api.clone());
                }
                let api = Self { $($name,)* };
                // SAFETY: validated version entrypoints take no pointers.
                if unsafe { (api.adm_api_version_major)() } != 1 || unsafe { (api.adm_api_version_minor)() } < 57 {
                    return Err("MacinRender C ABI v1.57 or later is required".into());
                }
                let _ = CACHED.set(api.clone());
                Ok(api)
                }
            }
        }
    };
}

api! {
    adm_api_version_major() -> i32;
    adm_api_version_minor() -> i32;
    adm_create_context() -> *mut c_void;
    adm_destroy_context(*mut c_void) -> ();
    adm_context_last_error_message(*const c_void) -> *const c_char;
    adm_create_scene_stream(*mut c_void, *const raw::StreamConfig, *mut *mut c_void) -> i32;
    adm_destroy_scene_stream(*mut c_void) -> ();
    adm_scene_stream_last_error_message(*const c_void) -> *const c_char;
    adm_scene_stream_log_count(*mut c_void) -> u32;
    adm_scene_stream_log_entry(*mut c_void, u32, *mut raw::Diagnostic) -> i32;
    adm_scene_stream_configure_generation(*mut c_void, u64, u64, *const raw::Element, u32) -> i32;
    adm_scene_stream_submit_frame(*mut c_void, *const raw::Frame, u32, *mut i32) -> i32;
    adm_scene_stream_begin_epoch(*mut c_void, u64, i64) -> i32;
    adm_scene_stream_get_output_format(*mut c_void, *mut raw::OutputFormat) -> i32;
    adm_scene_stream_pull(*mut c_void, *mut f32, u32, *mut raw::PullResult) -> i32;
    adm_scene_stream_signal_end(*mut c_void, u64, i64) -> i32;
    adm_scene_stream_get_status(*mut c_void, *mut raw::StreamStatus) -> i32;
    adm_scene_stream_switch_backend_ex(*const c_void, *const raw::RendererConfig, *mut *mut c_char) -> i32;
    adm_scene_stream_set_listener_orientation(*mut c_void, f32, f32, f32) -> i32;
    adm_create_scene_output(*mut c_void, *const c_void, *const raw::OutputConfig, *mut *mut c_void) -> i32;
    adm_destroy_scene_output(*mut c_void) -> ();
    adm_scene_output_last_error_message(*const c_void) -> *const c_char;
    adm_scene_output_begin_epoch(*mut c_void, u64, i64) -> i32;
    adm_scene_output_play(*mut c_void) -> i32;
    adm_scene_output_pause(*mut c_void) -> i32;
    adm_scene_output_set_volume(*mut c_void, f32) -> i32;
    adm_scene_output_get_status(*mut c_void, *mut raw::OutputStatus) -> i32;
    adm_scene_output_set_hptf_ex(*const c_void, *const raw::HptfConfig, *mut *mut c_char) -> i32;
    adm_scene_output_set_hptf_parameters(*mut c_void, *const raw::HptfParameters) -> i32;
    adm_scene_output_set_hptf_stereo_ex(
        *const c_void,
        *const raw::HptfStereoConfig,
        *mut *mut c_char
    ) -> i32;
    adm_scene_output_set_hptf_stereo_parameters(
        *mut c_void,
        *const raw::HptfStereoParameters
    ) -> i32;
    adm_scene_output_get_hptf_stereo_info(*mut c_void, *mut raw::HptfStereoInfo) -> i32;
    adm_hptf_parse_parametric_eq(
        *mut c_void,
        *const c_char,
        *mut f64,
        *mut raw::HptfBand,
        u32,
        *mut u32
    ) -> i32;
    adm_monitor_output_devices_json(*mut c_void, *mut *mut c_char) -> i32;
    adm_room_load(*mut c_void, *const c_char, *mut *mut c_void) -> i32;
    adm_room_destroy(*mut c_void) -> ();
    adm_room_manifest_json(*const c_void) -> *const c_char;
    adm_create_scene_stream_with_room_quality(
        *mut c_void,
        *const raw::StreamConfig,
        *const raw::RoomConfig,
        i32,
        *const c_char,
        *mut *mut c_void
    ) -> i32;
    adm_scene_stream_switch_room(*const c_void, *const raw::RoomConfig, *mut u64, *mut *mut c_char) -> i32;
    adm_scene_stream_room_status_json(*const c_void, *mut *mut c_char) -> i32;
    adm_scene_stream_room_source_json(*const c_void, u64, *mut *mut c_char) -> i32;
    adm_free_string(*mut c_char) -> ();
}
