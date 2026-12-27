// A synchronous bridge to one private libgpac instance per export. All paths
// passed here are export scratch files. The source is the player's open file.
#include <gpac/avparse.h>
#include <gpac/media_tools.h>
#include <gpac/version.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#ifdef _WIN32
#define API __declspec(dllexport)
#else
#define API __attribute__((visibility("default")))
#endif

#define APAC GF_4CC('a', 'p', 'a', 'c')
enum { ISO_AC4, ISO_EC3, ISO_APAC, RAW_AC4, RAW_EC3, CAF_APAC };

typedef struct {
  uint32_t kind, rate, dual, original_first, original_default, ac4_track_index,
      alternate_group;
  uint64_t size, frames;
  void *opaque;
  int (*read_at)(void *, uint64_t, uint8_t *, uint32_t);
  // CAF uses apac-container's validated packet table. The returned buffer
  // stays valid until the next call. Zero bytes signals end of stream.
  int (*next_packet)(void *, const uint8_t **, uint32_t *);
  const uint8_t *cookie;
  uint32_t cookie_size, priming;
} Input;

typedef struct {
  const Input *input;
  u64 pos;
  Bool error;
  Bool opened;
} Source;

static GF_FileIO *open_source(GF_FileIO *io, const char *url, const char *mode,
                              GF_Err *error) {
  *error = GF_OK;
  Source *s = gf_fileio_get_udta(io);
  if (!strcmp(mode, "close"))
    s->opened = GF_FALSE;
  if (!strcmp(mode, "ref") || !strcmp(mode, "unref") ||
      !strcmp(mode, "close") || !strcmp(mode, "probe"))
    return NULL;
  if (!url || mode[0] != 'r' || s->opened) {
    *error = GF_URL_ERROR;
    return NULL;
  }
  s->opened = GF_TRUE;
  s->pos = 0;
  return io;
}

static GF_Err seek_source(GF_FileIO *io, u64 offset, s32 whence) {
  Source *s = gf_fileio_get_udta(io);
  u64 base = whence == SEEK_END   ? s->input->size
             : whence == SEEK_CUR ? s->pos
                                  : 0;
  // GPAC passes negative relative offsets as two's complement u64.
  u64 pos = base + offset;
  if (pos > s->input->size)
    return GF_BAD_PARAM;
  s->pos = pos;
  return GF_OK;
}

static u32 read_source(GF_FileIO *io, u8 *data, u32 length) {
  Source *s = gf_fileio_get_udta(io);
  const Input *in = s->input;
  if (s->error || s->pos >= in->size)
    return 0;
  if (length > in->size - s->pos)
    length = (u32)(in->size - s->pos);
  if (length && in->read_at(in->opaque, s->pos, data, length)) {
    s->error = GF_TRUE;
    return 0;
  }
  s->pos += length;
  return length;
}

static s64 tell_source(GF_FileIO *io) {
  return (s64)((Source *)gf_fileio_get_udta(io))->pos;
}

static Bool eof_source(GF_FileIO *io) {
  Source *s = gf_fileio_get_udta(io);
  return s->error || s->pos >= s->input->size;
}

static GF_Err import_caf(GF_ISOFile *file, const Input *in) {
  if (in->cookie_size < 8 || memcmp(in->cookie + 4, "dapa", 4))
    return GF_NON_COMPLIANT_BITSTREAM;
  u32 track = gf_isom_new_track(file, 0, GF_ISOM_MEDIA_AUDIO, in->rate);
  if (!track)
    return GF_ISOM_INVALID_FILE;
  // Apple APAC uses a 2/16 placeholder. Its dapa cookie carries the layout.
  GF_GenericSampleDescription desc = {0};
  desc.codec_tag = APAC;
  desc.samplerate = in->rate > 65535 ? 0 : in->rate;
  desc.extension_buf = (u8 *)in->cookie;
  desc.extension_buf_size = in->cookie_size;
  u32 di;
  GF_Err e = gf_isom_new_generic_sample_description(file, track, NULL, NULL,
                                                    &desc, &di);
  if (e)
    return e;
  GF_ISOSample samp = {0};
  samp.IsRAP = SAP_TYPE_1;
  for (;;) {
    const uint8_t *bytes;
    uint32_t len;
    if (in->next_packet(in->opaque, &bytes, &len))
      return GF_IO_ERR;
    if (!len)
      break;
    samp.data = (u8 *)bytes;
    samp.dataLength = len;
    e = gf_isom_add_sample(file, track, di, &samp);
    if (e)
      return e;
    samp.DTS += 1024;
  }
  if (samp.DTS < in->priming + in->frames)
    return GF_NON_COMPLIANT_BITSTREAM;
  e = gf_isom_set_last_sample_duration(file, track, 1024);
  if (e)
    return e;
  u64 duration = in->frames * (gf_isom_get_timescale(file) / in->rate);
  return gf_isom_set_edit(file, track, 0, duration, in->priming,
                          GF_ISOM_EDIT_NORMAL);
}

