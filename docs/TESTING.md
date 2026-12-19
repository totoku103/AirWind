# 테스트와 검증 범위

[빌드](BUILD.md) · [문제 해결](TROUBLESHOOTING.md) · [변경 내역](../CHANGELOG.md)

## 검증 기록

| 버전 | 확인한 항목 | 결과 |
| --- | --- | --- |
| 1.0.10 GNU x64 | 공개 패키지와 무음 전송 | 53개 통과, 5개 제외. Windows ZIP 15개 파일 검사 통과. 진단에서 +50ms를 지정해 249프레임 전송, 건너뜀 0, TV 종료 응답 확인. |
| 1.0.9 GNU x64 | 설정 저장 및 무음 영상 전송 | 53개 통과, 5개 제외. 설정 파일 저장·복원 및 이전 형식 호환 확인. 진단 명령에 +50ms를 직접 지정해 250프레임 전송, 건너뜀 0. |
| 1.0.8 GNU x64 | Rust 테스트와 패키지 검사 | 53개 통과, 5개 제외. 재시도 횟수 제한과 취소 테스트 포함. 고정 경로와 버전별 실행 파일 해시 일치. |
| 1.0.8 후보 빌드 | UDP 규칙 없는 경로에서 무음 테스트 영상 연결 | 첫 SETUP 시간 초과 후 세 번 재시도. 두 번은 인증 응답 대기, 마지막은 SETUP에서 시간 초과. 약 47초 후 실패 종료. |
| 1.0.7 GNU x64 | Rust 테스트, 연결 오류 UI | 51개 통과, 5개 제외. 한국어·영어 오류 분류를 검사하고 미리보기에서 SETUP 시간 초과와 규칙 없음 안내를 확인했습니다. |
| 1.0.6 GNU x64 | Rust 테스트, 패키지 검사, UI 미리보기 | 50개 통과, 5개 제외. 앱 미서명, 드라이버 카탈로그 서명 유효, ZIP 15개 파일 확인. 미리보기에서 창 제목과 상단에 AirWind v1.0.6 표시 확인. |
| 1.0.5 GNU x64 | Rust 테스트, 패키지 검사 | 50개 통과, 5개 제외. ZIP 15개 파일, 드라이버 카탈로그 서명, 앱 내장 고지와 배포 고지 일치 확인. 실행 파일은 미서명. |
| 1.0.5 GNU x64 | 배포본에서 5초 로컬 진단 | 실제 데스크톱 공유와 TV 연결 없이 테스트 패턴의 NVENC 인코딩 및 WASAPI 시각 확인. 오디오 누락·중복 샘플 각각 0개. |
| 1.0.4 GNU x64 | 앱에서 방화벽 허용 후 Apple TV 테스트 패턴 | 1080p·60fps로 900프레임, 영상 건너뜀 0, 오디오 1,878패킷, 언더런 0. 사용자가 TV 영상과 소리를 확인했습니다. |
| 1.0.3 GNU x64 | 격리 프로필에서 압축 해제 후 실행 | 구성요소 준비, 테스트 패턴 인코딩, 한국어·영어 UI 확인. |

1.0.4의 테스트 패턴은 PC 화면과 시스템 소리를 실제로 공유하는 시험과 다릅니다. 이 기록으로 1.0.8의 실제 TV 출력, 장시간 공유, 가상 모니터 전환·복원, 새 Windows PC에서의 호환성을 보증하지 않습니다. 문서 그림은 1.0.6과 1.0.7 UI에 예시 장치 정보를 넣은 화면입니다.

## 1. 로컬 검사

저장소 루트의 PowerShell에서 실행하세요. [빌드 스크립트](BUILD.md)는 선택한 대상에 맞는 기본 테스트를 포함합니다. Python은 별도 패키지 검사에만 필요합니다.

```powershell
$version = '1.0.10'
$folder = ".\dist\$version"
$zip = "$folder\AirWind-v$version-windows-x64.zip"
$exe = (Resolve-Path ".\dist\current\AirWind\AirWind.exe").Path
if ((Get-FileHash $exe).Hash -ne (Get-FileHash "$folder\AirWind\AirWind.exe").Hash) {
    throw 'Update the current folder before testing.'
}
$reports = New-Item -ItemType Directory -Force -Path ".\archive\checks-$version"
.\tools\verify-package.ps1 -Path "$folder\AirWind"
.\tools\verify-package.ps1 -ArchivePath $zip
python .\tools\audit-package.py $zip
```

ZIP의 파일 목록 검사는 개별 파일 내용이나 서명을 모두 검증하지 않습니다. 폴더 검사와 Python 감사도 함께 실행하세요. Python의 검사는 제한된 패턴만 찾으므로 전체 비밀정보 검토를 대체할 수 없습니다.

별도 프로필에서 FFmpeg 다운로드, 인코딩, 언어별 화면을 확인하려면 트레이에서 기존 앱을 완전히 종료하고 다음 명령을 실행합니다. 이 검사는 약 110MB를 내려받을 수 있습니다.

```powershell
python .\tools\test-portable-package.py $zip "$reports\portable"
```

## 2. 진단 보고서 생성

