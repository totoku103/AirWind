//! Obtain FFmpeg directly from its distributor; public AirWind ZIPs do not contain it.
use super::{Emitter, vault::data_path};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    sync::OnceLock,
};
use tokio::{
    process::Command,
    time::{Duration, timeout},
};

const URL: &str = "https://github.com/GyanD/codexffmpeg/releases/download/9.0.2/ffmpeg-9.0.2-essentials_build.zip";
const ARCHIVE_SHA256: &str = "60f467265b1e312373dbcd92200c2618a74850f98d3d078e94296bb3fa2047ba";
const ARCHIVE_SIZE: u64 = 114_768_076;
const ARCHIVE_ENTRY: &str = "ffmpeg-9.0.2-essentials_build/bin/ffmpeg.exe";
const SHA256: &str = "3256173f3f8bffd7df12227c68adf68025edb1832273a9530688a7bb1ed8edec";
const SIZE: u64 = 105_423_872;
static VERIFIED: OnceLock<PathBuf> = OnceLock::new();

fn cache_path() -> Result<PathBuf, String> {
    data_path("components/ffmpeg-9.0.2-3256173f3f8b/ffmpeg.exe")
}

fn verify(path: &Path, size: u64, digest: &str) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    if file.metadata().map(|m| m.len()).ok() != Some(size) {
        return false;
    }
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hash.update(&buffer[..n]),
            Err(_) => return false,
        }
    }
    hex::encode(hash.finalize()) == digest
}

pub fn ffmpeg_path() -> Result<PathBuf, String> {
    if let Some(path) = VERIFIED.get() {
        return Ok(path.clone());
    }
    let root = crate::backend::project_root()?;
    for path in [
        root.join("third_party/ffmpeg/bin/ffmpeg.exe"),
        cache_path()?,
    ] {
        if verify(&path, SIZE, SHA256) {
            let _ = VERIFIED.set(path.clone());
            return Ok(path);
        }
    }
    Err(crate::tr!("FFmpeg 준비가 필요합니다. 앱을 다시 실행해 구성요소를 다운로드하세요.").into())
}

struct PartialDownload(PathBuf);
impl Drop for PartialDownload {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub async fn prepare(emit: &Emitter) -> Result<(), String> {
    emit.event(
        "component_state",
        json!(crate::tr!("영상 구성요소 확인 중…")),
    );
    if tokio::task::spawn_blocking(ffmpeg_path)
        .await
        .ok()
        .is_some_and(|r| r.is_ok())
    {
        return Ok(());
    }
    download_into(cache_path()?, emit).await
}

async fn download_into(target: PathBuf, emit: &Emitter) -> Result<(), String> {
    std::fs::create_dir_all(target.parent().unwrap())
        .map_err(|_| crate::tr!("영상 구성요소 저장 폴더를 만들 수 없습니다."))?;
    let staged =
        PartialDownload(target.with_extension(format!("{}.download", uuid::Uuid::new_v4())));
    emit.event(
        "component_state",
        json!(crate::tr!(
            "FFmpeg 다운로드 중 · 약 110MB · 첫 실행에 인터넷이 필요합니다."
        )),
    );
    // Paths/URL travel as environment data, never as interpolated shell code.
    let powershell =
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let script = "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; Invoke-WebRequest -UseBasicParsing -Uri $env:AIRWIND_COMPONENT_URL -OutFile $env:AIRWIND_COMPONENT_TARGET -TimeoutSec 120";
    let mut command = Command::new(&powershell);
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ])
        .env("AIRWIND_COMPONENT_URL", URL)
        .env("AIRWIND_COMPONENT_TARGET", &staged.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .kill_on_drop(true);
    let status = timeout(Duration::from_secs(150), command.status()).await;
    if !matches!(status, Ok(Ok(s)) if s.success()) {
        return Err(crate::tr!("FFmpeg 다운로드 실패. 인터넷 연결과 Windows PowerShell 실행을 확인한 뒤 다시 시도하세요.").into());
    }
    emit.event(
        "component_state",
        json!(crate::tr!("다운로드 파일 검증 중…")),
    );
    let path = staged.0.clone();
    if !tokio::task::spawn_blocking(move || verify(&path, ARCHIVE_SIZE, ARCHIVE_SHA256))
        .await
        .unwrap_or(false)
    {
        return Err(crate::tr!(
            "FFmpeg 파일 검증 실패. 파일을 실행하지 않았습니다. 다시 다운로드하세요."
        )
        .into());
    }
    let extracted =
        PartialDownload(target.with_extension(format!("{}.extracted", uuid::Uuid::new_v4())));
    // Only one exact member is read into a fixed destination. ZIP paths are never
    // used as destination paths; archive hash, member size and EXE hash are pinned.
    let extract_script = "$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.IO.Compression.FileSystem; $z=[IO.Compression.ZipFile]::OpenRead($env:AIRWIND_COMPONENT_ARCHIVE); try { $e=$z.GetEntry($env:AIRWIND_COMPONENT_ENTRY); if (!$e -or $e.Length -ne [long]$env:AIRWIND_COMPONENT_SIZE) { throw 'Invalid entry' }; [IO.Compression.ZipFileExtensions]::ExtractToFile($e,$env:AIRWIND_COMPONENT_TARGET,$false) } finally { $z.Dispose() }";
    let mut extract = Command::new(&powershell);
    extract
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            extract_script,
        ])
        .env("AIRWIND_COMPONENT_ARCHIVE", &staged.0)
        .env("AIRWIND_COMPONENT_ENTRY", ARCHIVE_ENTRY)
        .env("AIRWIND_COMPONENT_SIZE", SIZE.to_string())
        .env("AIRWIND_COMPONENT_TARGET", &extracted.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .kill_on_drop(true);
    let extracted_status = timeout(Duration::from_secs(30), extract.status()).await;
    let path = extracted.0.clone();
    if !matches!(extracted_status, Ok(Ok(status)) if status.success())
        || !tokio::task::spawn_blocking(move || verify(&path, SIZE, SHA256))
            .await
            .unwrap_or(false)
    {
        return Err(crate::tr!(
            "FFmpeg 파일 검증 실패. 파일을 실행하지 않았습니다. 다시 다운로드하세요."
        )
        .into());
    }
    // Existing corrupt data is removed only after a replacement passes verification.
    if target.exists() {
        std::fs::remove_file(&target)
            .map_err(|_| crate::tr!("영상 구성요소를 저장할 수 없습니다."))?;
    }
    std::fs::rename(&extracted.0, &target)
        .map_err(|_| crate::tr!("영상 구성요소를 저장할 수 없습니다."))?;
    let _ = VERIFIED.set(target);
    Ok(())
}

