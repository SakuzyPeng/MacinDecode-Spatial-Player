// Media I/O bridge. All contexts belong to a single export, including the RPU
// queue keyed by presentation timestamp. No process-global FFmpeg settings.
#include "../../scripts/native/video-export/rpu_nal.h"
#include <errno.h>
#include <libavcodec/avcodec.h>
#include <libavcodec/bsf.h>
#include <libavformat/avformat.h>
#include <libavutil/channel_layout.h>
#include <libavutil/dovi_meta.h>
#include <libavutil/intreadwrite.h>
#include <libavutil/opt.h>
#include <math.h>
#include <stdint.h>
#include <string.h>
#ifdef _WIN32
#define API __declspec(dllexport)
#else
#define API __attribute__((visibility("default")))
#endif

typedef struct {
  int width, height, fps, prores, hdr, dv_level, audio_rate, audio_codec,
      faststart;
  int64_t bitrate;
} Options;

typedef struct Metadata {
  struct Metadata *next;
  int64_t pts;
  int bytes;
  uint8_t data[];
} Metadata;

typedef struct Writer {
  Options opt;
  AVFormatContext *file;
  AVStream *vs, *as;
  AVCodecContext *vc, *ac;
  AVFrame *video, *audio;
  AVPacket *packet;
  AVBSFContext *vui;
  int audio_fill, header;
  int64_t audio_pts, written;
  Metadata *metadata;
  AVPacket **pending;
  unsigned pending_count;
} Writer;

API void writer_free(Writer *w) {
  if (!w)
    return;
  if (w->file)
    avio_closep(&w->file->pb);
  avformat_free_context(w->file);
  av_frame_free(&w->video);
  av_frame_free(&w->audio);
  av_packet_free(&w->packet);
  av_bsf_free(&w->vui);
  avcodec_free_context(&w->vc);
  avcodec_free_context(&w->ac);
  while (w->metadata) {
    Metadata *next = w->metadata->next;
    av_free(w->metadata);
    w->metadata = next;
  }
  for (unsigned i = 0; i < w->pending_count; i++)
    av_packet_free(&w->pending[i]);
  av_free(w->pending);
  av_free(w);
}

API void writer_error(int code, char *buf, size_t len) {
  av_strerror(code, buf, len);
}

API int writer_check_encoder(const char *name) {
  return avcodec_find_encoder_by_name(name) ? 0 : AVERROR_ENCODER_NOT_FOUND;
}

static int alloc_video_frame(AVFrame *f, const AVCodecContext *v) {
  av_frame_unref(f);
  f->width = v->width;
  f->height = v->height;
  f->format = v->pix_fmt;
  f->color_trc = v->color_trc;
  f->colorspace = v->colorspace;
  f->color_primaries = v->color_primaries;
  f->color_range = v->color_range;
  f->chroma_location = v->chroma_sample_location;
  return av_frame_get_buffer(f, 32);
}

static int open_video(Writer *w, const char *name) {
  const Options *o = &w->opt;
  const AVCodec *codec = avcodec_find_encoder_by_name(name);
  if (!codec)
    return AVERROR_ENCODER_NOT_FOUND;
  AVCodecContext *v = w->vc = avcodec_alloc_context3(codec);
  if (!v)
    return AVERROR(ENOMEM);
  int p210 = o->prores && !strcmp(name, "prores_videotoolbox");
  v->width = o->width;
  v->height = o->height;
  v->framerate = (AVRational){o->fps, 1};
  v->time_base = (AVRational){1, o->fps};
  v->pix_fmt = p210        ? AV_PIX_FMT_P210LE
               : o->prores ? AV_PIX_FMT_YUV422P10LE
                           : AV_PIX_FMT_P010LE;
  v->profile = o->prores ? AV_PROFILE_PRORES_STANDARD : AV_PROFILE_HEVC_MAIN_10;
  v->color_range = AVCOL_RANGE_MPEG;
  v->color_primaries = o->hdr ? AVCOL_PRI_BT2020 : AVCOL_PRI_BT709;
  v->color_trc = o->hdr ? AVCOL_TRC_ARIB_STD_B67 : AVCOL_TRC_BT709;
  v->colorspace = o->hdr ? AVCOL_SPC_BT2020_NCL : AVCOL_SPC_BT709;
  v->chroma_sample_location = AVCHROMA_LOC_LEFT;
  v->bit_rate = o->bitrate;
  v->gop_size = 2 * o->fps;
  v->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
  if (o->prores)
    av_opt_set(v->priv_data, "profile", "standard", 0);
  if (!strcmp(name, "prores_ks"))
    v->thread_count = 0;
  if (!strcmp(name, "hevc_videotoolbox") ||
      !strcmp(name, "prores_videotoolbox"))
    av_opt_set_int(v->priv_data, "allow_sw", 0, 0);
  if (!strcmp(name, "hevc_mf"))
    av_opt_set_int(v->priv_data, "hw_encoding", 1, 0);
  int rc = avcodec_open2(v, codec, NULL);
  if (rc < 0)
    return rc;
  AVFrame *f = w->video = av_frame_alloc();
  if (!f)
    return AVERROR(ENOMEM);
  rc = alloc_video_frame(f, v);
  if (rc < 0)
    return rc;
  return avcodec_parameters_from_context(w->vs->codecpar, v);
}

