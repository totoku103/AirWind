//! Native Windows DPAPI store, compatible with the previous engine's format.
use std::{collections::BTreeMap, path::PathBuf, ptr};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
pub fn data_path(name: &str) -> Result<PathBuf, String> {
    let root =
        std::env::var_os("LOCALAPPDATA").ok_or(crate::tr!("Windows 사용자 저장소가 없습니다."))?;
    let dir = PathBuf::from(root).join("AirWind");
    std::fs::create_dir_all(&dir).map_err(|_| crate::tr!("사용자 저장소를 만들 수 없습니다."))?;
    Ok(dir.join(name))
}
fn protect(data: &[u8], decrypt: bool) -> Result<Vec<u8>, String> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if decrypt {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                1,
                &mut out,
            )
        } else {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                1,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(crate::tr!("Windows 인증 저장소를 읽거나 저장하지 못했습니다.").into());
        }
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Ok(result)
    }
}
pub struct Vault {
    pub values: BTreeMap<String, String>,
    path: PathBuf,
    pub load_error: Option<String>,
}
impl Vault {
    pub fn load() -> Result<Self, String> {
        Ok(Self::open(data_path("credentials.bin")?))
    }
    pub fn open(path: PathBuf) -> Self {
        match Self::read(&path) {
            Ok(values) => Self {
                values,
                path,
                load_error: None,
            },
            Err(error) => Self {
                values: BTreeMap::new(),
                path,
                load_error: Some(error),
            },
        }
    }
    fn read(path: &std::path::Path) -> Result<BTreeMap<String, String>, String> {
        if !path.exists() {
            return Ok(BTreeMap::new());
        }
        let bytes =
            std::fs::read(path).map_err(|_| crate::tr!("저장된 인증 정보를 읽지 못했습니다."))?;
        let values = serde_json::from_slice(&protect(&bytes, true)?)
            .map_err(|_| crate::tr!("저장된 인증 정보 형식이 올바르지 않습니다."))?;
        Ok(values)
    }
    pub fn ensure_readable(&self) -> Result<(), String> {
        if self.load_error.is_some() {
            Err(crate::tr!("인증 저장소를 읽을 수 없습니다. 설정에서 TV 인증·검색 초기화를 실행하세요. 기존 파일은 복구용으로 보관됩니다.").into())
        } else {
            Ok(())
        }
    }
    pub fn put(&mut self, key: String, value: String) -> Result<(), String> {
        self.ensure_readable()?;
        let mut next = self.values.clone();
        next.insert(key, value);
        self.save(next)
    }
    pub fn clear(&mut self) -> Result<(), String> {
        // Reset is an explicit user action. Never overwrite unreadable credentials
        // on startup or pairing; retain the encrypted original for recovery.
        if self.load_error.is_some() && self.path.exists() {
            let backup = self
                .path
                .with_extension(format!("corrupt-{}.bin", uuid::Uuid::new_v4()));
            std::fs::rename(&self.path, &backup).map_err(|_| crate::tr!("인증 정보 저장 실패"))?;
            if let Err(error) = self.save(BTreeMap::new()) {
                let _ = std::fs::rename(&backup, &self.path);
                return Err(error);
            }
            self.load_error = None;
            return Ok(());
        }
        self.save(BTreeMap::new())?;
        self.load_error = None;
        Ok(())
    }
    fn save(&mut self, next: BTreeMap<String, String>) -> Result<(), String> {
        let path = &self.path;
        let temp = path.with_extension("rust.tmp");
        let bytes = serde_json::to_vec(&next).map_err(|_| crate::tr!("인증 정보 저장 실패"))?;
        use std::io::Write;
        let mut file =
            std::fs::File::create(&temp).map_err(|_| crate::tr!("인증 정보 저장 실패"))?;
        file.write_all(&protect(&bytes, false)?)
            .and_then(|_| file.sync_all())
            .map_err(|_| crate::tr!("인증 정보 저장 실패"))?;
        drop(file);
        std::fs::rename(temp, path).map_err(|_| crate::tr!("인증 정보 저장 실패"))?;
        self.values = next;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_corrupt_reset_preserves_original_and_can_be_retried() {
        let directory =
            std::env::temp_dir().join(format!("airwind-reset-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("credentials.bin");
        let blocked_temp = path.with_extension("rust.tmp");
        std::fs::write(&path, b"original unreadable data").unwrap();
        std::fs::create_dir(&blocked_temp).unwrap();
        let mut vault = Vault::open(path.clone());
        assert!(vault.clear().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"original unreadable data");
        assert!(vault.ensure_readable().is_err());
        assert!(vault.put("test".into(), "new".into()).is_err());
        std::fs::remove_dir(&blocked_temp).unwrap();
        vault.clear().unwrap();
        assert!(Vault::open(path).ensure_readable().is_ok());
        assert!(vault.ensure_readable().is_ok());
        std::fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn failed_save_keeps_previous_disk_and_memory_values() {
        let directory =
            std::env::temp_dir().join(format!("airwind-save-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("credentials.bin");
        let mut vault = Vault::open(path.clone());
        vault.put("device".into(), "old".into()).unwrap();
        let previous = std::fs::read(&path).unwrap();
        std::fs::create_dir(path.with_extension("rust.tmp")).unwrap();
        assert!(vault.put("device".into(), "new".into()).is_err());
        assert_eq!(vault.values.get("device").unwrap(), "old");
        assert_eq!(std::fs::read(&path).unwrap(), previous);
        assert_eq!(Vault::open(path).values.get("device").unwrap(), "old");
        std::fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn dpapi_round_trip() {
        let input = b"native-airwind-test";
        assert_eq!(
            protect(&protect(input, false).unwrap(), true).unwrap(),
            input
        );
    }
}