static u32 gcd(u32 a, u32 b) {
  while (b) {
    u32 r = a % b;
    a = b;
    b = r;
  }
  return a;
}

static GF_Err align_clock(GF_ISOFile *file, u32 scale) {
  u32 clock = gf_isom_get_timescale(file);
  if (!clock || !scale)
    return GF_ISOM_INVALID_FILE;
  u64 common = (u64)(clock / gcd(clock, scale)) * scale;
  if (common > INT32_MAX)
    return GF_NOT_SUPPORTED;
  return gf_isom_set_timescale(file, (u32)common);
}

// The streaming importer needs another independent header to delimit the
// first E-AC-3 access unit. A one-unit file has no such lookahead. Give the
// parser just the header and write only the validated original bytes.
static GF_Err import_single_ec3(GF_ISOFile *file, const Input *in) {
  // Same bound as OpenJOC: six blocks, each with I0 and up to eight dependents.
  enum { HEADER = 6, MAX_UNIT = 6 * 9 * 4096 };
  if (in->size < HEADER || in->size > MAX_UNIT)
    return GF_NON_COMPLIANT_BITSTREAM;
  u32 size = (u32)in->size;
  u8 *data = gf_malloc(size + HEADER);
  if (!data)
    return GF_OUT_OF_MEM;
  GF_AC3Config cfg = {0};
  GF_ISOSample sample = {0};
  u32 pos = 0, track, di;
  GF_Err e = GF_IO_ERR;
  if (in->read_at(in->opaque, 0, data, size))
    goto done;
  memcpy(data + size, data, HEADER);
  e = GF_NON_COMPLIANT_BITSTREAM;
  if (data[0] != 0x0b || data[1] != 0x77 ||
      !gf_eac3_parser(data, size + HEADER, &pos, &cfg, GF_TRUE) || pos ||
      !cfg.is_ec3 || cfg.framesize != size || cfg.sample_rate != in->rate)
    goto done;
  track = gf_isom_new_track(file, 0, GF_ISOM_MEDIA_AUDIO, in->rate);
  if (!track) {
    e = GF_ISOM_INVALID_FILE;
    goto done;
  }
  e = gf_isom_ac3_config_new(file, track, &cfg, NULL, NULL, &di);
  if (e)
    goto done;
  sample.IsRAP = SAP_TYPE_1;
  sample.data = data;
  sample.dataLength = size;
  e = gf_isom_add_sample(file, track, di, &sample);
  if (!e)
    e = gf_isom_set_last_sample_duration(file, track, 1536);
done:
  gf_free(data);
  return e;
}