static int open_audio(Writer *w) {
  static const enum AVCodecID ids[] = {AV_CODEC_ID_NONE, AV_CODEC_ID_AAC,
                                       AV_CODEC_ID_ALAC, AV_CODEC_ID_FLAC};
  int kind = w->opt.audio_codec;
  if (!kind)
    return 0;
  if (kind < 1 || kind > 3 || (kind == 3 && w->opt.prores))
    return AVERROR(EINVAL);
  const AVCodec *codec = avcodec_find_encoder(ids[kind]);
  if (!codec)
    return AVERROR_ENCODER_NOT_FOUND;
  w->as = avformat_new_stream(w->file, NULL);
  AVCodecContext *a = w->ac = avcodec_alloc_context3(codec);
  if (!w->as || !a)
    return AVERROR(ENOMEM);
  av_channel_layout_default(&a->ch_layout, 2);
  a->sample_rate = w->opt.audio_rate;
  a->time_base = (AVRational){1, a->sample_rate};
  a->sample_fmt = kind == 1   ? AV_SAMPLE_FMT_FLTP
                  : kind == 2 ? AV_SAMPLE_FMT_S32P
                              : AV_SAMPLE_FMT_S32;
  if (kind == 1)
    a->bit_rate = 320000;
  else
    a->bits_per_raw_sample = 24;
  a->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
  int rc = avcodec_open2(a, codec, NULL);
  if (rc < 0)
    return rc;
  w->as->time_base = a->time_base;
  rc = avcodec_parameters_from_context(w->as->codecpar, a);
  if (rc < 0)
    return rc;
  AVFrame *f = w->audio = av_frame_alloc();
  if (!f)
    return AVERROR(ENOMEM);
  f->nb_samples = a->frame_size;
  f->sample_rate = a->sample_rate;
  f->format = a->sample_fmt;
  av_channel_layout_default(&f->ch_layout, 2);
  return av_frame_get_buffer(f, 0);
}

// Players that read the HEVC bitstream rather than the container's colr box
// take colour from the SPS VUI, and not every hardware encoder writes the VUI
// from the codec context. Rewrite it on every HEVC path, extradata included,
// so the bitstream and the container cannot disagree.
static int open_vui(Writer *w, AVCodecParameters *par) {
  const AVBitStreamFilter *f = av_bsf_get_by_name("hevc_metadata");
  if (!f)
    return AVERROR_BSF_NOT_FOUND;
  int rc = av_bsf_alloc(f, &w->vui);
  if (rc < 0)
    return rc;
  int hdr = w->opt.hdr;
  void *o = w->vui->priv_data;
  if ((rc = avcodec_parameters_copy(w->vui->par_in, par)) < 0 ||
      (rc = av_opt_set_int(o, "colour_primaries",
                           hdr ? AVCOL_PRI_BT2020 : AVCOL_PRI_BT709, 0)) < 0 ||
      (rc = av_opt_set_int(o, "transfer_characteristics",
                           hdr ? AVCOL_TRC_ARIB_STD_B67 : AVCOL_TRC_BT709,
                           0)) < 0 ||
      (rc = av_opt_set_int(o, "matrix_coefficients",
                           hdr ? AVCOL_SPC_BT2020_NCL : AVCOL_SPC_BT709, 0)) <
          0 ||
      (rc = av_opt_set_int(o, "video_full_range_flag", 0, 0)) < 0 ||
      (rc = av_opt_set_int(o, "chroma_sample_loc_type",
                           AVCHROMA_LOC_LEFT - 1, 0)) < 0)
    return rc;
  w->vui->time_base_in = (AVRational){1, w->opt.fps};
  if ((rc = av_bsf_init(w->vui)) < 0)
    return rc;
  // Only the parameter sets change; keep the tag and side data set here.
  const AVCodecParameters *out = w->vui->par_out;
  if (!out->extradata_size)
    return 0;
  uint8_t *extradata =
      av_mallocz(out->extradata_size + AV_INPUT_BUFFER_PADDING_SIZE);
  if (!extradata)
    return AVERROR(ENOMEM);
  memcpy(extradata, out->extradata, out->extradata_size);
  av_free(par->extradata);
  par->extradata = extradata;
  par->extradata_size = out->extradata_size;
  return 0;
}

