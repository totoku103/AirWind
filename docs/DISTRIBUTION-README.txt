AirWind 1.0.10 — Windows x64 / 한국어 · English

[한국어]
1. ZIP을 폴더에 모두 압축 해제하고 AirWind.exe를 실행하세요.
2. 첫 실행에는 인터넷이 필요합니다. FFmpeg 약 110MB를 GitHub의 외부 배포처에서
   직접 다운로드하고 압축 파일과 꺼낸 EXE의 크기·SHA256을 각각 검증합니다. 공개 ZIP에는 FFmpeg가 없습니다.
   완료 후에는 같은 파일을 다시 다운로드하지 않습니다.
3. PC와 Apple TV를 같은 네트워크에 연결하고 TV에서 AirPlay를 켭니다.
4. TV를 검색하고 PIN 인증을 완료하세요. 처음에는 확장 모니터가 선택됩니다.
   '연결 준비 완료'는 TV 상태입니다. '사용할 모니터 없음'이 표시되면 시작할 수 없습니다.
   현재 화면을 보내려면 모니터 공유 → 화면 선택 → 화면 공유 시작을 누르세요.
   TV를 두 번째 화면으로 쓰려면 톱니바퀴 → 설정 → 확장 모니터 드라이버 설치를 누르고
   Windows 관리자 권한을 승인하세요. 재시작 안내가 나오면 재시작하세요.
   설정의 연결 → PC 모니터 목록 갱신 후 창을 닫고 확장 모니터 → 확장 모니터 시작을 누르세요.
5. 설정의 언어 / Language에서 한국어·영어를 바꿀 수 있습니다.
6. X를 눌러도 전송은 계속됩니다. 알림 영역의 AirWind 아이콘을 클릭하면 창이 다시 열립니다.
   앱을 완전히 종료하려면 아이콘을 오른쪽 클릭하고 종료를 선택하세요.
7. 설정 → 방화벽 → UDP 허용 (관리자)에서 이 실행 파일의 로컬 서브넷 UDP 수신을 허용할 수 있습니다.
   공용·개인·도메인 프로필에 적용됩니다. 앱을 옮기거나 삭제하기 전에 같은 메뉴에서 규칙을 제거하세요.

다운로드 실패 시 인터넷/방화벽과 Windows PowerShell 사용 가능 여부를 확인하고
앱의 다시 다운로드를 누르세요. 설치된 FFmpeg는 다음 위치에 저장됩니다.
%LOCALAPPDATA%/AirWind/components/ffmpeg-9.0.2-3256173f3f8b/ffmpeg.exe

화면과 활성화한 시스템 소리는 선택한 TV로 전송됩니다. 다른 앱의 알림 소리도
포함될 수 있습니다. 인증 정보는 Windows DPAPI로 암호화해 PC에 저장합니다.
외부 다운로드 시 GitHub가 IP 등 접속 정보를 처리할 수 있습니다.
화면·소리·인증 정보는 해당 다운로드 서버로 전송하지 않습니다.

AirWind.exe는 코드 서명 없이 배포합니다. 알 수 없는 게시자 경고가 나타날 수
있습니다. 공식 릴리스의 체크섬을 확인하세요. Windows 보호 기능을 끄지 마세요.
지연과 호환성은 PC·네트워크·수신기에 따라 달라집니다.

[English]
1. Extract the entire ZIP to a folder and run AirWind.exe.
2. Internet is required on first launch. About 110 MB of FFmpeg is downloaded
   directly from GyanD/codexffmpeg on GitHub. Both the archive and extracted EXE
   are checked against pinned sizes and SHA256 hashes. The public AirWind ZIP does not include FFmpeg. Once verified, the
   saved file is reused without downloading it again.
3. Connect your PC and Apple TV to the same network and enable AirPlay on the TV.
4. Scan and pair using the TV PIN. Extend display is selected by default.
   A ready TV still needs a display source. If you see No display available,
   choose Share display, select a screen and click Start screen sharing.
   For a second screen, open the gear menu, scroll to Install extended display driver
   and approve the Windows administrator prompt. Restart if requested. Click Refresh
   displays, close settings, choose Extend display and click Start extended display.
5. Select Korean or English under Language in settings.
6. Closing the window with X keeps streaming. Click the AirWind tray icon to reopen
   the window. Right-click the icon and choose Exit to stop streaming and quit.