static GF_Err import_audio(GF_ISOFile *file, Source *s, GF_FileIO *io,
                           u32 tag) {
  const Input *in = s->input;
  u32 track = gf_isom_get_track_count(file) + 1;
  GF_Err e = align_clock(file, in->rate);
  if (e)
    return e;
  if (in->kind == CAF_APAC)
    return import_caf(file, in);

  GF_MediaImporter imp = {0};
  imp.dest = file;
  imp.in_name = (char *)gf_fileio_url(io);
  if (in->kind == RAW_EC3 || in->kind == RAW_AC4) {
    if (in->kind == RAW_EC3 && in->frames == 1536) {
      e = import_single_ec3(file, in);
    } else {
      imp.force_ext = in->kind == RAW_EC3 ? ".ec3" : ".ac4";
      imp.moov_timescale = (s32)gf_isom_get_timescale(file);
      e = gf_media_import(&imp);
    }
    if (e)
      return e;
    // MOV defaults to QuickTime v1 plus wave. Keep the same ISO sample
    // entry and direct dac4/dec3 configuration as MP4 for spatial readers.
    return gf_isom_set_audio_info(file, track, 1, in->rate, 2, 16,
                                  GF_IMPORT_AUDIO_SAMPLE_ENTRY_v0_2);
  }
  GF_ISOFile *orig = gf_isom_open(imp.in_name, GF_ISOM_OPEN_READ, NULL);
  if (!orig)
    return GF_ISOM_INVALID_FILE;
  // Never substitute the first audio stream (often an AAC fallback).
  u32 count = gf_isom_get_track_count(orig);
  u32 selected = 0;
  for (u32 i = 1; i <= count; ++i) {
    // The decoder indexes all trak boxes from zero. Resolve that position
    // to the original track ID even if several programmes use AC-4.
    if (in->kind == ISO_AC4 && i - 1 != in->ac4_track_index)
      continue;
    if (gf_isom_get_media_type(orig, i) != GF_ISOM_MEDIA_AUDIO ||
        gf_isom_get_media_subtype(orig, i, 1) != tag)
      continue;
    if (selected || gf_isom_get_sample_description_count(orig, i) != 1 ||
        !gf_isom_is_self_contained(orig, i, 1)) {
      gf_isom_delete(orig);
      return GF_NOT_SUPPORTED;
    }
    selected = i;
  }
  imp.orig = orig;
  imp.trackID = selected ? gf_isom_get_track_id(orig, selected) : 0;
  e = imp.trackID ? align_clock(file, gf_isom_get_timescale(orig))
                  : GF_NOT_SUPPORTED;
  if (!e)
    e = gf_media_import(&imp);
  if (!e && (gf_isom_get_sample_count(orig, selected) !=
                 gf_isom_get_sample_count(file, track) ||
             gf_isom_get_media_data_size(orig, selected) !=
                 gf_isom_get_media_data_size(file, track)))
    e = GF_ISOM_INVALID_FILE;
  gf_isom_delete(orig);
  return e;
}

// Compare presentation clocks, not the movie duration (which includes the
// outgoing audio). A normal edit can compensate for reordered video frames.
static GF_Err check_video(GF_ISOFile *file, u64 frames, u32 rate,
                          char *error, u32 capacity) {
  if (!file || gf_isom_get_media_type(file, 1) != GF_ISOM_MEDIA_VISUAL)
    return GF_ISOM_INVALID_FILE;
  u32 count = gf_isom_get_sample_count(file, 1);
  u32 clock = gf_isom_get_timescale(file);
  u32 media = gf_isom_get_media_timescale(file, 1);
  if (!count || !clock || !media || !rate || !frames)
    return GF_ISOM_INVALID_FILE;

  s64 offset = 0;
  if (gf_isom_get_edits_count(file, 1) > 1 ||
      gf_isom_get_edit_list_type(file, 1, &offset)) {
    snprintf(error, capacity,
             "Video must start at zero without gaps or complex edits");
    return GF_NOT_SUPPORTED;
  }
  GF_ISOSample *first = gf_isom_get_sample_info(file, 1, 1, NULL, NULL);
  if (!first)
    return GF_ISOM_INVALID_FILE;
  double start = (double)first->DTS + first->CTS_Offset + offset;
  gf_isom_sample_del(&first);
  if (start > 0) {
    snprintf(error, capacity, "Video starts at %.6f s, expected zero",
             start / media);
    return GF_NOT_SUPPORTED;
  }

  double duration = (double)gf_isom_get_track_duration(file, 1) / clock;
  double audio = (double)frames / rate;
  // The last video frame can extend beyond the final sample. Allow a tick
  // for container rounding and sample-rate conversion on the audio side.
  double tick = 1.0 / clock + 1.0 / rate;
  double last = (double)gf_isom_get_sample_duration(file, 1, count) / media;
  if (duration + tick < audio || duration > audio + last + tick) {
    snprintf(error, capacity,
             "Duration mismatch: video %.6f s, audio %.6f s (last frame %.6f s)",
             duration, audio, last);
    return GF_NON_COMPLIANT_BITSTREAM;
  }
  return GF_OK;
}