static int write_header(Writer *w) {
  AVCodecParameters *par = w->vs->codecpar;
  par->color_range = AVCOL_RANGE_MPEG;
  par->color_primaries = w->opt.hdr ? AVCOL_PRI_BT2020 : AVCOL_PRI_BT709;
  par->color_trc = w->opt.hdr ? AVCOL_TRC_ARIB_STD_B67 : AVCOL_TRC_BT709;
  par->color_space = w->opt.hdr ? AVCOL_SPC_BT2020_NCL : AVCOL_SPC_BT709;
  par->chroma_location = AVCHROMA_LOC_LEFT;
  if (!w->opt.prores) {
    int rc = open_vui(w, par);
    if (rc < 0)
      return rc;
  }
  if (!w->opt.prores)
    par->codec_tag = MKTAG('h', 'v', 'c', '1');
  if (w->opt.dv_level) {
    size_t bytes;
    AVDOVIDecoderConfigurationRecord *d = av_dovi_alloc(&bytes);
    if (!d)
      return AVERROR(ENOMEM);
    d->dv_version_major = 1;
    d->dv_level = w->opt.dv_level;
    d->dv_profile = 8;
    d->rpu_present_flag = d->bl_present_flag = 1;
    d->dv_bl_signal_compatibility_id = 4;
    if (!av_packet_side_data_add(&par->coded_side_data,
                                 &par->nb_coded_side_data,
                                 AV_PKT_DATA_DOVI_CONF, d, bytes, 0)) {
      av_free(d);
      return AVERROR(ENOMEM);
    }
    w->file->strict_std_compliance = FF_COMPLIANCE_UNOFFICIAL;
  }
  // The default millisecond movie clock rounds AAC priming edits before
  // remux. Keep exact sample and frame boundaries for the second track.
  int rate = w->opt.audio_rate > 0 ? w->opt.audio_rate : 48000;
  int rc = av_opt_set_int(w->file->priv_data, "movie_timescale",
                          rate / av_gcd(rate, w->opt.fps) * w->opt.fps, 0);
  if (rc < 0)
    return rc;
  AVDictionary *mux_opts = NULL;
  if (!w->opt.prores && w->opt.faststart)
    av_dict_set(&mux_opts, "movflags", "+faststart", 0);
  rc = avformat_write_header(w->file, &mux_opts);
  av_dict_free(&mux_opts);
  if (rc < 0)
    return rc;
  w->header = 1;
  for (unsigned i = 0; i < w->pending_count; i++) {
    AVPacket *p = w->pending[i];
    av_packet_rescale_ts(p, w->ac->time_base, w->as->time_base);
    rc = av_interleaved_write_frame(w->file, p);
    av_packet_free(&w->pending[i]);
    if (rc < 0)
      return rc;
  }
  w->pending_count = 0;
  return 0;
}