위의 `$exe`와 `$reports`를 사용합니다. 진단기는 상위 폴더를 만들지 않으므로 먼저 폴더가 있어야 합니다. 아래 함수는 파일 이름에 시각을 붙이고 GUI 실행 파일이 끝날 때까지 기다립니다.

```powershell
function Invoke-AirWindProbe {
    param([string]$Name, [string[]]$Options)
    $file = Join-Path $reports.FullName "$Name-$(Get-Date -Format yyyyMMdd-HHmmssfff).json"
    $arguments = $Options + @('--report', ('"' + $file + '"'))
    $process = Start-Process -FilePath $exe -ArgumentList $arguments -PassThru -Wait
    if (Test-Path -LiteralPath $file) { Get-Content -LiteralPath $file -Raw }
    if ($process.ExitCode -ne 0) { throw "AirWind probe failed ($($process.ExitCode))" }
}
Invoke-AirWindProbe -Name 'local' -Options @('--capture-probe','--seconds','5')
```

- `--capture-probe`는 테스트 패턴과 WASAPI 시각을 확인합니다. 기본 모니터 캡처는 `--share`를 추가해야 합니다. TV에 전송하거나 미디어 파일을 저장하지 않습니다. 실행 시간은 최대 10초입니다.
- `--software`는 CPU 인코딩을 요청합니다. 기본 설정은 NVENC를 우선 시도합니다.
- 실제 PC 소리 재생을 포함하는 선택 테스트는 아래와 같습니다. 기본 MSVC 개발 환경에서 실행하며 하드웨어 상태에 따라 결과가 달라질 수 있습니다.

```powershell
cargo test --locked --manifest-path native/Cargo.toml wasapi_loopback_receives_real_stereo_pcm -- --ignored
cargo test --locked --manifest-path native/Cargo.toml ffmpeg_hardware_and_software_emit_decodable_frames -- --ignored
```

## 3. Apple TV 연결

앱에서 PIN 인증을 먼저 마치고 다른 전송을 중지하세요. 아래 주소는 예시입니다. 본인이 사용할 TV의 실제 IPv4 주소로 바꿉니다. 첫 명령은 인증만 확인합니다. 두 번째는 TV에 테스트 영상과 소리를 보냅니다.

```powershell
$tv = '192.0.2.10'
Invoke-AirWindProbe -Name 'auth' -Options @('--engine-probe','--tv',$tv)
Invoke-AirWindProbe -Name 'pattern' -Options @('--engine-probe','--tv',$tv,'--video')
```

| 옵션 | 동작 |
| --- | --- |
| `--video` | 테스트 패턴과 테스트음. 패턴은 약 15초 분량에서 자체 종료합니다. |
| `--video --share` | 기본 모니터와 시스템 소리를 전송합니다. |
| `--video --desktop` | 가상 모니터를 확장하고 전송 후 화면 복원을 시도합니다. |
| `--seconds N` | 1~7200 사이 정수, 기본 15초. 테스트 패턴의 자체 종료와 로컬 캡처의 10초 상한은 별도로 적용됩니다. |
| `--no-audio` | TV로 소리를 전송하지 않습니다. |
| `--play-tone` | PC에서 테스트음을 재생합니다. 공유·확장 모드에서 시스템 소리 캡처를 확인할 때 사용합니다. |
| `--compatible`, `--sync-ms N` | 여유 버퍼 모드는 기본 +500ms입니다. 보정값을 직접 지정하면 그 값을 사용합니다. |

### 실제 모니터와 장시간 시험

**아래 명령은 실제 화면과 시스템 소리를 TV로 보냅니다.** 전송할 화면과 알림을 확인하세요. 확장 모드는 Windows 화면 구성도 변경합니다. 한 번에 한 모드만 실행하고 종료 후 화면 배치를 확인합니다.

```powershell
.\tools\test-receiver.ps1 -Exe $exe -TV $tv -Mode Share -DurationSeconds 60
.\tools\test-receiver.ps1 -Exe $exe -TV $tv -Mode Extend -DurationSeconds 60
```

장시간 시험은 먼저 짧은 시험을 통과한 뒤 시간을 늘리세요. 조기 종료는 스크립트가 안내하는 `stop.request` 파일을 만듭니다. 화면 복원에 실패하면 복원 기록을 보존하고 [문제 해결 절차](TROUBLESHOOTING.md)를 따릅니다.

## 결과 해석

- `pair_verify`는 저장된 인증이 유효했는지 보여 줍니다. 영상 전송 여부는 `video`와 `metrics.frames`를 함께 확인합니다.
- `video_dropped`, `audio_underflows`, `audio_skipped_samples`는 송신 측 지표입니다. 영상 움직임, 소리와 싱크는 TV에서 확인해야 합니다.
- 공유·확장 시험에서는 `requested_duration_reached`와 화면 복원 결과를 확인합니다. 테스트 패턴은 별도 프레임 한도 때문에 타이머보다 먼저 끝나 이 값이 거짓일 수 있습니다.
- 진단 결과에는 환경 정보가 들어갈 수 있습니다. 공개 전 사용자 이름과 네트워크 주소를 가리고 인증 자료는 공유하지 마세요.
