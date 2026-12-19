# FFmpeg

AirWind launches unmodified FFmpeg as a separate executable using command-line
arguments and a standard H.264 pipe. No FFmpeg library is linked into AirWind.
The public AirWind ZIP does NOT contain FFmpeg binaries. On first launch the
user's PC downloads the archive directly from the GyanD/codexffmpeg distributor on
GitHub, using the version-specific URL and pinned hash below. No AirWind server proxies or mirrors it.
No Python interpreter, imageio-ffmpeg wrapper, or Python module is needed.

Build: ffmpeg version 9.0.2-essentials_build-www.gyan.dev
Copyright (c) 2000-2026 the FFmpeg developers
License of this build: GPL-3.0-or-later (--enable-gpl --enable-version3)
License text: COPYING.GPLv3
Upstream: https://ffmpeg.org/
Build distributor: https://www.gyan.dev/ffmpeg/builds/
Direct download: https://github.com/GyanD/codexffmpeg/releases/download/9.0.2/ffmpeg-9.0.2-essentials_build.zip
Distributor repository: https://github.com/GyanD/codexffmpeg
Binary SHA256: 3256173f3f8bffd7df12227c68adf68025edb1832273a9530688a7bb1ed8edec
Binary size: 105423872 bytes

Archive SHA256: 60f467265b1e312373dbcd92200c2618a74850f98d3d078e94296bb3fa2047ba
Archive size: 114768076 bytes
Extracted member: ffmpeg-9.0.2-essentials_build/bin/ffmpeg.exe
Distributor's FFmpeg source reference: https://github.com/FFmpeg/FFmpeg/commit/946fcce07b
The full archive hash is verified before extracting that single member. The
extracted executable's size and hash are checked separately before use. Downloaded components are stored under
%LOCALAPPDATA%/AirWind/components, outside the redistributable AirWind ZIP.
These upstream links are NOT a claim that AirWind provides a complete
Corresponding Source package for this binary. If you redistribute FFmpeg,
including by copying your installed components into another package, you must
independently satisfy its GPL terms. A copy of GPLv3 is supplied for reference.

AirWind's HAP and AirPlay interoperability implementation was ported from the previously
used pyatv protocol behavior. Its MIT copyright/license notice is retained separately
in third_party/protocol-reference/LICENSE-pyatv.md; no pyatv Python code executes.
AirSpan's MIT notice is also retained for its protocol implementation reference.
No AirSpan executable or FairPlay helper is included or executed.