static GF_Err import_binaural(GF_ISOFile *file, const char *path,
                              u32 *samples_out, u64 *bytes_out,
                              char *error, u32 capacity) {
  u32 track = gf_isom_get_track_count(file) + 1;
  GF_ISOFile *bin = gf_isom_open(path, GF_ISOM_OPEN_READ, NULL);
  if (!bin)
    return GF_ISOM_INVALID_FILE;
  GF_Err e = GF_ISOM_INVALID_FILE;
  if (gf_isom_get_track_count(bin) != 1 ||
      gf_isom_get_media_type(bin, 1) != GF_ISOM_MEDIA_AUDIO ||
      gf_isom_get_sample_description_count(bin, 1) != 1 ||
      !gf_isom_is_self_contained(bin, 1, 1))
    goto done;
  u32 samples = gf_isom_get_sample_count(bin, 1);
  u64 bytes = gf_isom_get_media_data_size(bin, 1);
  if (!samples)
    goto done;
  e = check_video(file, gf_isom_get_track_duration(bin, 1),
                  gf_isom_get_timescale(bin), error, capacity);
  if (!e)
    e = align_clock(file, gf_isom_get_timescale(bin));
  if (!e) {
    GF_MediaImporter imp = {0};
    imp.dest = file;
    imp.orig = bin;
    imp.trackID = gf_isom_get_track_id(bin, 1);
    e = gf_media_import(&imp);
  }
  if (!e && (gf_isom_get_track_count(file) != track ||
             gf_isom_get_sample_count(file, track) != samples ||
             gf_isom_get_media_data_size(file, track) != bytes))
    e = GF_ISOM_INVALID_FILE;
  if (!e) {
    *samples_out = samples;
    *bytes_out = bytes;
  }
done:
  gf_isom_delete(bin);
  return e;
}

// Keep increasing video/audio IDs for readers that sort by ID. A retained
// timecode or subtitle track may already own one. GPAC updates its references
// when assigning it a free ID outside the video/audio range.
static GF_Err assign_track_id(GF_ISOFile *file, u32 track) {
  u32 owner = gf_isom_get_track_by_id(file, track);
  if (owner && owner != track) {
    u32 id = 4;
    while (gf_isom_get_track_by_id(file, id))
      ++id;
    GF_Err e = gf_isom_set_track_id(file, owner, id);
    if (e)
      return e;
  }
  return gf_isom_set_track_id(file, track, track);
}

// Position each import before adding the next one. Reordering a track can
// also renumber the other tracks after old audio slots have been removed.
static GF_Err position_audio(GF_ISOFile *file, u32 slot) {
  u32 last = gf_isom_get_track_count(file);
  if (gf_isom_get_media_type(file, last) != GF_ISOM_MEDIA_AUDIO)
    return GF_ISOM_INVALID_FILE;
  if (last == slot)
    return GF_OK;
  u32 id = gf_isom_get_track_id(file, last);
  GF_Err e = gf_isom_set_track_index(file, last, slot, NULL, NULL);
  if (!e && gf_isom_get_track_id(file, slot) != id)
    return GF_ISOM_INVALID_FILE;
  return e;
}

static GF_Err arrange_tracks(GF_ISOFile *file, Bool has_binaural,
                             Bool has_original, Bool original_first,
                             Bool original_default, Bool alternate_group) {
  u32 audio_count = (has_binaural ? 1 : 0) + (has_original ? 1 : 0);
  Bool dual = has_binaural && has_original;
  // Track numbers here are one-based positions in moov, including video.
  // Changing an enabled flag alone does not change stream order.
  if (dual && original_first) {
    GF_Err e = gf_isom_set_track_index(file, 3, 2, NULL, NULL);
    if (e)
      return e;
  }
  for (u32 track = 2; track <= 1 + audio_count; ++track) {
    Bool original = has_original && (!dual || ((track == 2) == original_first));
    Bool grouped = dual && alternate_group;
    Bool enabled = !grouped || (original == original_default);
    GF_Err e = assign_track_id(file, track);
    if (!e)
      e = gf_isom_set_handler_name(file, track,
                                   original ? "Original" : "Binaural");
    if (!e)
      e = gf_isom_set_alternate_group_id(file, track, grouped ? 1 : 0);
    if (!e)
      e = gf_isom_set_track_enabled(file, track, enabled);
    if (e)
      return e;
  }
  return gf_isom_set_interleave_time(file, gf_isom_get_timescale(file) / 2);
}

