# AirWind 1.0.10

[Windows x64 다운로드](https://github.com/totoku103/AirWind-Public/releases/download/v1.0.10/AirWind-v1.0.10-windows-x64.zip) · [릴리스 및 SHA-256](https://github.com/totoku103/AirWind-Public/releases/tag/v1.0.10)

[English](README.en.md) · [설치와 업데이트](docs/INSTALLATION.md) · [문제 해결](docs/TROUBLESHOOTING.md) · [변경 내역](CHANGELOG.md)

Windows x64 PC의 화면과 시스템 소리를 Apple TV로 전송합니다. 현재 화면을 그대로 보여 주거나 TV를 두 번째 모니터로 쓸 수 있습니다.

![모니터 공유를 선택한 AirWind 1.0.6 화면. 예시 TV와 모니터를 사용했습니다.](docs/images/main.png)

## 처음 사용하는 경우

1. 배포용 `AirWind-v1.0.10-windows-x64.zip`을 **사용할 위치에 전부** 풀고 `AirWind.exe`를 실행하세요. 소스 ZIP은 개발용입니다. AirWind는 미서명으로 배포합니다. [체크섬 확인 방법](docs/INSTALLATION.md)을 참고하세요.
2. 처음에는 앱이 GitHub에서 FFmpeg 약 110MB를 내려받고 검증합니다. Python과 Rust를 따로 설치할 필요가 없습니다.
3. PC와 Apple TV를 같은 네트워크에 연결하고 TV에서 AirPlay를 켜세요. 자동 검색이 끝나면 TV를 선택하고 **PIN 인증**을 눌러 TV에 표시된 번호를 앱에 입력하세요.
4. 아래 표에서 원하는 모드를 선택하고 **시스템 소리 포함** 여부를 정한 뒤 시작하세요. 다른 앱의 알림 소리도 전송될 수 있습니다.

| 하고 싶은 일 | 선택할 모드 | 시작하기 전에 |
| --- | --- | --- |
| PC에서 보는 화면을 TV에도 표시 | **모니터 공유** | 목록에서 사용 중인 모니터를 선택합니다. 가상 드라이버는 필요 없습니다. |
| TV로 별도 창을 옮겨 작업 | **확장 모니터** | [가상 디스플레이 드라이버 설치](docs/INSTALLATION.md) 후 가상 모니터를 선택합니다. |

**‘연결 준비 완료’인데 시작 버튼이 꺼져 있나요?** 기본 모드는 확장 모니터입니다. ‘사용할 모니터 없음’이 보이면 **모니터 공유**를 눌러 실제 화면을 선택하세요. TV 연결만 시험하려면 톱니바퀴 → 진단 → **TV 영상·소리 테스트**를 사용하세요.

**X는 전송을 중지하지 않습니다.** 창을 다시 열려면 트레이 아이콘을 클릭하세요. 전송을 끝낼 때는 **전송 중지**를 누르고, 앱을 종료하려면 트레이 아이콘을 우클릭해 **종료**를 선택하세요.

## 설정과 지원

- 오른쪽 위 톱니바퀴에서 언어, 최대 해상도, FPS와 싱크를 변경합니다. 기본값은 한국어, 1080p, 60fps, 0ms입니다.
- PIN 인증 후 `SETUP` 응답 시간이 초과되면 [방화벽과 연결 문제](docs/TROUBLESHOOTING.md)를 확인하세요. 등록한 방화벽 규칙은 실행 파일 경로가 바뀌기 전에 이전 앱에서 제거하세요.
- [설치·복구·삭제](docs/INSTALLATION.md) · [빌드](docs/BUILD.md) · [테스트 및 검증 범위](docs/TESTING.md) · [보안 제보](SECURITY.md)

## 라이선스와 출처

AirWind 자체 코드와 문서, [빌드 스크립트](native/build.rs)가 생성하는 아이콘에는 [MIT 라이선스](LICENSE.txt)가 적용됩니다. 복사본이나 소프트웨어의 주요 부분을 재배포할 때 저작권과 허가 문구를 포함하세요.

- [pyatv](third_party/protocol-reference/LICENSE-pyatv.md)와 [AirSpan](third_party/protocol-reference/LICENSE-AirSpan.txt)의 프로토콜 구현을 참고했습니다. 원 저작권 및 MIT 고지를 유지하세요.
- [가상 디스플레이 드라이버](third_party/vdd/NOTICE.md)는 별도 [MIT 라이선스](third_party/vdd/LICENSE)가 적용됩니다.
- [저장소의 제3자 고지](THIRD_PARTY_NOTICES.txt)는 MSVC용입니다. 사용 중인 빌드의 고지는 배포 폴더의 `THIRD_PARTY_NOTICES.txt`와 톱니바퀴 → 정보에서 확인하세요.
- 앱과 TV 상태 표시에는 사용자 PC에 설치된 Windows 글꼴을 사용합니다. 글꼴 파일은 배포하지 않습니다. 한글이 표시되지 않으면 Windows에서 한국어 추가 글꼴(맑은 고딕)을 설치하고 앱을 다시 실행하세요.
- [FFmpeg](third_party/ffmpeg/NOTICE.md)는 별도 프로그램이며 해당 빌드는 GPL-3.0-or-later입니다. 앱의 MIT 라이선스는 외부 구성요소의 조건을 변경하지 않습니다.

AirPlay와 Apple TV는 Apple Inc.의 상표입니다. AirWind는 Apple이 인증하거나 후원하는 제품이 아닙니다.