pub fn run_if_requested() -> Option<i32> {
    if !std::env::args().any(|a| a == "--prepare-components") {
        return None;
    }
    let (sender, _) = std::sync::mpsc::channel();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let result = runtime.block_on(prepare(&Emitter { sender, ctx: None }));
    if let Some(report) = std::env::args().skip_while(|a| a != "--report").nth(1) {
        let value = match &result {
            Ok(()) => json!({"ok":true,"sha256":SHA256,"bytes":SIZE}),
            Err(error) => json!({"ok":false,"error":error}),
        };
        if std::fs::write(report, serde_json::to_vec_pretty(&value).unwrap()).is_err() {
            return Some(1);
        }
    }
    Some(if result.is_ok() { 0 } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "downloads from the pinned distributor into a unique temporary directory, then cancels"]
    async fn cancelling_live_download_removes_partial_file() {
        let directory =
            std::env::temp_dir().join(format!("airwind-cancel-test-{}", uuid::Uuid::new_v4()));
        let target = directory.join("ffmpeg.exe");
        let (sender, _) = std::sync::mpsc::channel();
        let task =
            tokio::spawn(
                async move { download_into(target, &Emitter { sender, ctx: None }).await },
            );
        timeout(Duration::from_secs(25), async {
            loop {
                if let Ok(entries) = std::fs::read_dir(&directory) {
                    if entries.filter_map(Result::ok).any(|entry| {
                        entry.path().extension().is_some_and(|e| e == "download")
                            && entry.metadata().is_ok_and(|m| m.len() > 0)
                    }) {
                        break;
                    }
                }
                assert!(
                    !task.is_finished(),
                    "download finished before cancellation could be exercised"
                );
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        task.abort();
        let _ = task.await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let remaining: Vec<_> = std::fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert!(
            remaining.is_empty(),
            "cancelled download left files: {remaining:?}"
        );
        std::fs::remove_dir(directory).unwrap();
    }
    #[test]
    fn downloaded_file_must_match_size_and_digest() {
        let staged = PartialDownload(
            std::env::temp_dir().join(format!("airwind-component-{}", uuid::Uuid::new_v4())),
        );
        let content = b"component test data";
        let digest = hex::encode(Sha256::digest(content));
        assert!(!verify(&staged.0, content.len() as u64, &digest));
        std::fs::write(&staged.0, content).unwrap();
        assert!(verify(&staged.0, content.len() as u64, &digest));
        assert!(!verify(&staged.0, content.len() as u64 + 1, &digest));
        std::fs::write(&staged.0, b"Component test data").unwrap();
        assert!(!verify(&staged.0, content.len() as u64, &digest));
    }
    #[test]
    fn incomplete_download_is_cleaned_up() {
        let path = std::env::temp_dir().join(format!("airwind-component-{}", uuid::Uuid::new_v4()));
        {
            let staged = PartialDownload(path.clone());
            std::fs::write(&staged.0, b"partial").unwrap();
        }
        assert!(!path.exists());
    }
}