static GF_Err arrange(GF_ISOFile *file, const Input *in) {
  return arrange_tracks(file, in->dual != 0, GF_TRUE, in->original_first != 0,
                        in->original_default != 0, in->alternate_group != 0);
}

static GF_Err verify(GF_ISOFile *file, const Input *in, u32 tag, u32 pictures,
                     u32 retained) {
  u32 track = in->dual && !in->original_first ? 3 : 2;
  if (gf_isom_get_track_count(file) != retained + 1 + in->dual ||
      gf_isom_get_sample_count(file, 1) != pictures ||
      gf_isom_get_media_subtype(file, track, 1) != tag ||
      !gf_isom_get_sample_count(file, track) ||
      !gf_isom_is_self_contained(file, track, 1))
    return GF_ISOM_INVALID_FILE;
  if (in->dual) {
    Bool orig_enabled = !!gf_isom_is_track_enabled(file, track);
    Bool bin_enabled = !!gf_isom_is_track_enabled(file, 5 - track);
    if (in->alternate_group) {
      if (orig_enabled != !!in->original_default ||
          bin_enabled == !!in->original_default)
        return GF_ISOM_INVALID_FILE;
    } else if (!orig_enabled || !bin_enabled) {
      return GF_ISOM_INVALID_FILE;
    }
  }
  if (in->kind == RAW_EC3 &&
      gf_isom_get_media_data_size(file, track) != in->size)
    return GF_NON_COMPLIANT_BITSTREAM;
  u32 scale = gf_isom_get_timescale(file);
  u64 duration = gf_isom_get_track_duration(file, track);
  if (!scale)
    return GF_ISOM_INVALID_FILE;
  double frames = (double)duration * in->rate / scale;
  if (frames + 1 < in->frames || frames > in->frames + 1)
    return GF_NON_COMPLIANT_BITSTREAM;
  return GF_OK;
}

API u32 remux_abi(void) { return gf_gpac_abi_major(); }
API u32 remux_bridge_version(void) { return 4; }

static void quiet(const void *opaque, const char *stage, u64 done, u64 total) {
  (void)opaque;
  (void)stage;
  (void)done;
  (void)total;
}