// Some drivers accept Main 10 at open time but reject the first input
// surface. Exercise that surface in a disposable session before selecting it.
API int writer_probe(const Options *o, const char *name) {
  Writer *w = av_mallocz(sizeof(*w));
  if (!w)
    return AVERROR(ENOMEM);
  w->opt = *o;
  int rc = avformat_alloc_output_context2(&w->file, NULL,
                                          o->prores ? "mov" : "mp4", NULL);
  AVPacket *p = av_packet_alloc();
  if (rc >= 0 && (!p || !(w->vs = avformat_new_stream(w->file, NULL))))
    rc = AVERROR(ENOMEM);
  if (rc >= 0)
    rc = open_video(w, name);
  if (rc >= 0) {
    AVFrame *frame = w->video;
    int planes = frame->format == AV_PIX_FMT_YUV422P10LE ? 3 : 2;
    int shift = frame->format == AV_PIX_FMT_YUV422P10LE ? 0 : 6;
    for (int plane = 0; plane < planes; plane++) {
      int rows = plane && frame->format == AV_PIX_FMT_P010LE
                     ? frame->height / 2
                     : frame->height;
      int cols = plane && planes == 3 ? frame->width / 2 : frame->width;
      uint16_t val = (uint16_t)((plane ? 512 : 64) << shift);
      for (int y = 0; y < rows; y++) {
        uint16_t *row =
            (uint16_t *)(frame->data[plane] + y * frame->linesize[plane]);
        for (int x = 0; x < cols; x++)
          row[x] = val;
      }
    }
    frame->pts = 0;
    rc = avcodec_send_frame(w->vc, frame);
    if (rc >= 0)
      rc = avcodec_receive_packet(w->vc, p);
    if (rc == AVERROR(EAGAIN)) {
      rc = avcodec_send_frame(w->vc, NULL);
      if (rc >= 0)
        rc = avcodec_receive_packet(w->vc, p);
    }
    if (rc >= 0 && !p->size)
      rc = AVERROR_INVALIDDATA;
  }
  av_packet_free(&p);
  writer_free(w);
  return rc;
}

API int writer_open(const Options *o, const char *path, const char *encoder,
                    Writer **result) {
  Writer *w = *result = av_mallocz(sizeof(*w));
  if (!w)
    return AVERROR(ENOMEM);
  w->opt = *o;
  int rc = avformat_alloc_output_context2(&w->file, NULL,
                                          o->prores ? "mov" : "mp4", path);
  if (rc < 0)
    return rc;
  w->vs = avformat_new_stream(w->file, NULL);
  if (!w->vs)
    return AVERROR(ENOMEM);
  w->vs->time_base = (AVRational){1, o->fps};
  w->vs->avg_frame_rate = (AVRational){o->fps, 1};
  if (encoder[0] && (rc = open_video(w, encoder)) < 0)
    return rc;
  if ((rc = open_audio(w)) < 0)
    return rc;
  if ((rc = avio_open(&w->file->pb, path, AVIO_FLAG_WRITE)) < 0)
    return rc;
  return encoder[0] ? write_header(w) : 0;
}

API int writer_open_audio(const Options *o, const char *path, Writer **result) {
  Writer *w = *result = av_mallocz(sizeof(*w));
  if (!w)
    return AVERROR(ENOMEM);
  w->opt = *o;
  if (!o->audio_codec || o->audio_rate <= 0)
    return AVERROR(EINVAL);
  int rc = avformat_alloc_output_context2(&w->file, NULL,
                                          o->prores ? "mov" : "mp4", path);
  if (rc < 0)
    return rc;
  if ((rc = open_audio(w)) < 0)
    return rc;
  if ((rc = avio_open(&w->file->pb, path, AVIO_FLAG_WRITE)) < 0)
    return rc;
  int rate = o->audio_rate;
  int fps = o->fps > 0 ? o->fps : 60;
  rc = av_opt_set_int(w->file->priv_data, "movie_timescale",
                      rate / av_gcd(rate, fps) * fps, 0);
  if (rc < 0)
    return rc;
  rc = avformat_write_header(w->file, NULL);
  if (rc < 0)
    return rc;
  w->header = 1;
  return 0;
}

API int writer_metadata(Writer *w, int64_t pts, const uint8_t *data,
                        size_t size) {
  if (!size)
    return 0;
  if (pts - w->written > 512)
    return AVERROR(ENOBUFS);
  if (size > 65535)
    return AVERROR(EINVAL);
  Metadata *m = av_malloc(sizeof(*m) + size);
  if (!m)
    return AVERROR(ENOMEM);
  m->pts = pts;
  m->bytes = (int)size;
  memcpy(m->data, data, size);
  m->next = w->metadata;
  w->metadata = m;
  return 0;
}

static int write_video(Writer *w, AVPacket *p) {
  if (w->vui) {
    // hevc_metadata is one packet in, one packet out.
    int rc = av_bsf_send_packet(w->vui, p);
    if (rc < 0 || (rc = av_bsf_receive_packet(w->vui, p)) < 0)
      return rc;
  }
  if (w->opt.dv_level) {
    Metadata **link = &w->metadata;
    while (*link && (*link)->pts != p->pts)
      link = &(*link)->next;
    if (!*link)
      return AVERROR_INVALIDDATA;
    Metadata *m = *link;
    int rc = replace_rpu(p, w->vs->codecpar, m->data, m->bytes);
    if (rc < 0)
      return rc;
    *link = m->next;
    av_free(m);
  }
  p->duration = 1;
  p->stream_index = w->vs->index;
  av_packet_rescale_ts(p, (AVRational){1, w->opt.fps}, w->vs->time_base);
  w->written++;
  return av_interleaved_write_frame(w->file, p);
}

