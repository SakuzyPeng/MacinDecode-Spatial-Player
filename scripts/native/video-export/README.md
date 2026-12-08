# Video export SDK

Release r3 contains prebuilt FFmpeg 9.1 and libdovi 3.4.0 for Apple Silicon (macOS 14+) and x64 Windows. It enables the VideoToolbox ProRes encoder on macOS and retains the Windows archive from r2. Run `python3 scripts/prepare_video_export.py` from the player checkout to fetch the pinned SDK once. Use `--target x86_64-pc-windows-msvc` or `--target aarch64-apple-darwin` to fetch a different target. The command prints the SDK root. Headers are under `include/`, link libraries under `lib/`, and Windows runtime DLLs under `bin/`. The default macOS and Windows player builds fetch these inputs when compiling the export bridge.

| Output | Encoding |
| --- | --- |
| SDR MP4 | HEVC Main 10, BT.709, 4:2:0 |
| Dolby Vision 8.4 MP4 | HEVC Main 10, BT.2020 HLG, 4:2:0, Profile 8 RPU and base-layer compatibility ID 4 |
| Editing intermediate | Standard ProRes 422, 10-bit 4:2:2 in MOV. Apple Silicon uses `prores_videotoolbox` when supported. `prores_ks` handles software encoding on both platforms. |

The SDK also includes native AAC, 24-bit ALAC and FLAC encoding, the MOV/MP4 demuxer, swscale and swresample. On macOS use VideoToolbox. On Windows it exposes NVENC, AMF, QSV and Media Foundation. Probe the encoder with the intended input format and profile on the target machine. The Windows FFmpeg Media Foundation wrapper does not advertise P010 software input. Keep `libvpl.dll` beside the FFmpeg DLLs even for other encoders. The upstream Windows libdovi DLL uses the x64 Microsoft VC runtime.

## Release qualification

`smoke.c` links against the SDK and encodes three synthetic frames per case. The Dolby Vision case uses example metadata for one shot and writes both the RPU NAL units and the MP4 Dolby configuration. An actual exporter must generate the metadata for the rendered picture and choose the DV level for its dimensions, rate and bitrate. The ProRes fixture uses BT.709.

Build the fixture against the unpacked SDK on macOS:

```sh
cc smoke.c -I"$SDK/include" -L"$SDK/lib" -Wl,-rpath,"$SDK/lib" \
  -lavformat -lavcodec -lavutil -ldovi -o smoke
./smoke hevc_videotoolbox sdr sdr.mp4
./smoke hevc_videotoolbox dv84 dv84.mp4
./smoke prores_videotoolbox prores422 prores-hardware.mov
./smoke prores_ks prores422 prores.mov
```

Use the x64 MSVC developer environment on Windows, put the SDK's `bin` on PATH, and compile with `cl /std:c11 /I"%SDK%\include" smoke.c /link /LIBPATH:"%SDK%\lib" avformat.lib avcodec.lib avutil.lib dovi.lib`. Substitute `hevc_nvenc` for VideoToolbox on supported NVIDIA hardware. Decode each result with an independent full FFmpeg build. Check the color properties, profile and pixel format, and require a parsed RPU on every DV frame.

## Rebuilding a dependency release

The release includes the unmodified signed FFmpeg 9.1 source archive, its signature, and a support source bundle with the other inputs. The binary packages carry the build configuration and third-party notices. Use a temporary build directory outside the player checkout.

* Set `FF_SOURCE` to the unpacked FFmpeg source and run `build-ffmpeg.sh TARGET` from an empty directory. It stages the shared SDK in `sdk/`. macOS uses Apple clang with a 14.0 deployment target.
* For Windows the release used LLVM-MinGW 20261202 (UCRT), NASM 3.02 and pkg-config on macOS. Put their binaries on PATH. Set `WIN_DEPS` to an absolute staging directory. Install nv-codec-headers n13.1.15.0 there with `make install PREFIX="$WIN_DEPS"`. Copy AMF v1.5.3's `amf/public/include` as `$WIN_DEPS/include/AMF`.
* Build Intel libvpl v2.17.0 with CMake and Ninja. Set `CMAKE_SYSTEM_NAME=Windows`, `CMAKE_SYSTEM_PROCESSOR=AMD64`, the x86_64-w64-mingw32 clang, clang++ and windres compilers, `CMAKE_BUILD_TYPE=Release`, `CMAKE_CXX_FLAGS=-include windows.h`, `CMAKE_SHARED_LINKER_FLAGS=-static`, `INSTALL_EXAMPLES=OFF` and `CMAKE_INSTALL_PREFIX=$WIN_DEPS`. Install and ship its dispatcher DLL. The GPU driver supplies the hardware implementation.
* In dovi_tool 2.3.4's `dolby_vision` directory, generate the C header with cbindgen 0.29.2 using its `cbindgen.toml`. On macOS build the cdylib with Rust 1.98, `MACOSX_DEPLOYMENT_TARGET=14.0`, `RUSTFLAGS="-C linker=/usr/bin/clang"`, `CARGO_PROFILE_RELEASE_STRIP=none` and `cargo rustc --locked --release --lib --features capi --crate-type cdylib -- -C link-arg=-Wl,-install_name,@rpath/libdovi.dylib`. Install as `lib/libdovi.dylib`. Windows uses upstream's libdovi 3.4.0 x64 MSVC DLL from release 2.3.4. Generate its import library from the DLL's named exports with llvm-dlltool.
* Use relocatable pkg-config paths and keep FFmpeg's versioned install names on macOS. Distribute the license texts, exact corresponding source, build instructions and third-party notices with each dependency release. Both FFmpeg builds report LGPL version 2.1 or later.
