#ifndef SPATIAL_EXPORT_RPU_NAL_H
#define SPATIAL_EXPORT_RPU_NAL_H
#include <libavcodec/avcodec.h>
#include <string.h>

// VideoToolbox can emit an RPU of its own for HLG input. Keep every
// non-RPU NAL (including suffix SEI), and insert our single measured RPU
// before the end-of-sequence/end-of-bitstream markers when present.
static int start_code(const uint8_t *p, int available) {
  if (available >= 3 && !p[0] && !p[1]) {
    if (p[2] == 1)
      return 3;
    if (available >= 4 && !p[2] && p[3] == 1)
      return 4;
  }
  return 0;
}
static int replace_rpu(AVPacket *p, const AVCodecParameters *par,
                       const uint8_t *rpu, int rpu_size) {
  int prefix = par->extradata_size >= 23 && par->extradata[0] == 1
                   ? (par->extradata[21] & 3) + 1
                   : 0;
  int header = prefix ? prefix : 4;
  if (prefix < 4 && prefix && (unsigned)rpu_size >= (1u << (prefix * 8)))
    return AVERROR_INVALIDDATA;
  int original = p->size, src = 0, dst = 0, before_end = -1, vcl = 0;
  int rc = av_grow_packet(p, header + rpu_size);
  if (rc < 0)
    return rc;
  while (src < original) {
    int lead = prefix ? prefix : start_code(p->data + src, original - src);
    if (!lead || original - src < lead + 2)
      return AVERROR_INVALIDDATA;
    int next = src + lead;
    int type = (p->data[next] >> 1) & 63;
    if (prefix) {
      unsigned n = 0;
      for (int j = 0; j < lead; j++)
        n = (n << 8) | p->data[src + j];
      if (n < 2 || n > (unsigned)(original - next))
        return AVERROR_INVALIDDATA;
      next += (int)n;
    } else {
      next += 2;
      while (next < original && !start_code(p->data + next, original - next))
        next++;
    }
    if (type < 32)
      vcl = 1;
    if (type != 62) {
      if (before_end < 0 && (type == 36 || type == 37))
        before_end = dst;
      if (src != dst)
        memmove(p->data + dst, p->data + src, next - src);
      dst += next - src;
    }
    src = next;
  }
  if (!vcl)
    return AVERROR_INVALIDDATA;
  int at = before_end < 0 ? dst : before_end;
  memmove(p->data + at + header + rpu_size, p->data + at, dst - at);
  unsigned length = prefix ? (unsigned)rpu_size : 1;
  for (int j = header - 1; j >= 0; j--) {
    p->data[at + j] = (uint8_t)length;
    length >>= 8;
  }
  memcpy(p->data + at + header, rpu, rpu_size);
  av_shrink_packet(p, dst + header + rpu_size);
  return 0;
}

#endif
