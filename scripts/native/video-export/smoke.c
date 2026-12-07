// Encode short synthetic fixtures against the packaged libraries. The RPU
// metadata here is a constant test vector, not content-derived mastering data.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/dovi_meta.h>
#include <libavutil/intreadwrite.h>
#include <libavutil/opt.h>
#include <libdovi/rpu_parser.h>

enum { WIDTH = 256, HEIGHT = 144, FRAMES = 3 };

static void check(int status, const char *operation) {
    if (status < 0) {
        char error[AV_ERROR_MAX_STRING_SIZE];
        av_strerror(status, error, sizeof(error));
        fprintf(stderr, "%s: %s\n", operation, error);
        exit(1);
    }
}

static void set_dovi_configuration(AVCodecParameters *par) {
    size_t size;
    AVDOVIDecoderConfigurationRecord *config = av_dovi_alloc(&size);
    if (!config) exit(1);
    config->dv_version_major = 1;
    config->dv_profile = 8;
    config->dv_level = 1;
    config->bl_present_flag = config->rpu_present_flag = 1;
    config->dv_bl_signal_compatibility_id = 4;
    if (!av_packet_side_data_add(&par->coded_side_data, &par->nb_coded_side_data,
                                 AV_PKT_DATA_DOVI_CONF, config, size, 0)) exit(1);
}

static void add_rpu(AVPacket *packet, DoviRpuOpaque *rpu, int length_prefixed) {
    const DoviData *data = dovi_write_unspec62_nalu(rpu);
    if (!data || data->len > 4096) exit(1);
    int end = packet->size;
    check(av_grow_packet(packet, 4 + (int)data->len), "append RPU");
    AV_WB32(packet->data + end, length_prefixed ? data->len : 1);
    memcpy(packet->data + end + 4, data->data, data->len);
    dovi_data_free(data);
}

static void paint(AVFrame *frame, int index) {
    check(av_frame_make_writable(frame), "prepare frame");
    int p010 = frame->format == AV_PIX_FMT_P010LE;
    for (int plane = 0; plane < (p010 ? 2 : 3); ++plane) {
        int width = plane && !p010 ? WIDTH / 2 : WIDTH;
        int height = plane && p010 ? HEIGHT / 2 : HEIGHT;
        for (int y = 0; y < height; ++y) {
            uint16_t *row = (uint16_t *)(frame->data[plane] + y * frame->linesize[plane]);
            for (int x = 0; x < width; ++x) {
                int sample = plane ? 512 : 64 + (x * 3 + index * 11) % 877;
                row[x] = (uint16_t)(p010 ? sample << 6 : sample);
            }
        }
    }
}

int main(int argc, char **argv) {
    if (argc != 4) {
        fprintf(stderr, "usage: smoke encoder sdr|dv84|prores422 output\n");
        return 2;
    }
    int dv = !strcmp(argv[2], "dv84");
    int prores = !strcmp(argv[2], "prores422");
    if (!dv && !prores && strcmp(argv[2], "sdr")) return 2;
    const AVCodec *codec = avcodec_find_encoder_by_name(argv[1]);
    if (!codec || !avcodec_find_encoder(AV_CODEC_ID_AAC) ||
        avcodec_find_encoder(AV_CODEC_ID_AV1)) return 1;

    AVFormatContext *mux = NULL;
    check(avformat_alloc_output_context2(&mux, NULL, prores ? "mov" : "mp4", argv[3]), "output");
    AVStream *stream = avformat_new_stream(mux, NULL);
    AVCodecContext *enc = avcodec_alloc_context3(codec);
    if (!stream || !enc) return 1;
    enc->width = WIDTH;
    enc->height = HEIGHT;
    enc->time_base = (AVRational){1, 24};
    enc->framerate = (AVRational){24, 1};
    enc->pix_fmt = prores ? AV_PIX_FMT_YUV422P10LE : AV_PIX_FMT_P010LE;
    enc->profile = prores ? AV_PROFILE_PRORES_STANDARD : AV_PROFILE_HEVC_MAIN_10;
    enc->color_range = AVCOL_RANGE_MPEG;
    enc->color_trc = dv ? AVCOL_TRC_ARIB_STD_B67 : AVCOL_TRC_BT709;
    enc->colorspace = dv ? AVCOL_SPC_BT2020_NCL : AVCOL_SPC_BT709;
    enc->color_primaries = dv ? AVCOL_PRI_BT2020 : AVCOL_PRI_BT709;
    enc->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
    enc->bit_rate = 2000000;
    if (prores) check(av_opt_set(enc->priv_data, "profile", "standard", 0), "ProRes 422");
    check(avcodec_open2(enc, codec, NULL), "open encoder");
    check(avcodec_parameters_from_context(stream->codecpar, enc), "stream parameters");
    stream->time_base = enc->time_base;
    if (!prores) stream->codecpar->codec_tag = MKTAG('h','v','c','1');
    const DoviRpuOpaqueList *rpus = NULL;
    if (dv) {
        rpus = dovi_generate_from_json("{\"profile\":\"8.4\",\"length\":3,\"shots\":[{\"start\":0,\"duration\":3}]}");
        if (!rpus || rpus->error || rpus->len != FRAMES) {
            fprintf(stderr, "RPU generation: %s\n", rpus && rpus->error ? rpus->error : "unexpected count");
            return 1;
        }
        set_dovi_configuration(stream->codecpar);
        mux->strict_std_compliance = FF_COMPLIANCE_UNOFFICIAL;
    }
    check(avio_open(&mux->pb, argv[3], AVIO_FLAG_WRITE), "open file");
    check(avformat_write_header(mux, NULL), "write header");
    AVFrame *frame = av_frame_alloc();
    AVPacket *packet = av_packet_alloc();
    if (!frame || !packet) return 1;
    frame->width = WIDTH;
    frame->height = HEIGHT;
    frame->format = enc->pix_fmt;
    frame->color_trc = enc->color_trc;
    frame->colorspace = enc->colorspace;
    frame->color_primaries = enc->color_primaries;
    frame->color_range = enc->color_range;
    check(av_frame_get_buffer(frame, 32), "allocate planes");
    int written = 0;
    for (int i = 0; i <= FRAMES; ++i) {
        if (i < FRAMES) {
            paint(frame, i);
            frame->pts = i;
        }
        check(avcodec_send_frame(enc, i < FRAMES ? frame : NULL), "submit frame");
        for (;;) {
            int ret = avcodec_receive_packet(enc, packet);
            if (ret == AVERROR(EAGAIN) || ret == AVERROR_EOF) break;
            check(ret, "receive packet");
            if (dv) {
                if (packet->pts < 0 || packet->pts >= FRAMES) return 1;
                add_rpu(packet, rpus->list[packet->pts],
                        enc->extradata_size > 0 && enc->extradata[0] == 1);
            }
            packet->duration = 1;
            av_packet_rescale_ts(packet, enc->time_base, stream->time_base);
            packet->stream_index = stream->index;
            check(av_interleaved_write_frame(mux, packet), "write packet");
            ++written;
        }
    }
    check(av_write_trailer(mux), "write trailer");
    check(avio_closep(&mux->pb), "close file");
    av_frame_free(&frame);
    av_packet_free(&packet);
    avcodec_free_context(&enc);
    avformat_free_context(mux);
    if (rpus) dovi_rpu_list_free(rpus);
    return written == FRAMES ? 0 : 1;
}
