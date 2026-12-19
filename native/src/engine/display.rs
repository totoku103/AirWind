//! Scoped Win32 display changes with durable recovery and identity checks.
use super::vault::data_path;
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    mem::{size_of, zeroed},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME},
    Graphics::Gdi::*,
    Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW},
    System::Threading::*,
};
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn text(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|x| *x == 0).unwrap_or(s.len())])
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Monitor {
    pub device: String,
    pub name: String,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
    pub active: bool,
    #[serde(rename = "virtual")]
    pub virtual_: bool,
    pub identity: String,
}
fn mode(device: &str, registry: bool) -> Result<DEVMODEW, String> {
    let mut m = DEVMODEW::default();
    m.dmSize = size_of::<DEVMODEW>() as u16;
    if unsafe {
        EnumDisplaySettingsExW(
            wide(device).as_ptr(),
            if registry {
                ENUM_REGISTRY_SETTINGS
            } else {
                ENUM_CURRENT_SETTINGS
            },
            &mut m,
            0,
        )
    } == 0
    {
        return Err(crate::tr!("모니터 설정을 읽을 수 없습니다.").into());
    }
    Ok(m)
}
pub fn list() -> Vec<Monitor> {
    let mut result = Vec::new();
    for index in 0..64 {
        let mut d = DISPLAY_DEVICEW::default();
        d.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(ptr::null(), index, &mut d, 0) } == 0 {
            break;
        }
        if d.StateFlags & 8 != 0 {
            continue;
        }
        let description = text(&d.DeviceString);
        let virtual_ = description
            .to_lowercase()
            .contains("virtual display driver")
            || description.to_lowercase().contains("mttvdd");
        let active = d.StateFlags & 1 != 0;
        if !active && !virtual_ {
            continue;
        }
        let device = text(&d.DeviceName);
        let mut target = DISPLAY_DEVICEW::default();
        target.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        unsafe { EnumDisplayDevicesW(d.DeviceName.as_ptr(), 0, &mut target, 0) };
        let m = match mode(&device, !active) {
            Ok(m) => m,
            Err(_) if virtual_ => DEVMODEW::default(),
            Err(_) => continue,
        };
        let target_name = text(&target.DeviceString);
        let position = unsafe { m.Anonymous1.Anonymous2.dmPosition };
        result.push(Monitor {
            device,
            name: if target_name.is_empty() {
                description
            } else {
                target_name
            },
            left: position.x,
            top: position.y,
            width: m.dmPelsWidth,
            height: m.dmPelsHeight,
            primary: d.StateFlags & 4 != 0,
            active,
            virtual_,
            identity: text(&d.DeviceKey),
        });
    }
    result
}
pub fn find(device: &str) -> Result<Monitor, String> {
    list()
        .into_iter()
        .find(|m| m.device == device)
        .ok_or_else(|| {
            crate::tr!("선택한 모니터가 연결되어 있지 않습니다. PC 모니터 목록을 갱신하세요.")
                .into()
        })
}
/// Match the selected Windows device to an adapter-local Desktop Duplication output.
pub fn duplication_output(monitor: &Monitor) -> Result<(u32, u32), String> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    unsafe {
        let factory: IDXGIFactory1 =
            CreateDXGIFactory1().map_err(|_| crate::tr!("DirectX 화면 캡처 초기화 실패"))?;
        for adapter_index in 0..64 {
            let Ok(adapter) = factory.EnumAdapters1(adapter_index) else {
                break;
            };
            for output_index in 0..64 {
                let Ok(output) = adapter.EnumOutputs(output_index) else {
                    break;
                };
                let desc = output
                    .GetDesc()
                    .map_err(|_| crate::tr!("DirectX 모니터 정보 확인 실패"))?;
                if text(&desc.DeviceName) == monitor.device && desc.AttachedToDesktop.as_bool() {
                    let rect = desc.DesktopCoordinates;
                    if rect.left != monitor.left
                        || rect.top != monitor.top
                        || rect.right - rect.left != monitor.width as i32
                        || rect.bottom - rect.top != monitor.height as i32
                    {
                        return Err(
                            crate::tr!("모니터 구성이 변경되었습니다. 다시 시작하세요.").into()
                        );
                    }
                    if desc.Rotation
                        != windows::Win32::Graphics::Dxgi::Common::DXGI_MODE_ROTATION_IDENTITY
                    {
                        return Err(crate::tr!(
                            "회전된 모니터의 DirectX 캡처는 아직 지원하지 않습니다."
                        )
                        .into());
                    }
                    return Ok((adapter_index, output_index));
                }
            }
        }
    }
    Err(crate::tr!("선택한 모니터에서 DirectX 화면 캡처를 사용할 수 없습니다.").into())
}
fn change(device: &str, m: &DEVMODEW) -> Result<(), String> {
    let result = unsafe {
        ChangeDisplaySettingsExW(
            wide(device).as_ptr(),
            m,
            ptr::null_mut(),
            0x10000001,
            ptr::null(),
        )
    };
    if result != 0 {
        return Err(crate::tr!(
            "디스플레이 구성 변경 실패: {result}",
            result = result
        ));
    }
    let result = unsafe {
        ChangeDisplaySettingsExW(ptr::null(), ptr::null(), ptr::null_mut(), 0, ptr::null())
    };
    if result != 0 {
        return Err(crate::tr!(
            "디스플레이 구성 적용 실패: {result}",
            result = result
        ));
    }
    Ok(())
}
fn started(pid: u32) -> Option<u64> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut created = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut system = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(handle, &mut created, &mut exit, &mut system, &mut user);
        CloseHandle(handle);
        if ok == 0 {
            None
        } else {
            Some(((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64)
        }
    }
}
#[derive(Serialize, Deserialize)]
struct Saved {
    device: String,
    identity: String,
    active: bool,
    mode: String,
    pid: u32,
    process_started: Option<u64>,
}
pub struct Lease {
    saved: Option<Saved>,
}
fn save_journal_with(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    // Publish only complete, flushed bytes, and never replace another session.
    // Both paths are siblings, so this move cannot fall back to copying volumes.
    let staged = path.with_extension(format!("{}.pending", uuid::Uuid::new_v4()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged)?;
    let written = write(&mut file);
    drop(file);
    let result = written.and_then(|_| {
        let source: Vec<u16> = staged.as_os_str().encode_wide().chain(Some(0)).collect();
        let target: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    });
    if result.is_err() {
        let _ = std::fs::remove_file(staged);
    }
    result
}

impl Saved {
    fn restore_mode(&self, monitor: &Monitor) -> Result<DEVMODEW, String> {
        if !monitor.virtual_
            || monitor.primary
            || monitor.device != self.device
            || monitor.identity != self.identity
        {
            return Err(crate::tr!("모니터 구성이 변경되어 자동 복원을 중단했습니다.").into());
        }
        let bytes = hex::decode(&self.mode).map_err(|_| crate::tr!("화면 복원 기록 형식 오류"))?;
        if bytes.len() != size_of::<DEVMODEW>() {
            return Err(crate::tr!("화면 복원 기록 크기 오류").into());
        }
        let mut m: DEVMODEW = unsafe { zeroed() };
        unsafe {
            ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                (&mut m as *mut DEVMODEW).cast(),
                bytes.len(),
            )
        };
        // Only the fixed public structure was saved. Never let corrupt size
        // fields make Windows read nonexistent driver-private trailing data.
        if m.dmSize as usize != size_of::<DEVMODEW>() || m.dmDriverExtra != 0 {
            return Err(crate::tr!("화면 복원 기록 크기 오류").into());
        }
        if !self.active {
            m.dmFields = 0x20 | 0x80000 | 0x100000;
            m.dmPelsWidth = 0;
            m.dmPelsHeight = 0;
        }
        Ok(m)
    }
}