// Caller serializes GPAC initialization and lifetime. On failure, the caller
// discards the entire scratch directory, never the previous destination.
API int remux_original(const Input *in, const char *video, const char *dir,
                       char *output, char *error, uint32_t capacity) {
  const u32 tags[] = {GF_ISOM_SUBTYPE_AC4, GF_ISOM_SUBTYPE_EC3, APAC,
                      GF_ISOM_SUBTYPE_AC4, GF_ISOM_SUBTYPE_EC3, APAC};
  if (in->kind > CAF_APAC || in->dual > 1 || in->alternate_group > 1 ||
      !in->rate || !in->frames)
    return -1;
  Source source = {in, 0, GF_FALSE, GF_FALSE};
  const char *step = "Initialize GPAC";
  GF_Err e = gf_sys_init(GF_MemTrackerNone, "0");
  if (e)
    return e;
  gf_set_progress_callback(NULL, quiet);
  char *name = in->kind == RAW_AC4   ? "source.ac4"
               : in->kind == RAW_EC3 ? "source.ec3"
                                     : "source.mp4";
  GF_FileIO *io =
      gf_fileio_new(name, &source, open_source, seek_source, read_source, NULL,
                    tell_source, eof_source, NULL);
  GF_ISOFile *movie = NULL;
  u32 pictures = 0;
  if (!io) {
    e = GF_OUT_OF_MEM;
    goto done;
  }
  gf_fileio_set_stats(io, in->size, in->size, GF_FILEIO_CACHE_DONE, 0);
  // A second open for a duration probe must never rewind the active reader.
  gf_fileio_tag_main_thread(io);
  step = "Open encoded video";
  movie = gf_isom_open(video, GF_ISOM_OPEN_EDIT, dir);
  if (!movie) {
    e = GF_ISOM_INVALID_FILE;
    goto done;
  }
  pictures = gf_isom_get_sample_count(movie, 1);
  if (!pictures || gf_isom_get_track_count(movie) != 1 + in->dual) {
    e = GF_ISOM_INVALID_FILE;
    goto done;
  }
  e = gf_isom_set_final_name(movie, output);
  if (!e)
    e = gf_isom_set_storage_mode(movie, GF_ISOM_STORE_DRIFT_INTERLEAVED);
  step = "Import original audio";
  if (!e)
    e = import_audio(movie, &source, io, tags[in->kind]);
  if (!e && (source.error || gf_isom_get_track_count(movie) != 2 + in->dual))
    e = GF_IO_ERR;
  if (e)
    goto done;
  step = "Set audio order";
  e = arrange(movie, in);
  if (e)
    goto done;
  step = "Write original audio";
  e = gf_isom_close(movie);
  movie = NULL;
  if (e)
    goto done;
  step = "Check audio order and duration";
  movie = gf_isom_open(output, GF_ISOM_OPEN_READ, NULL);
  e = movie ? verify(movie, in, tags[in->kind], pictures, 1)
            : GF_ISOM_INVALID_FILE;
done:
  if (movie)
    gf_isom_delete(movie);
  if (io)
    gf_fileio_del(io);
  if (e && capacity) {
    snprintf(error, capacity, "%s: %s", step, gf_error_to_string(e));
    error[capacity - 1] = 0;
  }
  gf_sys_close();
  return e;
}

// Reject incompatible video before the player spends time rendering audio.
API int remux_check_video(const char *path, u64 frames, u32 rate, char *error,
                          u32 capacity) {
  GF_Err e = gf_sys_init(GF_MemTrackerNone, "0");
  if (e)
    return e;
  GF_ISOFile *movie = gf_isom_open(path, GF_ISOM_OPEN_READ, NULL);
  e = check_video(movie, frames, rate, error, capacity);
  if (movie)
    gf_isom_delete(movie);
  if (e && capacity && !error[0])
    snprintf(error, capacity, "Check source video: %s", gf_error_to_string(e));
  gf_sys_close();
  return e;
}

