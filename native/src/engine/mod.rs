//! AirWind's in-process Rust engine. No Python process or runtime.
pub mod audio;
pub mod components;
pub mod control;
pub mod crypto;
pub mod diagnostic;
pub mod discovery;
pub mod display;
pub mod driver;
pub mod latency;
pub mod metrics;
pub mod pairing;
pub mod session;
pub mod transport;
pub mod vault;
pub mod video;
use control::Controls;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::Sender,
};
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{Duration, timeout},
};
#[derive(Clone)]
pub struct Emitter {
    pub sender: Sender<Value>,
    pub ctx: Option<eframe::egui::Context>,
}
impl Emitter {
    pub fn send(&self, value: Value) {
        let _ = self.sender.send(value);
        if let Some(ctx) = &self.ctx {
            ctx.request_repaint()
        }
    }
    pub fn event(&self, event: &str, data: Value) {
        self.send(json!({"event":event,"data":data}))
    }
}
struct Job {
    stop: Arc<AtomicBool>,
    task: JoinHandle<()>,
}
impl Job {
    async fn stop(self, emit: &Emitter) {
        self.stop.store(true, Ordering::Release);
        let mut task = self.task;
        if timeout(Duration::from_secs(12), &mut task).await.is_err() {
            task.abort();
            let _ = task.await;
            emit.event("stopped", Value::Null);
        }
    }
}
type ComponentTask = JoinHandle<Result<(), String>>;
fn prepare_components(emit: &Emitter) -> ComponentTask {
    let emit = emit.clone();
    tokio::spawn(async move { components::prepare(&emit).await })
}
pub async fn serve(requests: mpsc::UnboundedReceiver<Value>, emit: Emitter) {
    let component = prepare_components(&emit);
    serve_inner(
        requests,
        emit,
        vault::Vault::load(),
        component,
        display::recover,
    )
    .await;
}
async fn serve_inner(
    mut requests: mpsc::UnboundedReceiver<Value>,
    emit: Emitter,
    mut vault: Result<vault::Vault, String>,
    component: ComponentTask,
    recover: fn() -> Result<bool, String>,
) {
    let mut component = Some(component);
    let mut components_ready = false;
    if let Err(error) = vault
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|v| v.ensure_readable())
    {
        emit.event("error", json!(error));
    }
    let controls = Arc::new(Controls::default());
    let mut devices: Vec<discovery::Device> = Vec::new();
    let mut pairing: Option<(String, pairing::Pairing)> = None;
    let mut job: Option<Job> = None;
    let mut health: Option<JoinHandle<()>> = None;
    emit.event("ready", json!({"monitors":display::list()}));
    loop {
        let request = tokio::select! {
            result = async { component.as_mut().unwrap().await }, if component.is_some() => {
                component.take();
                match result.unwrap_or_else(|_| Err(crate::tr!("영상 구성요소 준비 작업이 중단되었습니다.").into())) {
                    Ok(()) => { components_ready = true; emit.event("components_ready", Value::Null); }
                    Err(error) => emit.event("components_failed", json!(error)),
                }
                continue;
            }
            request = requests.recv() => match request { Some(r) => r, None => break },
        };
        let action = request["action"].as_str().unwrap_or("");
        if action == "shutdown" {
            break;
        }
        if job.as_ref().is_some_and(|j| j.task.is_finished()) {
            job.take();
        }
        let result = async {
            match action {
                "prepare_components" => {
                    if component.is_none() && !components_ready {
                        component = Some(prepare_components(&emit));
                    }
                    Ok(Value::Null)
                }
                "cancel_components" => {
                    if let Some(task) = component.take() {
                        task.abort();
                        let _ = task.await;
                        emit.event("components_failed", json!(crate::tr!("다운로드를 취소했습니다. 복원 기능을 사용하거나 다시 다운로드할 수 있습니다.")));
                    }
                    Ok(Value::Null)
                }
                "scan" | "add_device" => {
                    if job.is_some() || pairing.is_some() {
                        return Err(
                            crate::tr!("전송 또는 인증을 종료한 뒤 다시 검색하세요.").into()
                        );
                    }
                    let append = action == "add_device";
                    let host = request["host"].as_str().unwrap_or("");
                    let found = discovery::scan(if append { Some(host) } else { None }).await?;
                    if append && found.is_empty() {
                        return Err(crate::tr!(
                            "입력한 IP 주소에서 AirPlay 장치를 찾지 못했습니다."
                        )
                        .into());
                    }
                    if append {
                        for device in found {
                            if let Some(i) = devices.iter().position(|d| d.id == device.id) {
                                devices[i] = device
                            } else {
                                devices.push(device)
                            }
                        }
                    } else {
                        devices = found
                    }
                    Ok(json!(
                        devices
                            .iter()
                            .map(|d| (&d.name, &d.address, vault.as_ref().is_ok_and(|v| v.values.contains_key(&d.id))))
                            .collect::<Vec<_>>()
                    ))
                }
                "monitors" => Ok(json!(display::list())),
                "select" => {
                    let device = devices
                        .get(request["index"].as_u64().unwrap_or(0) as usize)
                        .ok_or(crate::tr!("장치를 선택하세요."))?
                        .clone();
                    if let Some(task) = health.take() {
                        task.abort()
                    }
                    let emitter = emit.clone();
                    let health_controls = controls.clone();
                    *controls.metrics.network.lock().unwrap() = metrics::Network::default();
                    health = Some(tokio::spawn(async move {
                        loop {
                            let start = tokio::time::Instant::now();
                            let elapsed = timeout(
                                Duration::from_secs(2),
                                tokio::net::TcpStream::connect((&*device.address, device.port)),
                            )
                            .await
                            .ok()
                            .and_then(Result::ok)
                            .map(|_| start.elapsed().as_secs_f64() * 1000.);
                            health_controls
                                .metrics
                                .network
                                .lock()
                                .unwrap()
                                .record(elapsed);
                            emitter.event("network_health", json!({"response_ms":elapsed}));
                            tokio::time::sleep(Duration::from_secs(5)).await;
                        }
                    }));
                    Ok(Value::Null)
                }
                "pair" => {
                    vault.as_ref().map_err(Clone::clone)?.ensure_readable()?;
                    if job.is_some() {
                        return Err(crate::tr!("전송 중에는 인증할 수 없습니다.").into());
                    }
                    pairing.take();
                    let d = devices
                        .get(request["index"].as_u64().unwrap_or(0) as usize)
                        .ok_or(crate::tr!("장치를 선택하세요."))?;
                    pairing = Some((
                        d.id.clone(),
                        pairing::Pairing::begin(&d.address, d.port).await?,
                    ));
                    Ok(json!(true))
                }
                "pin" => {
                    let (id, pair) = pairing
                        .take()
                        .ok_or(crate::tr!("PIN 인증을 먼저 시작하세요."))?;
                    let pin = request["pin"]
                        .as_str()
                        .ok_or(crate::tr!("PIN은 4자리 숫자입니다."))?;
                    let credentials = pair.finish(pin).await?;
                    vault.as_mut().map_err(|e| e.clone())?.put(id, credentials.encode())?;
                    Ok(Value::Null)
                }
                "cancel_pair" => {
                    pairing.take();
                    Ok(Value::Null)
                }
                "reset_connections" => {
                    if job.is_some() {
                        return Err(crate::tr!("전송 종료 후 연결을 초기화하세요.").into());
                    }
                    pairing.take();
                    if let Some(task) = health.take() {
                        task.abort()
                    }
                    if vault.is_err() { vault = vault::Vault::load(); }
                    vault.as_mut().map_err(|e| e.clone())?.clear()?;
                    devices.clear();
                    Ok(Value::Null)
                }
                "sync" => {
                    let value = request["milliseconds"]
                        .as_i64()
                        .filter(|v| (-1500..=1500).contains(v))
                        .ok_or(crate::tr!("최종 보정값은 −1500~1500ms 정수로 입력하세요."))?
                        as i32;
                    controls.sync.store(value, Ordering::Release);
                    if let Some(c) = controls.calibration.lock().unwrap().as_mut() {
                        if c.phase == "done" {
                            c.phase = "applied".into()
                        }
                    }
                    Ok(json!({"requested_ms":value}))
                }
                "overlay" => {
                    controls.overlay.store(
                        request["enabled"].as_bool().unwrap_or(false),
                        Ordering::Release,
                    );
                    Ok(Value::Null)
                }
                "tap" => controls
                    .calibration
                    .lock()
                    .unwrap()
                    .as_mut()
                    .ok_or(crate::tr!("보정 테스트가 준비되지 않았습니다."))?
                    .tap(),
                "recover" => {
                    if job.is_some() {
                        return Err(crate::tr!("전송을 먼저 중지하세요.").into());
                    }
                    Ok(json!(recover()?))
                }
                "install" => tokio::task::spawn_blocking(driver::request)
                    .await
                    .map_err(|_| crate::tr!("드라이버 설치 작업 실패"))?,
                "stop" => {
                    if let Some(j) = job.take() {
                        j.stop(&emit).await;
                    }
                    Ok(Value::Null)
                }
                "start" | "test" | "calibrate" => {
                    if !components_ready {
                        return Err(crate::tr!("영상 구성요소가 준비되지 않았습니다. 설정에서 다운로드를 완료하세요.").into());
                    }
                    let vault = vault.as_ref().map_err(Clone::clone)?;
                    vault.ensure_readable()?;
                    if job.is_some() || pairing.is_some() {
                        return Err(
                            crate::tr!("진행 중인 전송 또는 인증을 먼저 종료하세요.").into()
                        );
                    }
                    let device = devices
                        .get(request["index"].as_u64().unwrap_or(0) as usize)
                        .ok_or(crate::tr!("장치를 선택하세요."))?
                        .clone();
                    let stored = vault
                        .values
                        .get(&device.id)
                        .ok_or(crate::tr!("먼저 PIN 인증을 완료하세요."))?;
                    let credentials = pairing::Credentials::parse(stored)?;
                    let height = request["height"].as_u64().unwrap_or(1080) as u32;
                    let fps = request["fps"].as_u64().unwrap_or(60) as u32;
                    if ![720, 1080].contains(&height) || ![15, 30, 60].contains(&fps) {
                        return Err(crate::tr!("지원하지 않는 해상도 또는 프레임률입니다.").into());
                    }
                    let options = session::Options {
                        monitor: request["monitor"].as_str().unwrap_or("").into(),
                        extend: request["extend"].as_bool().unwrap_or(true),
                        height,
                        fps,
                        audio: request["audio"].as_bool().unwrap_or(true),
                        responsive: request["responsive"].as_bool().unwrap_or(true),
                        hardware: request["hardware"].as_bool().unwrap_or(true),
                        test: action != "start",
                        calibration: action == "calibrate",
                    };
                    let stop = Arc::new(AtomicBool::new(false));
                    let flag = stop.clone();
                    let controls = controls.clone();
                    let emit = emit.clone();
                    let task = tokio::spawn(async move {
                        let result = session::run(
                            device,
                            credentials,
                            options,
                            controls,
                            flag,
                            emit.clone(),
                        )
                        .await;
                        if let Err(error) = result {
                            emit.event("error", json!(error))
                        }
                        emit.event("stopped", Value::Null);
                    });
                    job = Some(Job { stop, task });
                    Ok(Value::Null)
                }
                _ => Err(crate::tr!("지원하지 않는 요청입니다.").into()),
            }
        }
        .await;
        match result {
            Ok(data) => emit.send(json!({"id":request["id"],"action":action,"data":data})),
            Err(error) => emit.send(json!({"id":request["id"],"action":action,"error":error})),
        }
    }
    if let Some(task) = component {
        task.abort();
        let _ = task.await;
    }
    if let Some(j) = job {
        j.stop(&emit).await
    }
    if let Some(task) = health {
        task.abort()
    }
    drop(pairing);
    emit.event("closed", Value::Null);
}

