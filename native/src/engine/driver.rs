//! Scoped, elevated native VDD installation.
use super::{display, vault::data_path};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{mem::size_of, path::PathBuf, ptr};
use windows_sys::Win32::{
    Devices::DeviceAndDriverInstallation::*,
    Foundation::{CloseHandle, GetLastError},
    System::Threading::*,
    UI::Shell::*,
};
const CONFIG: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?><vdd_settings><monitors><count>1</count></monitors><gpu><friendlyname>default</friendlyname></gpu><resolutions><resolution><width>1280</width><height>720</height><refresh_rate>60</refresh_rate></resolution><resolution><width>1920</width><height>1080</height><refresh_rate>60</refresh_rate></resolution></resolutions><options><HardwareCursor>false</HardwareCursor><CustomEdid>false</CustomEdid><logging>false</logging><debuglogging>false</debuglogging></options></vdd_settings>";
const DISPLAY_CLASS: windows_sys::core::GUID = windows_sys::core::GUID {
    data1: 0x4d36e968,
    data2: 0xe325,
    data3: 0x11ce,
    data4: [0xbf, 0xc1, 0x08, 0, 0x2b, 0xe1, 0x03, 0x18],
};

fn contains_mttvdd(ids: &[u16]) -> bool {
    ids.split(|unit| *unit == 0)
        .any(|id| String::from_utf16_lossy(id).eq_ignore_ascii_case("Root\\MttVDD"))
}

/// PnP devices are visible even when the current RDP session hides their outputs.
/// A failed enumeration must never authorize installing another root device.
fn device_registered() -> Result<bool, String> {
    use windows_sys::Win32::Foundation::{ERROR_INVALID_DATA, ERROR_NO_MORE_ITEMS};
    unsafe {
        let handle =
            SetupDiGetClassDevsW(&DISPLAY_CLASS, ptr::null(), ptr::null_mut(), DIGCF_PRESENT);
        if handle as isize == -1 {
            return Err(crate::tr!(
                "기존 디스플레이 장치를 확인하지 못했습니다. 설치를 중단했습니다."
            )
            .into());
        }
        let result = (|| {
            for index in 0..4096 {
                let mut dev = SP_DEVINFO_DATA::default();
                dev.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
                if SetupDiEnumDeviceInfo(handle, index, &mut dev) == 0 {
                    if GetLastError() == ERROR_NO_MORE_ITEMS {
                        return Ok(false);
                    }
                    break;
                }
                let mut ids = vec![0u16; 32768];
                let mut kind = 0;
                let mut bytes = 0;
                if SetupDiGetDeviceRegistryPropertyW(
                    handle,
                    &dev,
                    SPDRP_HARDWAREID,
                    &mut kind,
                    ids.as_mut_ptr().cast(),
                    (ids.len() * 2) as u32,
                    &mut bytes,
                ) == 0
                {
                    if GetLastError() == ERROR_INVALID_DATA {
                        continue;
                    }
                    break;
                }
                if kind != windows_sys::Win32::System::Registry::REG_MULTI_SZ
                    || bytes as usize > ids.len() * 2
                    || bytes % 2 != 0
                {
                    break;
                }
                if contains_mttvdd(&ids[..bytes as usize / 2]) {
                    return Ok(true);
                }
            }
            Err(
                crate::tr!("기존 디스플레이 장치를 확인하지 못했습니다. 설치를 중단했습니다.")
                    .into(),
            )
        })();
        SetupDiDestroyDeviceInfoList(handle);
        result
    }
}

fn existing_installation() -> Result<Option<Value>, String> {
    if display::list().iter().any(|monitor| monitor.virtual_) {
        return Ok(Some(json!({"installed":false})));
    }
    if device_registered()? {
        return Ok(Some(json!({"installed":false,"message":crate::tr!(
            "드라이버는 이미 설치되어 있지만 현재 Windows 세션에서 모니터가 보이지 않습니다. 원격 접속 대신 PC에 직접 로그인한 뒤 모니터 목록을 갱신하세요."
        )})));
    }
    Ok(None)
}

