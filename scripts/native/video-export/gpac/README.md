# GPAC runtime for MacinDecode Spatial Player

GPAC 26.02.0 is distributed under LGPL 2.1 or later. The original source
archive includes COPYING and the upstream copyright notices. The CMake
recipe applies a 2026-12-16 compatibility change to GPAC's box_code_base.c
to preserve the ALAC configuration in QuickTime sample entries. The separate
remux bridge uses GPAC's public API. The player loads the two libraries only
for original audio exports and installation checks.

The source bundle contains the unchanged upstream source tarball, the CMake
configuration and the bridge. Unpack the bundle in an empty directory.
Use Apple Clang on arm64 macOS or MSVC on x64 Windows with CMake 3.21 or later.

```sh
tar -xzf gpac-v26.02.0.tar.gz
cmake -S . -B build -DGPAC_ROOT=gpac-26.02.0 -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_DEPLOYMENT_TARGET=14.0
cmake --build build --config Release
cmake --install build --config Release --prefix runtime
```

On Windows replace the macOS deployment option with `-A x64` for the Visual
Studio generator. The upstream archive SHA-256 is
`7a265e1cd58b317d8c9175816a54e0ab14199c21d81eb779047d7088fca52ae4`.

To use an interface-compatible replacement, close the player and replace
libgpac and, if rebuilt, remux in `Contents/Frameworks/video-export/` inside
a local copy of the Mac app, or in `video-export/` beside the Windows EXE.
On macOS sign each replaced library and then the app with
`codesign --force --sign - --timestamp=none PATH`. The bridge checks the GPAC
ABI major version. It does not require an exact binary digest at runtime.