#[cfg(test)]
mod readiness_tests {
    use super::*;

    async fn receive(
        rx: &std::sync::mpsc::Receiver<Value>,
        predicate: impl Fn(&Value) -> bool,
    ) -> Value {
        timeout(Duration::from_secs(3), async {
            loop {
                while let Ok(value) = rx.try_recv() {
                    if predicate(&value) {
                        return value;
                    }
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("engine stopped responding")
    }

    #[tokio::test]
    async fn download_failure_and_cancellation_leave_recovery_available() {
        for fail in [true, false] {
            let (tx, requests) = mpsc::unbounded_channel();
            let (sender, events) = std::sync::mpsc::channel();
            let component = tokio::spawn(async move {
                if fail {
                    Err("simulated offline".into())
                } else {
                    std::future::pending::<Result<(), String>>().await
                }
            });
            let abort = component.abort_handle();
            let engine = tokio::spawn(serve_inner(
                requests,
                Emitter { sender, ctx: None },
                Err("no user storage".into()),
                component,
                || Ok(true),
            ));
            receive(&events, |v| v["event"] == "ready").await;
            if fail {
                receive(&events, |v| v["event"] == "components_failed").await;
            }
            tx.send(json!({"id":1,"action":"recover"})).unwrap();
            assert_eq!(receive(&events, |v| v["id"] == 1).await["data"], true);
            tx.send(json!({"id":2,"action":"start"})).unwrap();
            assert!(receive(&events, |v| v["id"] == 2).await["error"].is_string());
            tx.send(json!({"id":3,"action":"cancel_components"}))
                .unwrap();
            receive(&events, |v| v["id"] == 3).await;
            tx.send(json!({"id":4,"action":"recover"})).unwrap();
            assert_eq!(receive(&events, |v| v["id"] == 4).await["data"], true);
            tx.send(json!({"action":"shutdown"})).unwrap();
            timeout(Duration::from_secs(2), engine)
                .await
                .unwrap()
                .unwrap();
            assert!(abort.is_finished());
        }
    }

    #[tokio::test]
    async fn corrupt_vault_can_be_explicitly_reset_without_components() {
        let directory =
            std::env::temp_dir().join(format!("airwind-vault-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("credentials.bin");
        std::fs::write(&path, b"damaged encrypted file").unwrap();
        let mut vault = vault::Vault::open(path.clone());
        assert!(vault.put("device".into(), "credentials".into()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"damaged encrypted file");
        let (tx, requests) = mpsc::unbounded_channel();
        let (sender, events) = std::sync::mpsc::channel();
        let component = tokio::spawn(std::future::pending());
        let engine = tokio::spawn(serve_inner(
            requests,
            Emitter { sender, ctx: None },
            Ok(vault),
            component,
            || Ok(false),
        ));
        receive(&events, |v| v["event"] == "ready").await;
        tx.send(json!({"id":1,"action":"pair","index":0})).unwrap();
        assert!(receive(&events, |v| v["id"] == 1).await["error"].is_string());
        tx.send(json!({"id":2,"action":"reset_connections"}))
            .unwrap();
        assert!(receive(&events, |v| v["id"] == 2).await["error"].is_null());
        tx.send(json!({"action":"shutdown"})).unwrap();
        engine.await.unwrap();
        let restored = vault::Vault::open(path);
        assert!(restored.load_error.is_none());
        assert!(restored.values.is_empty());
        let backup = std::fs::read_dir(&directory)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.to_string_lossy().contains(".corrupt-"))
            .unwrap();
        assert_eq!(std::fs::read(backup).unwrap(), b"damaged encrypted file");
        // Only the unique temporary directory created above is removed.
        std::fs::remove_dir_all(directory).unwrap();
    }
}
