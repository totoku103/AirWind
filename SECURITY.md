# Security reports

Send private reports to **support@therene.co.kr**. Include version, Windows build, reproduction steps and expected versus actual behavior. Do not send pairing files, PINs, private keys or captured media. Redact identifying data from logs. Do not publish exploit details in a public issue.

There is no automatic update service.

Maintainer procedure:

1. Acknowledge reports after human review; do not promise an unstaffed response deadline.
2. Reproduce in isolation without collecting users' screens/audio or connecting to their TVs.
3. Review RustSec advisories and FFmpeg/VDD upstream security notes before every release and after a relevant report. Record the database revision, component hashes and reachability assessment. Update Rust and the toolchain used for that artifact (MSVC or LLVM-MinGW) and rebuild for applicable fixes to linked runtime code. The MSVC build uses a static C runtime.
4. Pin and test updates, refresh license notices and publish a new app version. Do not silently replace release assets. FFmpeg downloads remain version/hash pinned.
5. Coordinate disclosure with the reporter. Communicate fixes through release notes and authorized replies without publishing private material.

Verify each target separately. The executable's embedded notices must match the packaged file byte for byte. Check the driver catalog and executable signature status separately. Follow the [release checks](docs/TESTING.md).

The firewall helper requests elevation only for an explicit rule change. Its inbound UDP rule covers the current executable path and the local subnet on all profiles, including public networks. Use it on trusted networks. Remove it from the old app before moving or deleting that executable. Report unexpected elevation prompts or rules that affect other executables.

Pairing data uses Windows DPAPI locally. Screen and system audio go to the selected receiver. No developer telemetry endpoint is implemented. Adding telemetry, analytics or support uploads requires a renewed privacy and license review.
