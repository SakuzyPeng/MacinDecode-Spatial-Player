cmake_minimum_required(VERSION 3.21)
project(player_gpac LANGUAGES C)

# Same GPAC 26.02 feature set on MSVC and Apple Clang. Keep ISO read/write,
# parsers, file I/O and the AC-3/AC-4 reframers, with no plugin discovery,
# networking, codec libraries or second FFmpeg runtime.
set(CMAKE_MSVC_RUNTIME_LIBRARY MultiThreaded)
set(CMAKE_C_STANDARD 11)
set(CMAKE_C_VISIBILITY_PRESET hidden)
set(GPAC_ROOT "" CACHE PATH "Unpacked, pinned GPAC source")
set(src "${GPAC_ROOT}/src")
set(disabled
  3D AOUT AVILIB BIFS BIFS_ENC BSAGG BSRW BSSPLIT CDCRYPT CECRYPT COMPOSITOR CRYPTFILE CRYPTO
  DASHER DASHIN DOC EVG FLIST FONTS GHIDMX GSFDMX GSFMX HEVCMERGE HEVCSPLIT IMGDEC INSPECT
  ISOM_ADOBE ISOM_DUMP ISOM_HINTING LASER LOADER_BT LOADER_ISOM LOADER_XMT MEDIA_EXPORT
  MPEG2PS MPEG2TS MPEG2TS_MUX NETCAP NETWORK NHMLR NHMLW NHNTR NHNTW NVDEC OD_DUMP OD_PARSE
  OGG PIN POUT QTVR RESAMPLE RESTAMP REWIND RFADTS RFAMR RFAV1 RFFLAC RFH263 RFIMG RFLATM
  RFMHAS RFMP3 RFMPGVID RFNALU RFPCM RFPRORES RFQCP RFRAWVID RFTRUEHD RMTWS ROUTE SAF
  SCENEGRAPH SCENE_DUMP SCENE_ENCODER SCENE_STATS SENG SMGR STREAMING SVG SWF_IMPORT TILEAGG
  TILESPLIT TTML TTMLCONV TTXT TXTIN UFAAC UFAC4 UFM4V UFMHAS UFNALU UFOBU UNCVDEC UNFRAMER
  UNITS VCROP VFLIP VOBSUB VOUT VRML VTBDEC VTT WEBCODEC WRITEGEN WRITEQCP X3D ZLIB)
set(config "${CMAKE_CURRENT_BINARY_DIR}/config.h")
file(WRITE "${config}" [=[
#pragma once
#define GF_STATIC static
#define GF_NOT_EXPORTED
#define GPAC_CONFIGURATION "MacinDecode local ISO media import"
#define GPAC_SCHED_DEFAULT "lock"
#define GPAC_STATIC_MODULES
#define GPAC_MP4BOX_MINI
#ifdef _WIN32
#define GPAC_CONFIG_WIN32
#define WIN32_LEAN_AND_MEAN
#else
#define GPAC_CONFIG_DARWIN
#define GPAC_HAS_STRLCPY
#define GPAC_HAS_POLL
#endif
]=])
foreach(feature IN LISTS disabled)
  file(APPEND "${config}" "#define GPAC_DISABLE_${feature}\n")
endforeach()
file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/gpac/revision.h" "#define GPAC_GIT_REVISION \"release\"\n")
add_compile_definitions(GPAC_HAVE_CONFIG_H)
include_directories("${CMAKE_CURRENT_BINARY_DIR}" "${GPAC_ROOT}/include")
file(GLOB files "${src}/utils/*.c" "${src}/filter_core/*.c" "${src}/filters/*.c"
                "${src}/isomedia/*.c" "${src}/evg/*.c")
list(FILTER files EXCLUDE REGEX "/(downloader_emscripten|dlmalloc|zutil|base_filter_example|dec_mediacodec_jni|ttml|hinting|hint_track|box_code_adobe)\\.c$")

# GPAC 26.02 parses the QuickTime v1 ALAC packet fields as child box
# headers, dropping the following wave/alac cookie. Leave the entire
# extension opaque, just as gnra_box_write expects for a generic entry.
set(boxes "${src}/isomedia/box_code_base.c")
file(READ "${boxes}" original)
set(hook "gf_isom_audio_sample_entry_read((GF_AudioSampleEntryBox *) gena, bs);")
string(REPLACE "${hook}" "${hook}
      /* MacinDecode 2026-12-16: retain ALAC packet fields and cookie. */
      if (a->original_4cc == GF_QT_SUBTYPE_ALAC && gf_bs_available(bs)) {
        gena->data_size = (u32) gf_bs_available(bs);
        gena->data = gf_malloc(gena->data_size);
        if (!gena->data) {
          gf_bs_del(bs);
          gf_isom_box_del((GF_Box *)gena);
          return GF_OUT_OF_MEM;
        }
        gf_bs_read_data(bs, (char *)gena->data, gena->data_size);
      }" patched "${original}")
if(patched STREQUAL original)
  message(FATAL_ERROR "GPAC ALAC sample entry hook is missing")
endif()
file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/box_code_base.c" "${patched}")
list(REMOVE_ITEM files "${boxes}")
list(APPEND files "${CMAKE_CURRENT_BINARY_DIR}/box_code_base.c")
foreach(unit IN ITEMS
    compositor/audio_mixer compositor/font_engine compositor/mesh compositor/mesh_collide
    compositor/mesh_tesselate media_tools/av_parsers media_tools/dash_client media_tools/dash_segmenter
    media_tools/id3 media_tools/img media_tools/isom_tools media_tools/m3u8 media_tools/media_import
    media_tools/mpd media_tools/route_dmx media_tools/webvtt odf/desc_private odf/descriptors
    odf/odf_code odf/odf_codec odf/odf_command odf/slc scenegraph/vrml_js)
  list(APPEND files "${src}/${unit}.c")
endforeach()
add_library(gpac SHARED ${files} "${GPAC_ROOT}/modules/dektec_out/dektec_video_decl.c")
if(MSVC)
  # The network-disabled stub in os_net.c still needs ntohl/htonl.
  file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/arpa/inet.h" "#include <winsock2.h>\n")
  add_compile_definitions(WIN32 _CRT_SECURE_NO_WARNINGS _CRT_NONSTDC_NO_WARNINGS)
  set_target_properties(gpac PROPERTIES PREFIX "lib" WINDOWS_EXPORT_ALL_SYMBOLS ON)
  target_compile_options(gpac PRIVATE /utf-8 /O1 /W0)
  target_link_libraries(gpac PRIVATE winmm ws2_32 imagehlp)
elseif(APPLE)
  target_compile_options(gpac PRIVATE -Os -fno-strict-aliasing -Wno-deprecated-declarations -Wno-pointer-sign)
  target_link_libraries(gpac PRIVATE "-framework CoreFoundation")
  set_target_properties(gpac PROPERTIES INSTALL_NAME_DIR "@loader_path" BUILD_WITH_INSTALL_NAME_DIR ON)
else()
  message(FATAL_ERROR "Unsupported export target")
endif()
add_library(remux SHARED remux.c)
target_link_libraries(remux PRIVATE gpac)
set_target_properties(remux PROPERTIES PREFIX "" INSTALL_NAME_DIR "@rpath" BUILD_WITH_INSTALL_NAME_DIR ON)
install(TARGETS gpac remux LIBRARY DESTINATION . RUNTIME DESTINATION .)
