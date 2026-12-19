# Windows x64 빌드

로컬 실행에는 `dist/current/AirWind/AirWind.exe`를 사용합니다. 빌드가 끝나면 검증된 버전별 패키지를 이 경로에도 복사합니다. 이전 폴더는 `dist/current/previous-*`에 보관합니다. 실행 중이라 교체하지 못했다면 트레이에서 종료 후 `.\tools\update-current.ps1 -Package .\dist\1.0.10\AirWind`로 다시 적용하세요.

[사용 안내](../README.md) · [검증 절차](TESTING.md) · [보안 정책](../SECURITY.md)

소스 루트에서 PowerShell을 실행합니다. Rust 1.95 이상과 Cargo가 필요합니다. 스크립트는 `%USERPROFILE%\.cargo\bin`의 도구를 사용합니다. 처음에는 의존성을 받을 수 있어야 합니다. 앱 실행에 Python은 필요하지 않지만 별도 ZIP 감사 도구에는 Python 3과 zlib이 필요합니다.

## 빌드 경로 선택

| 항목 | MSVC (기본) | GNU |
| --- | --- | --- |
| Rust 대상 | `x86_64-pc-windows-msvc` | `x86_64-pc-windows-gnu` |
| 추가 도구 | Visual C++ Build Tools, Windows SDK | Windows GNU Rust 툴체인, LLVM-MinGW |
| 실행 파일 | `native/target-theme/release/airwind-native.exe` | `native/target/x86_64-pc-windows-gnu/release/airwind-native.exe` |
| 컴파일 전 생성하는 고지 | 저장소 루트의 `THIRD_PARTY_NOTICES.txt` | 위 GNU 실행 파일과 같은 폴더의 `THIRD_PARTY_NOTICES.txt` |

### MSVC

```powershell
.\build-native.ps1
```

위 명령은 고지 갱신, 포맷 검사, 테스트, 릴리스 빌드를 수행합니다. FFmpeg까지 준비하려면 대신 `setup.cmd`를 사용하세요. `.cargo/config.toml`은 MSVC 대상에 정적 C 런타임을 지정합니다.

미서명 패키지를 만들려면 다음 명령을 실행합니다. 이 명령도 빌드와 테스트를 수행합니다.

```powershell
.\build.ps1
```

### GNU / LLVM-MinGW

GNU용 Rust 툴체인을 활성화하고 아래 예시를 실제 LLVM-MinGW 설치 위치로 변경하세요. `bin`과 `x86_64-w64-mingw32\share\mingw32`가 들어 있는 상위 디렉터리를 지정합니다.

```powershell
.\build.ps1 -LlvmMingwRoot 'C:\llvm-mingw'
```

ZIP 없이 테스트와 빌드만 하려면 `.\tools\build-gnu.ps1 -LlvmMingwRoot 'C:\llvm-mingw'`를 사용합니다. GNU용 고지는 컴파일 입력이므로 새 작업 폴더에서는 이 스크립트를 먼저 사용하세요. 고지만 만들 때는 `.\tools\collect-notices.ps1 -LlvmMingwRoot 'C:\llvm-mingw'`를 실행합니다.

## 실행 파일 구분

- `start.cmd`와 `start-native.cmd`는 MSVC 복사본을 먼저 찾고 없으면 GNU 릴리스를 실행합니다. 두 빌드가 모두 있으면 검증할 파일을 경로로 직접 실행하세요.
- `start-low-latency.cmd`는 `cargo build --locked --release --manifest-path native/Cargo.toml`로 만든 `native/target/x86_64-pc-windows-msvc/release`의 파일을 엽니다. 저지연 옵션을 별도로 넘기지 않습니다. 빠른 화면 응답은 앱 설정에서 바꿉니다.
- 이전 앱이 실행 중이면 트레이에서 종료합니다. 다른 경로의 실행 파일을 열어도 기존 창이 복원될 수 있습니다.

## 배포물 확인