7. Settings → Firewall → Allow UDP (admin) permits inbound UDP from the local subnet for this
   executable on public, private and domain networks. Remove the rule here before moving or deleting the app.

If the download fails, check internet access, firewall settings and availability
of Windows PowerShell, then select Retry download. The component is stored under
%LOCALAPPDATA%/AirWind/components/ffmpeg-9.0.2-3256173f3f8b/ffmpeg.exe.

The selected screen and enabled system audio go to the selected TV. Audio can
include notifications from other applications. Pairing credentials are protected
with Windows DPAPI locally. GitHub may process connection details such as your IP
during component downloads. Screen, audio and credentials are not sent to that server.

AirWind.exe is distributed without a code signature and may show an unknown publisher warning.
Check the official release checksums. Do not disable Windows security features.
Latency and compatibility depend on your PC, network and receiver.

AirWind is distributed under the MIT License. Third-party components retain their own terms.
Support / private security reports: support@therene.co.kr
Licenses: LICENSE.txt, THIRD_PARTY_NOTICES.txt, third_party/

FFmpeg is a separate GPL-3.0-or-later program. Its license still applies to the
downloaded file. Do not add your downloaded FFmpeg file to redistributable ZIPs
without independently satisfying its distribution terms. See third_party/ffmpeg/NOTICE.md.

[한국어 — 지원·복구·업데이트·제거]
지원 범위
- Windows x64용이며 ARM64 네이티브 빌드 또는 Windows 7/8 지원은 없습니다.
- 이번 후보판의 개발·자동 시험 환경은 Windows 11 Pro 10.0.26300 x64입니다.
  별도의 깨끗한 일반 배포 Windows PC에서 설치 시험은 아직 완료하지 않았습니다.
- NVIDIA NVENC를 우선 사용하며 불가능하면 CPU libx264로 전환합니다.
  Intel·AMD 전용 하드웨어 인코딩은 구현하지 않았습니다.
- 수신기 검증 대상은 Apple TV입니다. 모든 AirPlay TV의 호환성을 보장하지 않습니다.
- 회전된 모니터 캡처는 지원하지 않습니다. 지연은 PC·네트워크·TV에 따라 다릅니다.

복구
다운로드 중·실패 후에도 설정에서 다운로드 취소, PC 화면 구성 복원, 인증 초기화를
사용할 수 있습니다. 화면 전송은 구성요소 검증 완료 후에만 가능합니다.
인증 파일이 손상되면 TV 인증·검색 초기화를 실행하세요. 손상 원본은
credentials.corrupt-<고유번호>.bin으로 보관하고 새 인증 저장소를 만듭니다.
다시 PIN 인증하세요. 로컬 초기화는 TV 측의 등록 정보를 철회하는 기능이 아닙니다.
드라이버 설치 후 재부팅 안내가 나오면 Windows를 재시작하세요.

업데이트
1. 전송을 중지하고 화면 복원을 확인합니다. 경로를 변경할 때만 기존 앱의 방화벽 규칙을
   제거합니다. 트레이 아이콘을 우클릭해 종료합니다.
2. 배포자가 제공한 새 ZIP과 SHA256SUMS.txt를 같은 공식 경로에서 받습니다.
3. PowerShell: Get-FileHash -Algorithm SHA256 '<ZIP 경로>' 결과를 대조합니다.
4. 기존 AirWind 폴더 이름을 변경해 백업한 뒤 원래 경로에 새 AirWind 폴더를 풀어 실행합니다.
   규칙은 실행 파일 경로별로 관리되므로 새 위치에서 필요한 경우 UDP를 다시 허용하세요.
5. 정상 동작을 확인한 뒤 이전 앱 폴더를 지웁니다. 인증과 설정은 사용자 폴더에 유지됩니다.
자동 업데이트는 없습니다. 구성요소 보안 갱신도 새 앱 버전 설치로 적용합니다.
체크섬은 파일 일치 확인이며 게시자 신원이나 코드 서명을 대신하지 않습니다.

제거
1. 전송을 중지하고 PC 화면 구성 복원을 실행합니다. 등록한 규칙이 있다면
   설정 → 방화벽 → 규칙 제거 (관리자)를 누르고 트레이 아이콘을 우클릭해 종료합니다.
