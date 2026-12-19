use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub auto_scan: bool,
    pub language: Language,
    pub responsive: bool,
    pub sync_ms: i32,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            auto_scan: true,
            language: Language::default(),
            responsive: true,
            sync_ms: crate::sync::DEFAULT_MS,
        }
    }
}

pub fn path() -> io::Result<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|root| PathBuf::from(root).join("AirWind/preferences.json"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA is missing"))
}

pub fn load(path: &Path) -> io::Result<Preferences> {
    match std::fs::read(path) {
        Ok(bytes) => {
            let mut saved: Preferences =
                serde_json::from_slice(&bytes).map_err(io::Error::other)?;
            if !(crate::sync::MIN_MS..=crate::sync::MAX_MS).contains(&saved.sync_ms) {
                saved.sync_ms = crate::sync::DEFAULT_MS;
            }
            Ok(saved)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
        Err(error) => Err(error),
    }
}

pub fn save(path: &Path, preferences: &Preferences) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        use std::io::Write;
        let bytes = serde_json::to_vec_pretty(preferences).map_err(io::Error::other)?;
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_on_and_retains_both_values_across_reload() {
        let folder =
            std::env::temp_dir().join(format!("airwind-preferences-test-{}", std::process::id()));
        let path = folder.join("preferences.json");
        let _ = std::fs::remove_file(&path);
        assert!(load(&path).unwrap().auto_scan);
        save(
            &path,
            &Preferences {
                auto_scan: false,
                language: Language::English,
                responsive: false,
                sync_ms: 50,
            },
        )
        .unwrap();
        assert!(!load(&path).unwrap().auto_scan);
        assert_eq!(load(&path).unwrap().sync_ms, 50);
        assert!(!load(&path).unwrap().responsive);
        assert_eq!(load(&path).unwrap().language, Language::English);
        save(
            &path,
            &Preferences {
                auto_scan: true,
                language: Language::Korean,
                ..Preferences::default()
            },
        )
        .unwrap();
        assert!(load(&path).unwrap().auto_scan);
        assert_eq!(load(&path).unwrap().language, Language::Korean);
        assert_eq!(load(&path).unwrap().sync_ms, 0);
        assert!(load(&path).unwrap().responsive);
        std::fs::write(&path, r#"{"sync_ms":1501,"auto_scan":false}"#).unwrap();
        let saved = load(&path).unwrap();
        assert_eq!(saved.sync_ms, 0);
        assert!(!saved.auto_scan);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }

    #[test]
    fn old_and_unknown_language_preferences_keep_other_settings() {
        for json in [
            r#"{"auto_scan":false}"#,
            r#"{"auto_scan":false,"language":"fr"}"#,
        ] {
            let saved: Preferences = serde_json::from_str(json).unwrap();
            assert!(!saved.auto_scan);
            assert_eq!(saved.language, Language::Korean);
            assert!(saved.responsive);
            assert_eq!(saved.sync_ms, 0);
        }
        let saved: Preferences = serde_json::from_str(r#"{"language":"en"}"#).unwrap();
        assert!(saved.auto_scan);
        assert_eq!(saved.language, Language::English);
    }
}