static int encode(Writer *w, AVCodecContext *c, AVFrame *f) {
  int rc = avcodec_send_frame(c, f);
  if (rc < 0)
    return rc;
  if (!w->packet && !(w->packet = av_packet_alloc()))
    return AVERROR(ENOMEM);
  AVPacket *p = w->packet;
  while ((rc = avcodec_receive_packet(c, p)) >= 0) {
    if (c == w->vc)
      rc = write_video(w, p);
    else {
      p->stream_index = w->as->index;
      if (!w->header) {
        // Only during external encoder startup, until its first fragment
        // arrives.
        if (w->pending_count >= 8192) {
          rc = AVERROR(ENOBUFS);
          break;
        }
        AVPacket *copy = av_packet_clone(p);
        if (!copy) {
          rc = AVERROR(ENOMEM);
          break;
        }
        int count = (int)w->pending_count;
        rc = av_dynarray_add_nofree(&w->pending, &count, copy);
        if (rc < 0)
          av_packet_free(&copy);
        w->pending_count = count;
      } else {
        av_packet_rescale_ts(p, c->time_base, w->as->time_base);
        rc = av_interleaved_write_frame(w->file, p);
      }
    }
    av_packet_unref(p);
    if (rc < 0)
      break;
  }
  av_packet_unref(p);
  return rc == AVERROR(EAGAIN) || rc == AVERROR_EOF ? 0 : rc;
}

API int writer_video(Writer *w, const uint8_t *data, size_t bytes,
                     int64_t index) {
  AVFrame *f = w->video;
  int full = w->opt.prores;
  if (!f || bytes != (size_t)f->width * f->height * (full ? 4 : 3))
    return AVERROR(EINVAL);
  if (!av_frame_is_writable(f)) {
    int rc = alloc_video_frame(f, w->vc);
    if (rc < 0)
      return rc;
  }
  int planes = f->format == AV_PIX_FMT_YUV422P10LE ? 3 : 2;
  for (int plane = 0; plane < planes; plane++) {
    int rows =
        plane && f->format == AV_PIX_FMT_P010LE ? f->height / 2 : f->height;
    int stride = plane && planes == 3 ? f->width : 2 * f->width;
    if (f->linesize[plane] == stride) {
      size_t plane_bytes = (size_t)rows * (size_t)stride;
      memcpy(f->data[plane], data, plane_bytes);
      data += plane_bytes;
    } else {
      for (int y = 0; y < rows; y++, data += stride)
        memcpy(f->data[plane] + y * f->linesize[plane], data, stride);
    }
  }
  f->pts = index;
  return encode(w, w->vc, f);
}

static int submit_audio(Writer *w) {
  AVFrame *f = w->audio;
  f->pts = w->audio_pts;
  f->nb_samples = w->audio_fill;
  w->audio_pts += w->audio_fill;
  w->audio_fill = 0;
  int rc = encode(w, w->ac, f);
  f->nb_samples = w->ac->frame_size;
  return rc;
}

API int writer_audio(Writer *w, const float *pcm, size_t frames) {
  if (!w->ac)
    return AVERROR(EINVAL);
  while (frames) {
    if (!w->audio_fill) {
      int rc = av_frame_make_writable(w->audio);
      if (rc < 0)
        return rc;
    }
    int n = w->ac->frame_size - w->audio_fill;
    if ((size_t)n > frames)
      n = (int)frames;
    for (int i = 0; i < n; i++)
      for (int ch = 0; ch < 2; ch++) {
        float x = *pcm++;
        if (!isfinite(x))
          return AVERROR_INVALIDDATA;
        int k = w->audio_fill + i;
        if (w->ac->sample_fmt == AV_SAMPLE_FMT_FLTP)
          ((float *)w->audio->data[ch])[k] = x;
        else {
          int v = (int)llrint(fmin(8388607.0,
                                   fmax(-8388608.0, (double)x * 8388608.0))) *
                  256;
          if (w->ac->sample_fmt == AV_SAMPLE_FMT_S32P)
            ((int32_t *)w->audio->data[ch])[k] = v;
          else
            ((int32_t *)w->audio->data[0])[2 * k + ch] = v;
        }
      }
    frames -= n;
    w->audio_fill += n;
    if (w->audio_fill == w->ac->frame_size) {
      int rc = submit_audio(w);
      if (rc < 0)
        return rc;
    }
  }
  return 0;
}