pub fn helper() -> Option<i32> {
    if !std::env::args().any(|a| a == "--install-vdd") {
        return None;
    }
    let report = std::env::args()
        .skip_while(|a| a != "--report")
        .nth(1)
        .map(PathBuf::from);
    let result = install();
    let value = match &result {
        Ok(v) => v.clone(),
        Err(e) => json!({"error":e}),
    };
    if let Some(path) = report {
        let _ = std::fs::write(path, serde_json::to_vec(&value).unwrap());
    }
    Some(if result.is_ok() { 0 } else { 1 })
}
pub fn request() -> Result<Value, String> {
    if let Some(existing) = existing_installation()? {
        return Ok(existing);
    }
    let report = data_path(&format!("driver-install-{}.json", uuid::Uuid::new_v4()))?;
    let exe = std::env::current_exe().map_err(|_| crate::tr!("앱 실행 경로를 찾지 못했습니다."))?;
    let verb = display::wide("runas");
    let file = display::wide(&exe.to_string_lossy());
    let params = display::wide(&format!(
        "--install-vdd --language {} --report \"{}\"",
        crate::i18n::language().code(),
        report.display()
    ));
    let root = display::wide(&crate::backend::project_root()?.to_string_lossy());
    let mut info = SHELLEXECUTEINFOW::default();
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = 0x40;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.lpDirectory = root.as_ptr();
    info.nShow = 0;
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            return Err(if GetLastError() == 1223 {
                crate::tr!("Windows 관리자 권한 요청을 취소했습니다.")
            } else {
                crate::tr!("드라이버 설치 실행 실패")
            }
            .into());
        }
        let status = WaitForSingleObject(info.hProcess, 300000);
        CloseHandle(info.hProcess);
        if status == 258 {
            return Err(crate::tr!("드라이버 설치 시간이 초과되었습니다.").into());
        }
    }
    let bytes = std::fs::read(&report).map_err(|_| crate::tr!("드라이버 설치 결과가 없습니다."))?;
    let _ = std::fs::remove_file(report);
    let mut value: Value =
        serde_json::from_slice(&bytes).map_err(|_| crate::tr!("드라이버 설치 결과 형식 오류"))?;
    if let Some(e) = value["error"].as_str() {
        return Err(e.into());
    }
    if value["installed"] == true && value["instance_id"].is_string() {
        // A receipt identifies the one device registered by this installation.
        // It is documentation, never authority for an elevated automatic deletion.
        let saved = data_path("driver-installation.json").and_then(|path| {
            std::fs::write(path, serde_json::to_vec_pretty(&value).unwrap())
                .map_err(|_| crate::tr!("드라이버 설치 기록을 저장하지 못했습니다.").to_owned())
        });
        if saved.is_err() {
            let detail = value["message"].as_str().unwrap_or("");
            value["message"] = json!(format!(
                "{detail}\n{}",
                crate::tr!("드라이버 설치 기록을 저장하지 못했습니다.")
            ));
        }
    }
    Ok(value)
}
pub fn result_message(value: &Value) -> String {
    let status = if value["reboot_required"] == true {
        crate::tr!("드라이버 설치 완료 · Windows를 재시작한 뒤 확장 모니터를 사용하세요.")
    } else if value["installed"] == false {
        crate::tr!("기존 확장 모니터 드라이버를 사용합니다.")
    } else {
        crate::tr!("확장 모니터 드라이버 설치 완료")
    };
    match value["message"].as_str().filter(|s| !s.is_empty()) {
        Some(detail) => format!("{status}\n{detail}"),
        None => status.into(),
    }
}
fn install() -> Result<Value, String> {
    unsafe {
        if IsUserAnAdmin() == 0 {
            return Err(
                crate::tr!("확장 모니터 드라이버 설치에는 관리자 권한이 필요합니다.").into(),
            );
        }
    }
    // Recheck after elevation in case another installation finished meanwhile.
    if let Some(existing) = existing_installation()? {
        return Ok(existing);
    }
    let root = crate::backend::project_root()?;
    let directory = root.join("third_party/vdd/driver/VirtualDisplayDriver");
    for (name, expected) in [
        (
            "mttvdd.cat",
            "08a0093fc9b2e32b287a6f8a77ca4de0a31830d29fc33d2b13a918dc859468f6",
        ),
        (
            "MttVDD.dll",
            "c9ca837f57a98fbd43bc416a7f535a95843626e7759eaf85cf0cd7ce334dbb05",
        ),
        (
            "MttVDD.inf",
            "550d211fe481e74dfe3f9d724ed78be48b3a9113405965d683d9373e8d672f5d",
        ),
    ] {
        let data = std::fs::read(directory.join(name))
            .map_err(|_| crate::tr!("드라이버 파일이 없습니다."))?;
        if hex::encode(Sha256::digest(data)) != expected {
            return Err(crate::tr!("확장 모니터 드라이버 검증 실패").into());
        }
    }
    let config = PathBuf::from(std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()))
        .join("VirtualDisplayDriver");
    std::fs::create_dir_all(&config).map_err(|_| crate::tr!("드라이버 설정 폴더 생성 실패"))?;
    let file = config.join("vdd_settings.xml");
    if !file.exists() {
        std::fs::write(file, CONFIG).map_err(|_| crate::tr!("드라이버 설정 저장 실패"))?
    }
    unsafe {
        let handle = SetupDiCreateDeviceInfoList(&DISPLAY_CLASS, ptr::null_mut());
        if handle as isize == -1 {
            return Err(crate::tr!("드라이버 장치 목록 생성 실패").into());
        }
        let mut dev = SP_DEVINFO_DATA::default();
        dev.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        let mut registered = false;
        let result = (|| {
            if SetupDiCreateDeviceInfoW(
                handle,
                display::wide("Display").as_ptr(),
                &DISPLAY_CLASS,
                display::wide("Virtual Display Driver").as_ptr(),
                ptr::null_mut(),
                1,
                &mut dev,
            ) == 0
            {
                return Err(crate::tr!("드라이버 장치 생성 실패").into());
            }
            let hw = display::wide("Root\\MttVDD\0");
            if SetupDiSetDeviceRegistryPropertyW(
                handle,
                &mut dev,
                1,
                hw.as_ptr().cast(),
                (hw.len() * 2) as u32,
            ) == 0
            {
                return Err(crate::tr!("드라이버 장치 ID 설정 실패").into());
            }
            if SetupDiCallClassInstaller(0x19, handle, &dev) == 0 {
                return Err(crate::tr!("드라이버 장치 등록 실패").into());
            }
            registered = true;
            let mut instance = [0u16; 512];
            if SetupDiGetDeviceInstanceIdW(
                handle,
                &dev,
                instance.as_mut_ptr(),
                instance.len() as u32,
                ptr::null_mut(),
            ) == 0
            {
                return Err(crate::tr!("드라이버 장치 ID 설정 실패").into());
            }
            let end = instance
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(instance.len());
            let instance_id = String::from_utf16_lossy(&instance[..end]);
            let mut reboot = 0;
            if UpdateDriverForPlugAndPlayDevicesW(
                ptr::null_mut(),
                display::wide("Root\\MttVDD").as_ptr(),
                display::wide(&directory.join("MttVDD.inf").to_string_lossy()).as_ptr(),
                1,
                &mut reboot,
            ) == 0
            {
                return Err(crate::tr!("드라이버 설치 실패").into());
            }
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < deadline {
                let virtuals: Vec<_> = display::list()
                    .into_iter()
                    .filter(|m| m.virtual_ && !m.primary)
                    .collect();
                if !virtuals.is_empty() {
                    for monitor in virtuals {
                        display::detach_new_virtual(&monitor.device)?;
                    }
                    return Ok(
                        json!({"installed":true,"reboot_required":reboot!=0,"instance_id":instance_id}),
                    );
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            Ok(
                json!({"installed":true,"reboot_required":reboot!=0,"instance_id":instance_id,"message":crate::tr!("설치는 완료되었으나 모니터 인식은 재시작 후 확인해야 합니다.")}),
            )
        })();
        if result.is_err() && registered {
            SetupDiCallClassInstaller(5, handle, &dev);
        }
        SetupDiDestroyDeviceInfoList(handle);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_id_requires_an_exact_multistring_entry() {
        assert!(contains_mttvdd(&display::wide(
            "Other\\Device\0ROOT\\MTTVDD\0"
        )));
        assert!(!contains_mttvdd(&display::wide("Root\\MttVDD-Other\0")));
        assert!(!contains_mttvdd(&display::wide("Other\\Root\\MttVDD\0")));
        assert!(!contains_mttvdd(&[0, 0]));
    }

    #[test]
    #[ignore = "requires an already registered MttVDD; read-only, never installs or removes devices"]
    fn existing_pnp_driver_prevents_another_installation() {
        assert!(device_registered().unwrap());
        let result = existing_installation().unwrap().unwrap();
        assert_eq!(result["installed"], false);
        assert!(result.get("instance_id").is_none());
    }
}
