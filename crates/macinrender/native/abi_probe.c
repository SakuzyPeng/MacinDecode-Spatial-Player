#include <stddef.h>
#include <stdint.h>
#include "adm/c_api.h"
#include "mr_headmotion.h"

#if ADM_API_VERSION < 15700
#error MacinDecode requires MacinRender C ABI v1.57 or later
#endif

_Static_assert(ADM_SPEAKER_GEOMETRY_STANDARD == 0 && ADM_SPEAKER_GEOMETRY_APPLE == 1 &&
               ADM_SPEAKER_GEOMETRY_WINDOWS_SPATIAL_OFF == 2 && ADM_SPEAKER_GEOMETRY_WINDOWS_SONIC == 3 &&
               ADM_SPEAKER_GEOMETRY_DOLBY_ATMOS_HEADPHONES == 4 && ADM_SPEAKER_GEOMETRY_DTS_HEADPHONE_X == 5,
               "Speaker geometry preset values changed");
_Static_assert(ADM_RENDERER_TRIPLE_BALANCE == 7, "Triple Balance renderer value changed");
_Static_assert(ADM_ROOM_QUALITY_REALTIME == 1, "Realtime room quality value changed");
_Static_assert(ADM_ROOM_QUALITY_LIGHT == 2, "Light room quality value changed");

size_t macinrender_abi_size(uint32_t type) {
    switch (type) {
    case 0: return sizeof(adm_scene_renderer_config_t);
    case 1: return sizeof(adm_scene_stream_config_t);
    case 2: return sizeof(adm_scene_element_descriptor_t);
    case 3: return sizeof(adm_scene_object_state_t);
    case 4: return sizeof(adm_scene_pcm_plane_t);
    case 5: return sizeof(adm_scene_initial_state_t);
    case 6: return sizeof(adm_scene_metadata_update_t);
    case 7: return sizeof(adm_scene_frame_t);
    case 8: return sizeof(adm_scene_output_config_t);
    case 9: return sizeof(adm_scene_output_status_t);
    case 10: return sizeof(mr_headmotion_sample_t);
    case 11: return sizeof(adm_hptf_config_t);
    case 12: return sizeof(adm_hptf_info_t);
    case 13: return sizeof(adm_hptf_band_t);
    case 14: return sizeof(adm_hptf_parameters_t);
    case 15: return sizeof(adm_scene_diagnostic_t);
    case 16: return sizeof(adm_hptf_stereo_config_t);
    case 17: return sizeof(adm_hptf_stereo_parameters_t);
    case 18: return sizeof(adm_hptf_stereo_info_t);
    case 19: return sizeof(adm_room_config_t);
    case 20: return sizeof(adm_scene_output_format_t);
    case 21: return sizeof(adm_scene_stream_status_t);
    default: return 0;
    }
}

size_t macinrender_abi_offset(uint32_t field) {
    switch (field) {
    case 0: return offsetof(adm_scene_renderer_config_t, speaker_geometry);
    case 1: return offsetof(adm_scene_stream_config_t, input_sample_rate);
    case 2: return offsetof(adm_scene_stream_config_t, input_queue_bytes);
    case 3: return offsetof(adm_scene_element_descriptor_t, semantic_identity);
    case 4: return offsetof(adm_scene_object_state_t, valid_fields);
    case 5: return offsetof(adm_scene_object_state_t, linear_gain);
    case 6: return offsetof(adm_scene_object_state_t, head_locked);
    case 7: return offsetof(adm_scene_pcm_plane_t, samples);
    case 8: return offsetof(adm_scene_pcm_plane_t, has_signal);
    case 9: return offsetof(adm_scene_initial_state_t, state);
    case 10: return offsetof(adm_scene_metadata_update_t, changed_fields);
    case 11: return offsetof(adm_scene_metadata_update_t, state);
    case 12: return offsetof(adm_scene_frame_t, media_sample_start);
    case 13: return offsetof(adm_scene_frame_t, pcm);
    case 14: return offsetof(adm_scene_frame_t, metadata_updates);
    case 15: return offsetof(adm_scene_output_config_t, speaker_geometry);
    case 16: return offsetof(adm_scene_output_status_t, presented_frames);
    case 17: return offsetof(adm_scene_output_status_t, clock_kind);
    case 18: return offsetof(mr_headmotion_sample_t, w);
    case 19: return offsetof(adm_hptf_config_t, profile_path);
    case 20: return offsetof(adm_hptf_config_t, revision);
    case 21: return offsetof(adm_hptf_info_t, applied_revision);
    case 22: return offsetof(adm_hptf_band_t, fc_hz);
    case 23: return offsetof(adm_hptf_band_t, q);
    case 24: return offsetof(adm_hptf_parameters_t, bands);
    case 25: return offsetof(adm_hptf_parameters_t, revision);
    case 26: return offsetof(adm_scene_diagnostic_t, message);
    case 27: return offsetof(adm_scene_diagnostic_t, code);
    case 28: return offsetof(adm_hptf_stereo_config_t, right_profile_path);
    case 29: return offsetof(adm_hptf_stereo_config_t, revision);
    case 30: return offsetof(adm_hptf_stereo_parameters_t, right_bands);
    case 31: return offsetof(adm_hptf_stereo_parameters_t, right_preamp_db);
    case 32: return offsetof(adm_hptf_stereo_parameters_t, revision);
    case 33: return offsetof(adm_hptf_stereo_info_t, left);
    case 34: return offsetof(adm_hptf_stereo_info_t, right);
    case 35: return offsetof(adm_room_config_t, late_level_db);
    case 36: return offsetof(adm_room_config_t, source_levels_json);
    case 37: return offsetof(adm_scene_stream_status_t, queued_input_samples);
    case 38: return offsetof(adm_scene_stream_status_t, failed);
    default: return (size_t)-1;
    }
}
