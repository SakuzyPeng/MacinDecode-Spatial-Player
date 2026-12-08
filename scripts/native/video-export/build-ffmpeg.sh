#!/usr/bin/env bash
# Run from an out-of-tree build directory. FF_SOURCE points to FFmpeg 9.1.
set -eu
args=(--prefix=/ --enable-shared --disable-static --disable-programs --disable-doc
      --disable-debug --disable-network --disable-autodetect --disable-everything
      --disable-avfilter --disable-avdevice --enable-muxer=mov,mp4
      --enable-protocol=file --enable-demuxer=mov --enable-bsf=hevc_mp4toannexb,hevc_metadata)
case "$1" in
    aarch64-apple-darwin)
        export MACOSX_DEPLOYMENT_TARGET=14.0
        args+=(--cc=/usr/bin/clang --enable-videotoolbox --enable-audiotoolbox
               --enable-encoder=hevc_videotoolbox,prores_videotoolbox,aac,alac,flac,prores_ks --install-name-dir=@rpath)
        ;;
    x86_64-pc-windows-msvc)
        export PKG_CONFIG_LIBDIR="${WIN_DEPS:?}/lib/pkgconfig"
        args+=(--enable-cross-compile --arch=x86_64 --target-os=mingw32
               --cross-prefix=x86_64-w64-mingw32- --cc=x86_64-w64-mingw32-clang
               --pkg-config=pkg-config --enable-mediafoundation --enable-d3d11va
               --enable-amf --enable-nvenc --enable-ffnvcodec --enable-libvpl
               "--extra-cflags=-I$WIN_DEPS/include" --enable-parser=hevc
               --enable-encoder=hevc_mf,hevc_nvenc,hevc_qsv,hevc_amf,aac,alac,flac,prores_ks)
        ;;
    *) exit 2 ;;
esac
"${FF_SOURCE:?}/configure" "${args[@]}"
make -j"${JOBS:-4}"
make install DESTDIR="$PWD/sdk"