API int writer_finish(Writer *w, int64_t expected) {
  int rc;
  if (!w->header)
    return AVERROR_INVALIDDATA;
  if (w->vc && (rc = encode(w, w->vc, NULL)) < 0)
    return rc;
  if (w->metadata || w->written != expected)
    return AVERROR_INVALIDDATA;
  if (w->ac) {
    if (w->audio_fill && (rc = submit_audio(w)) < 0)
      return rc;
    if ((rc = encode(w, w->ac, NULL)) < 0)
      return rc;
  }
  if ((rc = av_write_trailer(w->file)) < 0)
    return rc;
  return avio_closep(&w->file->pb);
}

// External x265 writes fragmented MP4 to stdout. This callback demuxer
// preserves composition times across B-frame reordering without a temporary
// video file.
typedef int (*ReadBytes)(void *, uint8_t *, int);
typedef int (*SendPacket)(void *, const AVCodecParameters *, const AVPacket *,
                          int64_t, int64_t);
API int writer_read_fragments(void *io, ReadBytes read, SendPacket send,
                              int fps) {
  AVFormatContext *fc = avformat_alloc_context();
  if (!fc)
    return AVERROR(ENOMEM);
  unsigned char *buf = av_malloc(32768);
  AVIOContext *pb =
      buf ? avio_alloc_context(buf, 32768, 0, io, read, NULL, NULL) : NULL;
  if (!pb) {
    av_free(buf);
    avformat_free_context(fc);
    return AVERROR(ENOMEM);
  }
  fc->pb = pb;
  fc->flags |= AVFMT_FLAG_CUSTOM_IO;
  int rc = avformat_open_input(&fc, NULL, av_find_input_format("mov"), NULL);
  AVPacket *p = av_packet_alloc();
  if (rc >= 0 && (!p || fc->nb_streams != 1 ||
                  fc->streams[0]->codecpar->codec_id != AV_CODEC_ID_HEVC))
    rc = AVERROR_INVALIDDATA;
  int64_t first = AV_NOPTS_VALUE;
  while (rc >= 0 && (rc = av_read_frame(fc, p)) >= 0) {
    AVStream *s = fc->streams[0];
    if (first == AV_NOPTS_VALUE)
      first = p->pts;
    int64_t pts =
        av_rescale_q(p->pts - first, s->time_base, (AVRational){1, fps});
    int64_t dts =
        av_rescale_q(p->dts - first, s->time_base, (AVRational){1, fps});
    rc = send(io, s->codecpar, p, pts, dts);
    av_packet_unref(p);
  }
  av_packet_free(&p);
  avformat_close_input(&fc);
  av_freep(&pb->buffer);
  avio_context_free(&pb);
  return rc == AVERROR_EOF ? 0 : rc;
}

API int writer_external_packet(Writer *w, const AVCodecParameters *par,
                               AVPacket *packet, int64_t pts, int64_t dts) {
  if (!w->header) {
    int rc = avcodec_parameters_copy(w->vs->codecpar, par);
    if (rc < 0 || (rc = write_header(w)) < 0)
      return rc;
  }
  packet->pts = pts;
  packet->dts = dts;
  return write_video(w, packet);
}

// Keep FFmpeg-owned allocations on the same side of the module boundary.
typedef struct {
  AVCodecParameters *par;
  AVPacket *packet;
} OwnedPacket;
API OwnedPacket *writer_clone_packet(const AVCodecParameters *par,
                                     const AVPacket *packet) {
  OwnedPacket *owned = av_mallocz(sizeof(*owned));
  if (!owned)
    return NULL;
  owned->par = avcodec_parameters_alloc();
  owned->packet = av_packet_clone(packet);
  if (owned->par && owned->packet &&
      avcodec_parameters_copy(owned->par, par) >= 0)
    return owned;
  avcodec_parameters_free(&owned->par);
  av_packet_free(&owned->packet);
  av_free(owned);
  return NULL;
}
API void writer_free_packet(OwnedPacket *p) {
  avcodec_parameters_free(&p->par);
  av_packet_free(&p->packet);
  av_free(p);
}
API int writer_import(Writer *w, OwnedPacket *p, int64_t pts, int64_t dts) {
  return writer_external_packet(w, p->par, p->packet, pts, dts);
}