2. 새로 설치한 드라이버를 제거하려면 다음 파일의 instance_id를 확인하세요.
   %LOCALAPPDATA%\AirWind\driver-installation.json
   장치 관리자 → 디스플레이 어댑터 → Virtual Display Driver 속성 → 자세히 →
   장치 인스턴스 경로와 정확히 일치하는 장치만 제거합니다.
   기존 VDD를 재사용한 경우 기록이 없을 수 있습니다. 다른 프로그램이 쓰는 드라이버나
   식별이 불확실한 장치는 지우지 말고 지원팀에 문의하세요. 드라이버 패키지 삭제 옵션은
   다른 앱과 공유 여부를 확인하기 전에는 선택하지 마세요.
3. 앱 폴더를 삭제합니다. 사용자 데이터까지 지우려면 복원이 끝난 뒤에만
   %LOCALAPPDATA%\AirWind 폴더를 삭제하세요. 인증·설정·암호화된 손상 원본 백업·
   인코더 로그·FFmpeg 캐시가 지워집니다. display-session.json은 복원 전에 삭제하지 마세요.
   C:\VirtualDisplayDriver는 다른 앱과 공유될 수 있으므로 자동으로 삭제하지 않습니다.

문의·비공개 보안 제보: support@therene.co.kr
앱 버전, Windows 빌드, GPU, TV 모델·OS, 재현 순서를 보내주세요. 인증 파일, PIN,
비밀키, 개인 화면·소리는 보내지 마세요. 로그의 사용자 이름·주소는 먼저 가리세요.
보안 문제는 공개 게시글 대신 위 이메일로 보내주세요.

[English — support, recovery, update and removal]
Scope: Windows x64 only; no native ARM64 build or Windows 7/8 support. Development
and automated checks ran on Windows 11 Pro 10.0.26300 x64. A separate clean install
test on a generally available Windows PC is pending. NVIDIA NVENC falls back to
CPU libx264. Intel/AMD hardware encoders are not implemented. Receiver validation
targets Apple TV, not every AirPlay TV. Rotated capture is unsupported.

Settings, cancellation and display recovery stay available during component
setup and after failure. Streaming requires verified components. If pairing data
is damaged, use Reset TV pairing. The original is retained as
credentials.corrupt-<unique ID>.bin, and a new empty store is created. Pair again.
Local reset does not revoke the TV's pairing records. Restart Windows when the
driver installation result requests it.

Update: stop streaming and confirm display recovery. Remove your old firewall rule
only when changing the executable path. Exit from the tray.
Obtain the new ZIP and
SHA256SUMS.txt from the distributor's official release location. Compare using
PowerShell: Get-FileHash -Algorithm SHA256 '<ZIP path>'. Rename the old folder as
a backup and extract the new AirWind folder at the original path. Test before deleting the backup.
Pairing and preferences remain in your profile.
There is no automatic updater. Component updates require a new app version.
Checksums do not replace publisher identity or code signing.

Uninstall: stop streaming and run Restore PC displays. Remove the app's rule via
Settings → Firewall → Remove rule (admin) if present. Exit from the tray. For a
driver installed by this version, find instance_id in:
%LOCALAPPDATA%\AirWind\driver-installation.json
In Device Manager, match it exactly to Virtual Display Driver → Properties →
Details → Device instance path. Remove only that identified device. Existing VDD
installations may have no receipt. Do not remove drivers used by other apps or
devices you cannot identify. Do not select driver-package deletion before checking
shared use. Contact support if uncertain. Delete the app folder. After successful
display recovery, you may delete %LOCALAPPDATA%\AirWind to remove pairing data,
preferences, encrypted recovery backups, logs and cached FFmpeg. Never remove
display-session.json before recovery. C:\VirtualDisplayDriver may be shared with
other apps and is not automatically deleted.

Support and private security reports: support@therene.co.kr
Include version, Windows build, GPU, TV model/OS and reproduction steps. Never send
pairing files, PINs, private screens/audio or keys. Redact usernames and addresses
from logs. Report security issues by email rather than public posts.

AirWind is an independent project, not affiliated with or certified by Apple.
AirPlay and Apple TV are trademarks of Apple Inc.