`build.ps1`은 Cargo 버전을 읽고 `dist/<버전>/AirWind`와 Windows ZIP, `SHA256SUMS.txt`를 만듭니다. 같은 버전의 Windows ZIP이 있으면 덮어쓰지 않습니다. 소스 ZIP은 이 스크립트의 출력에 포함되지 않습니다.

1. AirWind.exe는 코드 서명 없이 배포합니다. 패키지 검사에서 앱의 NotSigned 상태와 가상 디스플레이 드라이버 카탈로그의 유효한 서명을 각각 확인합니다.
2. [허용 목록](../tools/package-files.txt)에 있는 파일만 넣습니다. FFmpeg 실행 파일, 사용자 설정, 인증 정보, 테스트 보고서, 개인 키를 추가하지 마세요.
3. 앱의 **정보 → 전체 라이선스·저작권 고지 보기**는 해당 대상의 고지 파일을 컴파일 시 포함합니다. 폴더 검증과 [ZIP 감사](../tools/audit-package.py)는 실행 파일에 동봉 고지의 전체 바이트가 포함됐는지 검사합니다. 고지가 달라지면 실행 파일도 다시 빌드하세요.
4. [테스트 절차](TESTING.md)에 따라 압축 해제, 실행 및 실제 수신기 동작을 별도로 확인합니다.

## 구현

`native/src/engine/`에서 mDNS 검색, HAP/SRP PIN 인증, Ed25519/X25519 검증, 암호화 HTTP/RTSP, NTP, H.264 TCP 전송, PCM RTP, WASAPI loopback, 화면 복원, 드라이버 설치를 처리합니다. Python subprocess나 Python 패키지를 호출하지 않습니다.

화면 캡처는 FFmpeg `ddagrab`(Desktop Duplication)이며, 선택한 Windows 모니터를 DXGI 어댑터·출력과 대조합니다. 인코딩은 저지연 `h264_nvenc` 또는 `libx264`입니다. 크기 변환·TV 오버레이는 아직 CPU에서 처리하므로 GPU→CPU 다운로드는 남아 있습니다. 회전된 모니터는 현재 지원하지 않으며, 캡처 실패 시 `gdigrab`으로 자동 전환하지 않습니다. 비트레이트 목표/상한은 1080p 10Mbps·720p 5Mbps, VBV는 100ms 분량, 키프레임 간격은 약 0.5초입니다.

오디오는 WASAPI에서 44.1kHz·16bit·스테레오 PCM을 캡처해 352샘플씩 전송합니다. WASAPI의 QPC 캡처 시각을 공통 시간축에 연결하며, 송신 마감에 없는 샘플만 무음으로 채웁니다. 입력이 중단되어도 패킷마다 추가로 기다리지 않으며 재개된 소리를 원래 캡처 시각에 배치합니다. 내부 샘플 카운터는 64비트이며 RTP만 32비트로 순환합니다.

영상 큐는 2초 분량으로 제한하되, 의도적인 싱크 보정 외에 빠른 모드 150ms·여유 모드 300ms 이상 늦은 프레임은 다음 신선한 키프레임까지 건너뜁니다. 암호화 카운터와 원본 프레임 번호를 분리합니다. 3초 동안 복구되지 않으면 해상도/FPS 변경 안내와 함께 종료합니다. 오버레이의 큐 시간·건너뜀은 송신 측 값이며 TV 재생 측정값은 아닙니다.

TV 왼쪽 위 상태 오버레이에는 송신 FPS, 영상·소리 Mbps, 오디오 패킷/초, 최근 영상 소켓 쓰기 시간, 최종 보정값, TCP 연결 응답·편차·확인 실패 횟수를 표시합니다. 송신 속도는 최근 3초 평균이며 0.5초마다 갱신합니다. TCP 연결은 5초마다 확인하고 편차는 최근 성공 응답 10회를 사용합니다. 이 값들은 송신 측 상태이며 TV의 실제 재생 FPS·수신 속도·표시 지연을 측정한 값은 아닙니다.