impl Lease {
    pub fn prepare(device: &str, width: u32, height: u32) -> Result<(Self, Monitor), String> {
        let monitor = find(device)?;
        if !monitor.virtual_ || monitor.primary {
            return Err(crate::tr!("확장 모드에는 보조 확장 모니터를 선택하세요.").into());
        }
        let original = mode(device, !monitor.active)?;
        let mut selected = None;
        for index in 0..1024 {
            let mut m = DEVMODEW::default();
            m.dmSize = size_of::<DEVMODEW>() as u16;
            if unsafe { EnumDisplaySettingsExW(wide(device).as_ptr(), index, &mut m, 0) } == 0 {
                break;
            }
            if (
                m.dmPelsWidth,
                m.dmPelsHeight,
                m.dmBitsPerPel,
                m.dmDisplayFrequency,
            ) == (width, height, 32, 60)
            {
                selected = Some(m);
                break;
            }
        }
        let mut m = selected.ok_or(crate::tr!(
            "확장 모니터에 요청한 60Hz 해상도 모드가 없습니다."
        ))?;
        let bytes = unsafe {
            std::slice::from_raw_parts(
                (&original as *const DEVMODEW).cast::<u8>(),
                size_of::<DEVMODEW>(),
            )
        };
        let saved = Saved {
            device: device.into(),
            identity: monitor.identity,
            active: monitor.active,
            mode: hex::encode(bytes),
            pid: std::process::id(),
            process_started: started(std::process::id()),
        };
        let path = data_path("display-session.json")?;
        let bytes = serde_json::to_vec(&saved).map_err(|e| e.to_string())?;
        save_journal_with(&path, |file| {
            file.write_all(&bytes).and_then(|_| file.sync_all())
        })
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                crate::tr!("이전 확장 세션이 있습니다. PC 화면 구성 복원을 실행하세요.")
            } else {
                crate::tr!("화면 복원 기록을 저장하지 못했습니다.")
            }
        })?;
        let mut lease = Self { saved: Some(saved) };
        m.dmFields = 0x20 | 0x80000 | 0x100000 | 0x40000 | 0x400000;
        m.Anonymous1.Anonymous2.dmPosition.x = list()
            .iter()
            .filter(|m| m.active && m.device != device)
            .map(|m| m.left + m.width as i32)
            .max()
            .unwrap_or(0);
        m.Anonymous1.Anonymous2.dmPosition.y = 0;
        m.dmPelsWidth = width;
        m.dmPelsHeight = height;
        m.dmBitsPerPel = 32;
        m.dmDisplayFrequency = 60;
        if let Err(e) = change(device, &m) {
            lease.restore()?;
            return Err(e);
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let current = find(device)?;
            if current.active && current.width == width && current.height == height {
                return Ok((lease, current));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        lease.restore()?;
        Err(crate::tr!("확장 모니터 활성화를 확인할 수 없습니다.").into())
    }
    pub fn restore(&mut self) -> Result<(), String> {
        let Some(saved) = &self.saved else {
            return Ok(());
        };
        let monitor = find(&saved.device)?;
        let m = saved.restore_mode(&monitor)?;
        change(&saved.device, &m)?;
        std::fs::remove_file(data_path("display-session.json")?)
            .map_err(|_| crate::tr!("복원 기록 제거 실패"))?;
        self.saved = None;
        Ok(())
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}
pub fn recover() -> Result<bool, String> {
    let path = data_path("display-session.json")?;
    if !path.exists() {
        return Ok(false);
    }
    let saved: Saved = serde_json::from_slice(
        &std::fs::read(&path).map_err(|_| crate::tr!("복원 기록 읽기 실패"))?,
    )
    .map_err(|_| crate::tr!("복원 기록 형식 오류"))?;
    ensure_owner_stopped(&saved)?;
    Lease { saved: Some(saved) }.restore()?;
    Ok(true)
}

fn ensure_owner_stopped(saved: &Saved) -> Result<(), String> {
    if let Some(now) = started(saved.pid) {
        if saved.process_started.is_none() || saved.process_started == Some(now) {
            return Err(
                crate::tr!("확장 화면을 사용 중인 AirWind가 있습니다. 먼저 중지하세요.").into(),
            );
        }
    } else {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, saved.pid);
            if !handle.is_null() {
                CloseHandle(handle);
                return Err(crate::tr!("확장 세션 소유자를 확인할 수 없습니다.").into());
            }
            if windows_sys::Win32::Foundation::GetLastError() == 5 {
                return Err(crate::tr!("확장 세션 소유자를 확인할 수 없습니다.").into());
            }
        }
    }
    Ok(())
}

