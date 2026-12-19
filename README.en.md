# AirWind 1.0.10

[Download for Windows x64](https://github.com/totoku103/AirWind-Public/releases/download/v1.0.10/AirWind-v1.0.10-windows-x64.zip) · [Release and SHA-256](https://github.com/totoku103/AirWind-Public/releases/tag/v1.0.10)

[한국어](README.md) · [Bilingual distribution guide](docs/DISTRIBUTION-README.txt) · [Change history](CHANGELOG.md)

Share a Windows x64 screen and system audio with an Apple TV, or use the TV as a second display.

![AirWind 1.0.6 with Share display selected and example devices](docs/images/main-en.png)

## First connection

1. Verify the Windows ZIP against `SHA256SUMS.txt` using `Get-FileHash -Algorithm SHA256 .\AirWind-v1.0.10-windows-x64.zip`. AirWind is distributed without a code signature. Extract the entire Windows ZIP to its permanent folder and launch `AirWind.exe`. The source archive requires a build.
2. On first launch, AirWind downloads about 110 MB of FFmpeg from GitHub and verifies the archive and executable. No Python or Rust installation is needed to run the packaged app.
3. The interface starts in Korean. Open the gear icon, scroll to **언어 / Language** and choose **English**.
4. Enable AirPlay on the Apple TV and connect both devices to the same network. Choose the TV, click **Pair PIN** and enter the code shown on the TV. Use the refresh button if the TV is missing.
5. Choose a display mode below. **Include system audio** also sends notification sounds.

| Mode | Use it for | Required action |
| --- | --- | --- |
| **Share display** | Show an existing screen | Pick an active display, then click **Start screen sharing**. |
| **Extend display** (default) | Use the TV as a second monitor | In settings, scroll to **Install extended display driver** and approve the Windows prompt. Restart if requested, then click **Refresh displays**. Select the virtual display and click **Start extended display**. |

If the TV is ready but **No display available** appears, the app has no source to send. Switch to **Share display** or install the driver for extension. To test without sharing your desktop, open the gear menu and run **TV video / audio test** under Diagnostics.

## Connection and privacy

- If pairing succeeds but SETUP times out, check the network. On a trusted network, open **Firewall setup → Allow UDP (admin)**. This allows inbound UDP for this executable from the local subnet on all profiles, including public ones. Rule status alone cannot confirm connectivity.
- **Closing with X keeps streaming.** Click the tray icon to reopen AirWind. Use **Stop streaming** to end transmission. Right-click the tray icon and choose **Exit** to quit.
- Stop streaming and confirm display recovery. Remove the rule only when moving or deleting the app. Exit from the tray. For updates, rename the old folder as a backup and extract the new folder at the original path to keep the rule.
- See the [English installation and recovery instructions](docs/DISTRIBUTION-README.txt), [build guide](docs/BUILD.md), [test coverage](docs/TESTING.md) and [security reporting policy](SECURITY.md).

## Licensing

AirWind uses the [MIT license](LICENSE.txt). See the packaged `THIRD_PARTY_NOTICES.txt` for the exact build. The repository copy covers MSVC. Windows fonts are loaded locally. The [virtual display driver](third_party/vdd/NOTICE.md) is bundled. The [GPL FFmpeg executable](third_party/ffmpeg/NOTICE.md) is downloaded separately.

AirWind is independent of Apple. AirPlay and Apple TV are trademarks of Apple Inc.
