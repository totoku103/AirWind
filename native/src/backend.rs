use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
};
pub struct Backend {
    pub events: Receiver<Value>,
    input: tokio::sync::mpsc::UnboundedSender<Value>,
    thread: Option<thread::JoinHandle<()>>,
}
pub fn project_root() -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    if let Some(p) = std::env::var_os("AIRWIND_ROOT") {
        candidates.push(PathBuf::from(p))
    }
    if let Ok(p) = std::env::current_exe() {
        candidates.extend(p.ancestors().map(Path::to_path_buf))
    }
    if let Ok(p) = std::env::current_dir() {
        candidates.extend(p.ancestors().map(Path::to_path_buf))
    }
    #[cfg(debug_assertions)]
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".."));
    candidates
        .into_iter()
        .find(|root| {
            root.join("AIRWIND-PACKAGE.json").is_file()
                || root.join("third_party/ffmpeg/bin/ffmpeg.exe").is_file()
                || root.join("native/Cargo.toml").is_file()
        })
        .ok_or_else(|| {
            crate::tr!("앱 구성 파일을 찾을 수 없습니다. AIRWIND_ROOT를 지정하세요.").into()
        })
}
impl Backend {
    pub fn launch(ctx: eframe::egui::Context) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .enable_all()
            .build()
            .map_err(|_| crate::tr!("Rust 전송 엔진 초기화 실패"))?;
        let (send, events) = mpsc::channel();
        let (input, requests) = tokio::sync::mpsc::unbounded_channel();
        let thread = thread::Builder::new()
            .name("airwind-engine".into())
            .spawn(move || {
                let emit = crate::engine::Emitter {
                    sender: send,
                    ctx: Some(ctx),
                };
                runtime.block_on(crate::engine::serve(requests, emit));
                runtime.shutdown_timeout(std::time::Duration::from_secs(3));
            })
            .map_err(|_| crate::tr!("Rust 전송 엔진 시작 실패"))?;
        Ok(Self {
            events,
            input,
            thread: Some(thread),
        })
    }
    pub fn send(&mut self, value: Value) -> Result<(), String> {
        self.input
            .send(value)
            .map_err(|_| crate::tr!("Rust 전송 엔진이 종료되었습니다.").into())
    }
}
impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.input.send(json!({"action":"shutdown"}));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