// Keep track 1 video verbatim from an existing MP4/MOV while replacing all
// audio tracks with optional freshly encoded binaural and/or original audio.
API int remux_replace_audio(const Input *in, const char *video,
                            const char *binaural, const char *dir, char *output,
                            char *error, uint32_t capacity) {
  const u32 tags[] = {GF_ISOM_SUBTYPE_AC4, GF_ISOM_SUBTYPE_EC3, APAC,
                      GF_ISOM_SUBTYPE_AC4, GF_ISOM_SUBTYPE_EC3, APAC};
  Bool has_binaural = (binaural && binaural[0]) ? GF_TRUE : GF_FALSE;
  Bool has_original = in != NULL ? GF_TRUE : GF_FALSE;
  if (has_original &&
      (in->kind > CAF_APAC || in->dual != (u32)has_binaural ||
       in->alternate_group > 1 || !in->rate || !in->frames))
    return -1;
  Source source = {in, 0, GF_FALSE, GF_FALSE};
  const char *step = "Initialize GPAC";
  GF_Err e = gf_sys_init(GF_MemTrackerNone, "0");
  if (e)
    return e;
  gf_set_progress_callback(NULL, quiet);
  GF_FileIO *io = NULL;
  GF_ISOFile *movie = NULL;
  u32 pictures = 0;
  u32 bin_samples = 0;
  u64 bin_bytes = 0;
  if (has_original) {
    char *name = in->kind == RAW_AC4   ? "source.ac4"
                 : in->kind == RAW_EC3 ? "source.ec3"
                                       : "source.mp4";
    io = gf_fileio_new(name, &source, open_source, seek_source, read_source,
                       NULL, tell_source, eof_source, NULL);
    if (!io) {
      e = GF_OUT_OF_MEM;
      goto done;
    }
    gf_fileio_set_stats(io, in->size, in->size, GF_FILEIO_CACHE_DONE, 0);
    gf_fileio_tag_main_thread(io);
  }
  step = "Open source video";
  movie = gf_isom_open(video, GF_ISOM_OPEN_EDIT, dir);
  if (!movie) {
    e = GF_ISOM_INVALID_FILE;
    goto done;
  }
  u32 existing = gf_isom_get_track_count(movie);
  if (!existing || gf_isom_get_media_type(movie, 1) != GF_ISOM_MEDIA_VISUAL) {
    e = GF_ISOM_INVALID_FILE;
    goto done;
  }
  pictures = gf_isom_get_sample_count(movie, 1);
  if (!pictures) {
    e = GF_ISOM_INVALID_FILE;
    goto done;
  }
  if (has_original) {
    e = check_video(movie, in->frames, in->rate, error, capacity);
    if (e)
      goto done;
  }
  step = "Remove previous audio";
  for (u32 t = existing; t >= 2; --t) {
    if (gf_isom_get_media_type(movie, t) != GF_ISOM_MEDIA_AUDIO)
      continue;
    e = gf_isom_remove_track(movie, t);
    if (e)
      goto done;
  }
  u32 retained = gf_isom_get_track_count(movie);
  e = assign_track_id(movie, 1);
  if (e)
    goto done;
  e = gf_isom_set_final_name(movie, output);
  if (!e)
    e = gf_isom_set_storage_mode(movie, GF_ISOM_STORE_DRIFT_INTERLEAVED);
  if (e)
    goto done;
  if (has_binaural) {
    step = "Import binaural audio";
    e = import_binaural(movie, binaural, &bin_samples, &bin_bytes, error, capacity);
    if (!e)
      e = position_audio(movie, 2);
    if (e)
      goto done;
  }
  if (has_original) {
    step = "Import original audio";
    e = import_audio(movie, &source, io, tags[in->kind]);
    if (!e && (source.error ||
               gf_isom_get_track_count(movie) != retained + has_binaural + 1))
      e = GF_IO_ERR;
    if (!e)
      e = position_audio(movie, 2 + has_binaural);
    if (e)
      goto done;
  }
  step = "Set audio order";
  u32 added = (has_binaural ? 1 : 0) + (has_original ? 1 : 0);
  e = arrange_tracks(movie, has_binaural, has_original,
                     has_original ? in->original_first != 0 : GF_FALSE,
                     has_original ? in->original_default != 0 : GF_FALSE,
                     has_original ? in->alternate_group != 0 : GF_FALSE);
  if (e)
    goto done;
  step = "Write remuxed movie";
  e = gf_isom_close(movie);
  movie = NULL;
  if (e)
    goto done;
  step = "Check remuxed tracks";
  movie = gf_isom_open(output, GF_ISOM_OPEN_READ, NULL);
  if (!movie) {
    e = GF_ISOM_INVALID_FILE;
    goto done;
  }
  if (gf_isom_get_track_count(movie) != retained + added ||
      gf_isom_get_sample_count(movie, 1) != pictures) {
    e = GF_ISOM_INVALID_FILE;
    goto done;
  }
  if (has_binaural) {
    u32 bin_track = (has_original && in->original_first) ? 3 : 2;
    if (gf_isom_get_sample_count(movie, bin_track) != bin_samples ||
        gf_isom_get_media_data_size(movie, bin_track) != bin_bytes ||
        !gf_isom_is_self_contained(movie, bin_track, 1) ||
        (!has_original && !gf_isom_is_track_enabled(movie, bin_track))) {
      e = GF_ISOM_INVALID_FILE;
      goto done;
    }
  }
  if (has_original)
    e = verify(movie, in, tags[in->kind], pictures, retained);
done:
  if (movie)
    gf_isom_delete(movie);
  if (io)
    gf_fileio_del(io);
  if (e && capacity && !error[0]) {
    snprintf(error, capacity, "%s: %s", step, gf_error_to_string(e));
    error[capacity - 1] = 0;
  }
  gf_sys_close();
  return e;
}