/// Only used by the installer for a newly created secondary virtual output.
pub fn detach_new_virtual(device: &str) -> Result<(), String> {
    let monitor = find(device)?;
    if !monitor.virtual_ || monitor.primary {
        return Err(crate::tr!("보조 확장 모니터만 비활성화할 수 있습니다.").into());
    }
    if monitor.active {
        let mut mode = mode(device, false)?;
        mode.dmFields = 0x20 | 0x80000 | 0x100000;
        mode.dmPelsWidth = 0;
        mode.dmPelsHeight = 0;
        change(device, &mode)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_journal_write_does_not_block_the_next_session() {
        let directory =
            std::env::temp_dir().join(format!("airwind-journal-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("display-session.json");
        for after_full_write in [false, true] {
            let result = save_journal_with(&path, |file| {
                file.write_all(if after_full_write {
                    b"{}"
                } else {
                    b"{\"device\":"
                })?;
                Err(std::io::Error::other("injected write/flush failure"))
            });
            assert!(result.is_err());
            assert!(
                !path.exists(),
                "a partial journal blocks every later extension attempt"
            );
            assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0);
        }
        save_journal_with(&path, |file| {
            file.write_all(b"complete record")?;
            file.sync_all()
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"complete record");
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn publishing_a_journal_never_replaces_a_concurrent_session() {
        let directory =
            std::env::temp_dir().join(format!("airwind-journal-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("display-session.json");
        let result = save_journal_with(&path, |file| {
            file.write_all(b"new record")?;
            file.sync_all()?;
            // Another session claimed the final name while we were writing.
            std::fs::write(&path, b"existing session")
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"existing session");
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    fn fixture() -> (Saved, Monitor) {
        let mut mode = DEVMODEW::default();
        mode.dmSize = size_of::<DEVMODEW>() as u16;
        mode.dmPelsWidth = 1920;
        mode.dmPelsHeight = 1080;
        let bytes = unsafe {
            std::slice::from_raw_parts(
                (&mode as *const DEVMODEW).cast::<u8>(),
                size_of::<DEVMODEW>(),
            )
        };
        let monitor = Monitor {
            device: "test-device".into(),
            name: "test VDD".into(),
            left: 1920,
            top: 0,
            width: 1920,
            height: 1080,
            primary: false,
            active: true,
            virtual_: true,
            identity: "test-identity".into(),
        };
        let saved = Saved {
            device: monitor.device.clone(),
            identity: monitor.identity.clone(),
            active: true,
            mode: hex::encode(bytes),
            pid: std::process::id(),
            process_started: started(std::process::id()),
        };
        (saved, monitor)
    }

    #[test]
    fn recovery_refuses_physical_primary_or_replaced_displays() {
        let (saved, monitor) = fixture();
        assert!(saved.restore_mode(&monitor).is_ok());
        let mut physical = monitor.clone();
        physical.virtual_ = false;
        let mut primary = monitor.clone();
        primary.primary = true;
        let mut replaced = monitor.clone();
        replaced.identity = "replacement".into();
        let mut other_device = monitor.clone();
        other_device.device = "other-device".into();
        for rejected in [physical, primary, replaced, other_device] {
            assert!(saved.restore_mode(&rejected).is_err());
        }
    }

    #[test]
    fn recovery_rejects_corrupt_mode_sizes_and_restores_detached_state() {
        let (mut saved, monitor) = fixture();
        let valid = saved.mode.clone();
        for bad in ["invalid hex".into(), "00".into()] {
            saved.mode = bad;
            assert!(saved.restore_mode(&monitor).is_err());
        }
        for field in [
            std::mem::offset_of!(DEVMODEW, dmSize),
            std::mem::offset_of!(DEVMODEW, dmDriverExtra),
        ] {
            let mut bytes = hex::decode(&valid).unwrap();
            bytes[field..field + 2].copy_from_slice(&u16::MAX.to_le_bytes());
            saved.mode = hex::encode(bytes);
            assert!(saved.restore_mode(&monitor).is_err());
        }
        saved.mode = valid;
        saved.active = false;
        let detached = saved.restore_mode(&monitor).unwrap();
        assert_eq!((detached.dmPelsWidth, detached.dmPelsHeight), (0, 0));
    }

    #[test]
    fn recovery_preserves_a_live_owners_session_and_handles_pid_reuse() {
        let (mut saved, _) = fixture();
        let created = saved
            .process_started
            .expect("current process creation time");
        assert!(ensure_owner_stopped(&saved).is_err());
        saved.process_started = None;
        assert!(ensure_owner_stopped(&saved).is_err());
        saved.process_started = Some(created - 1);
        assert!(ensure_owner_stopped(&saved).is_ok());
    }
}
