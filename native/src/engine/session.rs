//! Authenticated AirPlay 2 screen and PCM sender.
use super::{
    Emitter, audio,
    control::{Calibration, Controls, delays},
    crypto,
    discovery::Device,
    display::{self, Lease},
    latency::{Profile, sample_time},
    pairing::{self, Credentials},
    transport::Transport,
    video,
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::{
    io::AsyncWriteExt,
    net::{TcpStream, UdpSocket},
    sync::Mutex,
    task::JoinHandle,
    time::{Duration, Instant, sleep, timeout},
};
pub fn plist(value: Value) -> plist::Value {
    match value {
        Value::Object(map) => {
            plist::Value::Dictionary(map.into_iter().map(|(k, v)| (k, plist(v))).collect())
        }
        Value::Array(a) => plist::Value::Array(a.into_iter().map(plist).collect()),
        Value::Bool(b) => plist::Value::Boolean(b),
        Value::String(s) => plist::Value::String(s),
        Value::Number(n) => {
            if let Some(v) = n.as_u64() {
                plist::Value::Integer(v.into())
            } else if let Some(v) = n.as_i64() {
                plist::Value::Integer(v.into())
            } else {
                plist::Value::Real(n.as_f64().unwrap_or(0.))
            }
        }
        _ => plist::Value::String(String::new()),
    }
}
fn integer(value: &plist::Value, key: &str) -> Result<u64, String> {
    value
        .as_dictionary()
        .and_then(|d| d.get(key))
        .and_then(plist::Value::as_unsigned_integer)
        .ok_or_else(|| crate::tr!("TV 응답 필수 항목 누락: {key}", key = key))
}
fn streams(value: &plist::Value) -> Result<&Vec<plist::Value>, String> {
    value
        .as_dictionary()
        .and_then(|d| d.get("streams"))
        .and_then(plist::Value::as_array)
        .ok_or_else(|| crate::tr!("TV 스트림 응답 누락").into())
}
fn port(value: &plist::Value, key: &str) -> Result<u16, String> {
    let n = integer(value, key)?;
    if n == 0 || n > 65535 {
        return Err(crate::tr!("TV 스트림 포트 오류").into());
    }
    Ok(n as u16)
}
fn ntp() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    ((now.as_secs() + 2208988800) << 32)
        | ((now.subsec_nanos() as u64) * (1u64 << 32) / 1_000_000_000)
}
struct Tasks(Vec<JoinHandle<()>>);
impl Drop for Tasks {
    fn drop(&mut self) {
        for t in &self.0 {
            t.abort()
        }
    }
}
pub struct Options {
    pub monitor: String,
    pub extend: bool,
    pub height: u32,
    pub fps: u32,
    pub audio: bool,
    pub responsive: bool,
    pub hardware: bool,
    pub test: bool,
    pub calibration: bool,
}
async fn due(source: Instant, controls: &Controls, video: bool, stop: &AtomicBool) -> bool {
    loop {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        let (v, a) = delays(controls);
        let target = source + Duration::from_secs_f64(if video { v } else { a });
        let now = Instant::now();
        if now >= target {
            return true;
        }
        sleep((target - now).min(Duration::from_millis(10))).await;
    }
}
pub(crate) fn connection_error(message: &str) -> bool {
    use crate::i18n::Language::{English, Korean};
    [Korean, English].into_iter().any(|lang| {
        let pattern = crate::tr!(in lang, "TV {method} 응답 시간이 초과되었습니다.");
        pattern
            .split_once("{method}")
            .is_some_and(|(prefix, suffix)| {
                message.starts_with(prefix) && message.ends_with(suffix)
            })
            || [
                crate::tr!(in lang, "TV 연결 시간이 초과되었습니다."),
                crate::tr!(in lang, "TV에 연결할 수 없습니다."),
                crate::tr!(in lang, "TV 송신 시간이 초과되었습니다."),
                crate::tr!(in lang, "TV 연결이 끊겼습니다."),
                crate::tr!(in lang, "TV 응답을 읽지 못했습니다."),
                crate::tr!(in lang, "TV 영상 연결 시간 초과"),
                crate::tr!(in lang, "TV 영상 연결 실패"),
                crate::tr!(in lang, "오디오 송신 연결 실패"),
                crate::tr!(in lang, "TV 코덱 정보 송신 시간 초과"),
                crate::tr!(in lang, "TV 코덱 정보 송신 실패"),
            ]
            .contains(&message)
    })
}
const MAX_RETRIES: usize = 3;
fn retryable(attempt: usize, error: &str) -> bool {
    attempt < MAX_RETRIES && connection_error(error)
}

// Only fixed stage labels and timings are persisted. Never write peer data or raw errors.
struct Trace(Option<std::fs::File>, Instant);
impl Trace {
    fn new() -> Self {
        Self(
            super::vault::data_path("connection-last.log")
                .ok()
                .and_then(|p| std::fs::File::create(p).ok()),
            Instant::now(),
        )
    }
    fn mark(&mut self, label: &'static str) {
        use std::io::Write;
        if let Some(file) = &mut self.0 {
            let _ = writeln!(file, "{}ms {}", self.1.elapsed().as_millis(), label);
        }
    }
}
async fn teardown(conn: &mut Transport, trace: &mut Trace) {
    trace.mark("teardown");
    trace.mark(
        match timeout(Duration::from_secs(4), conn.plist("TEARDOWN", None)).await {
            Ok(Ok(_)) => "teardown_ok",
            Ok(Err(_)) => "teardown_error",
            Err(_) => "teardown_timeout",
        },
    );
}
async fn cancelled(stop: &AtomicBool) {
    while !stop.load(Ordering::Acquire) {
        sleep(Duration::from_millis(50)).await;
    }
}
pub async fn run(
    device: Device,
    credentials: Credentials,
    options: Options,
    controls: Arc<Controls>,
    stop: Arc<AtomicBool>,
    emit: Emitter,
) -> Result<(), String> {
    let profile = Profile::new(options.responsive);
    let mut lease = None;
    let monitor = if options.test {
        None
    } else if options.extend {
        emit.event("state", json!(crate::tr!("확장 모니터 준비 중…")));
        let (l, m) = Lease::prepare(&options.monitor, options.height * 16 / 9, options.height)?;
        lease = Some(l);
        Some(m)
    } else {
        let m = display::find(&options.monitor)?;
        if !m.active {
            return Err(crate::tr!("선택한 모니터가 비활성 상태입니다.").into());
        }
        Some(m)
    };
    let mut trace = Trace::new();
    let mut device = device;
    let mut attempt = 0;
    let (conn, shared, mut tasks, audio_setup, stream_id, mut socket) = loop {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        let lang = crate::i18n::language();
        if attempt > 0 {
            trace.mark("retry");
            emit.event(
                "state",
                json!(format!(
                    "{} {attempt}/{MAX_RETRIES}",
                    lang.select("Apple TV 연결 재시도", "Retrying Apple TV connection")
                )),
            );
            tokio::select! {
                _ = cancelled(&stop) => return Ok(()),
                _ = sleep(Duration::from_secs(attempt as u64)) => {}
            }
        }
        trace.mark("discover");
        emit.event(
            "state",
            json!(lang.select("Apple TV 주소 확인 중…", "Checking Apple TV address…")),
        );
        let mut control = None;
        let timing_seen = Arc::new(AtomicBool::new(false));
        let setup = async {
            if let Some(found) = super::discovery::refresh(&device).await {
                trace.mark(
                    if found.address != device.address || found.port != device.port {
                        "endpoint_changed"
                    } else {
                        "endpoint_confirmed"
                    },
                );
                device = found;
            } else {
                trace.mark("cached_endpoint");
            }
            emit.event("state", json!(crate::tr!("Apple TV 연결 및 인증 중…")));
            trace.mark("connect");
            let mut transport = Transport::connect(&device.address, device.port).await?;
            trace.mark("verify");
            let shared = pairing::verify(&mut transport, &credentials).await?;
            let conn = control.insert(transport);
            let local = conn.stream.local_addr().map_err(|e| e.to_string())?.ip();
            let timing_seen = timing_seen.clone();
            let timing = UdpSocket::bind((local, 0))
                .await
                .map_err(|_| crate::tr!("NTP 소켓 생성 실패"))?;
            let timing_port = timing.local_addr().map_err(|e| e.to_string())?.port();
            let mut tasks = Tasks(Vec::new());
            tasks.0.push(tokio::spawn(async move {
                let mut buf = [0; 512];
                while let Ok((n, address)) = timing.recv_from(&mut buf).await {
                    if n != 32 {
                        continue;
                    }
                    let now = ntp();
                    let mut reply = vec![buf[0], 0xd3, 0, 7, 0, 0, 0, 0];
                    reply.extend(&buf[24..32]);
                    reply.extend(now.to_be_bytes());
                    reply.extend(now.to_be_bytes());
                    if timing.send_to(&reply, address).await.is_ok() {
                        timing_seen.store(true, Ordering::Relaxed);
                    }
                }
            }));
            // Socket port is saved before ownership is moved to its timing task.

            let sender_id = format!(
                "02:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                crypto::random::<5>()[0],
                crypto::random::<5>()[1],
                crypto::random::<5>()[2],
                crypto::random::<5>()[3],
                crypto::random::<5>()[4]
            );
            let base = plist(
                json!({"deviceID":sender_id,"sessionUUID":uuid::Uuid::new_v4().to_string().to_uppercase(),"sessionCorrelationUUID":uuid::Uuid::new_v4().to_string().to_uppercase(),"timingPort":timing_port,"timingProtocol":"NTP","isMultiSelectAirPlay":true,"groupContainsGroupLeader":false,"macAddress":sender_id,"model":"iPhone14,3","name":"AirWind","osBuildVersion":"20F66","osName":"iPhone OS","osVersion":"16.5","senderSupportsRelay":false,"sourceVersion":"690.7.1","statsCollectionEnabled":false}),
            );
            trace.mark("setup");
            let setup = conn.plist("SETUP", Some(&base)).await?;
            trace.mark("event_channel");
            let event_port = port(&setup, "eventPort")?;
            let mut events = Transport::connect(&device.address, event_port).await?;
            events.enable(
                crypto::hkdf(&shared, "Events-Salt", "Events-Read-Encryption-Key"),
                crypto::hkdf(&shared, "Events-Salt", "Events-Write-Encryption-Key"),
            );
            tasks.0.push(tokio::spawn(async move {
        while let Ok(request) = events.read_message().await {
            let protocol = request
                .first
                .split_whitespace()
                .last()
                .unwrap_or("HTTP/1.1");
            let cseq = request
                .headers
                .get("cseq")
                .cloned()
                .unwrap_or_else(|| "0".into());
            let response = format!(
                "{protocol} 200 OK\r\nContent-Length: 0\r\nAudio-Latency: 0\r\nCSeq: {cseq}\r\n\r\n"
            );
            if events.write(response.as_bytes()).await.is_err() {
                break;
            }
        }
    }));
            let mut audio_setup = None;
            if options.audio {
                trace.mark("audio_setup");
                let control = UdpSocket::bind((local, 0))
                    .await
                    .map_err(|_| crate::tr!("오디오 제어 소켓 생성 실패"))?;
                let key = audio_key(&shared);
                let mut descriptor = plist(
                    json!({"audioFormat":0x800,"audioMode":"default","controlPort":control.local_addr().map_err(|e|e.to_string())?.port(),"ct":1,"isMedia":true,"latencyMax":88200,"latencyMin":profile.audio_lead_samples,"spf":352,"sr":44100,"type":96,"supportsDynamicStreamID":false,"streamConnectionID":conn.session}),
                );
                descriptor
                    .as_dictionary_mut()
                    .unwrap()
                    .insert("shk".into(), plist::Value::Data(key.to_vec()));
                let response = conn
                    .plist(
                        "SETUP",
                        Some(&plist::Value::Dictionary(
                            [(
                                String::from("streams"),
                                plist::Value::Array(vec![descriptor]),
                            )]
                            .into_iter()
                            .collect(),
                        )),
                    )
                    .await?;
                let stream = streams(&response)?
                    .first()
                    .ok_or(crate::tr!("오디오 스트림 응답 누락"))?;
                let data_port = port(stream, "dataPort")?;
                let control_port = port(stream, "controlPort")?;
                let data = UdpSocket::bind((local, 0))
                    .await
                    .map_err(|_| crate::tr!("오디오 송신 소켓 생성 실패"))?;
                data.connect((&*device.address, data_port))
                    .await
                    .map_err(|_| crate::tr!("오디오 송신 연결 실패"))?;
                audio_setup = Some((control, data, key, control_port));
            }
            trace.mark("record");
            conn.plist("RECORD", None).await?;
            let stream_id = u64::from_le_bytes(crypto::random::<8>()) & ((1u64 << 52) - 1);
            let out = crypto::hkdf(&shared, "Control-Salt", "Control-Write-Encryption-Key");
            let input = crypto::hkdf(&shared, "Control-Salt", "Control-Read-Encryption-Key");
            let mut descriptor = plist(
                json!({"type":110,"streamConnectionID":stream_id,"latencyMs":75,"timestampInfo":[{"name":"SubSu"},{"name":"BePxT"},{"name":"AfPxT"},{"name":"BefEn"},{"name":"EmEnc"}]}),
            );
            let dict = descriptor.as_dictionary_mut().unwrap();
            dict.insert("shk".into(), plist::Value::Data(out[..16].to_vec()));
            dict.insert("shiv".into(), plist::Value::Data(input[..16].to_vec()));
            trace.mark("video_setup");
            let setup = conn
                .plist(
                    "SETUP",
                    Some(&plist::Value::Dictionary(
                        [(
                            String::from("streams"),
                            plist::Value::Array(vec![descriptor]),
                        )]
                        .into_iter()
                        .collect(),
                    )),
                )
                .await?;
            let stream = streams(&setup)?
                .iter()
                .find(|s| integer(s, "type") == Ok(110))
                .ok_or(crate::tr!("TV 영상 스트림 응답 누락"))?;
            let video_port = port(stream, "dataPort")?;
            trace.mark("video_connect");
            let socket = timeout(
                Duration::from_secs(5),
                TcpStream::connect((&*device.address, video_port)),
            )
            .await
            .map_err(|_| crate::tr!("TV 영상 연결 시간 초과"))?
            .map_err(|_| crate::tr!("TV 영상 연결 실패"))?;
            socket.set_nodelay(true).map_err(|e| e.to_string())?;
            Ok::<_, String>((shared, tasks, audio_setup, stream_id, socket))
        };
        let outcome = tokio::select! {
            biased;
            _ = cancelled(&stop) => None,
            result = setup => Some(result),
        };
        trace.mark(if timing_seen.load(Ordering::Relaxed) {
            "timing_reply_sent"
        } else {
            "no_timing_reply"
        });
        match outcome {
            Some(Ok((shared, tasks, audio_setup, stream_id, socket))) => {
                break (
                    control.take().expect("verified transport"),
                    shared,
                    tasks,
                    audio_setup,
                    stream_id,
                    socket,
                );
            }
            failure => {
                if let Some(mut conn) = control {
                    teardown(&mut conn, &mut trace).await;
                }
                let Some(Err(error)) = failure else {
                    trace.mark("cancelled");
                    return Ok(());
                };
                if stop.load(Ordering::Acquire) {
                    return Ok(());
                }
                if !retryable(attempt, &error) {
                    trace.mark("failed");
                    return Err(error);
                }
                attempt += 1;
            }
        }
    };
    trace.mark("encoder");
    let height = if options.calibration {
        720
    } else {
        options.height
    };
    let fps = if options.calibration { 30 } else { options.fps };
    let (mut capture, mut first) = match video::Capture::start(
        monitor.as_ref(),
        height,
        fps,
        options.calibration,
        options.hardware,
    )
    .await
    {
        Ok(result) => result,
        Err(error) => {
            let mut conn = conn;
            teardown(&mut conn, &mut trace).await;
            return Err(error);
        }
    };
    if let Some(reason) = &capture.fallback {
        emit.event(
            "state",
            json!(crate::tr!(
                "GPU 인코더 준비 실패 · CPU 인코더 사용: {reason}",
                reason = reason
            )),
        );
    }
    emit.event(
        "state",
        json!(crate::tr!(
            "{} · {} · 소리 버퍼 요청 {}ms",
            if profile.responsive {
                crate::tr!("빠른 화면 응답")
            } else {
                crate::tr!("여유 버퍼")
            },
            capture.encoder,
            profile.audio_lead_samples * 1000 / 44100
        )),
    );
    // Give WASAPI a small shared startup buffer before either stream is paced.
    let startup_buffer = profile.startup;
    let capture_origin = Instant::now();
    let epoch = capture_origin + startup_buffer;
    let lead = profile.video_lead(options.audio);
    let audio_source = (options.audio && !options.test)
        .then(|| audio::SystemPcm::start(capture_origin.into_std()));
    let anchor = if let Some((clock, when)) = conn.clock_anchor {
        clock.wrapping_add((epoch.duration_since(when).as_secs_f64() * 4294967296.) as u64)
    } else {
        ntp().wrapping_add((startup_buffer.as_secs_f64() * 4294967296.) as u64)
    };
    if options.calibration {
        *controls.calibration.lock().unwrap() =
            Some(Calibration::new(controls.sync.load(Ordering::Acquire)));
        emit.event("calibration", json!({"phase":"visual","count":0}));
    }
    let (conn_session, clock_anchor) = (conn.session, anchor);
    let conn = Arc::new(Mutex::new(conn));
    let feedback = conn.clone();
    tasks.0.push(tokio::spawn(async move {
        loop {
            sleep(Duration::from_secs(2)).await;
            let mut c = feedback.lock().await;
            let _ = c
                .exchange("POST", "/feedback", &[], "application/octet-stream", false)
                .await;
        }
    }));
    controls.metrics.reset_stream();
    let overlay_path = capture.overlay_path.clone();
    let overlay_controls = controls.clone();
    let overlay_stop = stop.clone();
    let overlay_audio = options.audio;
    tasks.0.push(tokio::spawn(async move {
        let mut sampler = super::metrics::Sampler::default();
        let mut previous = None;
        while !overlay_stop.load(Ordering::Acquire) {
            let text = if let Some(c) = overlay_controls.calibration.lock().unwrap().as_ref() {
                let count = if c.phase == "visual" {
                    c.visual.len()
                } else {
                    c.audio.len()
                };
                match c.phase.as_str() {
                    "visual" => crate::tr!(
                        "1단계 · 공이 바닥에 닿을 때 클릭 · {count}/5",
                        count = count
                    ),
                    "audio" => {
                        crate::tr!("2단계 · 삐 소리가 들릴 때 클릭 · {count}/5", count = count)
                    }
                    "audio_ready" => crate::tr!("PC에서 소리 측정 시작을 누르세요").into(),
                    _ => crate::tr!("측정 완료 · PC에서 계산값 적용을 누르세요").into(),
                }
            } else if overlay_controls.overlay.load(Ordering::Acquire) {
                sampler.text(
                    crate::i18n::language(),
                    &overlay_controls.metrics,
                    epoch.elapsed().as_secs_f64(),
                    height,
                    fps,
                    overlay_controls.sync.load(Ordering::Acquire),
                    overlay_audio,
                )
            } else {
                String::new()
            };
            if previous.as_ref() != Some(&text)
                && video::write_overlay(&overlay_path, &text).is_ok()
            {
                previous = Some(text);
            }
            sleep(Duration::from_millis(500)).await;
        }
    }));
    let (audio_error_tx, mut audio_error_rx) = tokio::sync::mpsc::channel::<String>(1);
    if let Some((control, data, key, remote_control)) = audio_setup {
        let audio_controls = controls.clone();
        let audio_stop = stop.clone();
        let address = device.address.clone();
        let calibration = options.calibration;
        tasks.0.push(tokio::spawn(async move {
            let result = send_audio(
                control,
                data,
                key,
                remote_control,
                address,
                conn_session,
                clock_anchor,
                epoch,
                audio_controls,
                audio_stop,
                audio_source,
                calibration,
                profile,
            )
            .await;
            if let Err(e) = result {
                let _ = audio_error_tx.send(e).await;
            }
        }));
    }
    emit.event(
        "state",
        json!(crate::tr!("Rust 엔진으로 영상·소리 전송 중")),
    );
    let video_key = crypto::hkdf(
        &shared,
        &format!("DataStream-Salt{stream_id}"),
        "DataStream-Output-Encryption-Key",
    );
    trace.mark("streaming");
    let result = async {
        let mut counter = 0u64;
        let mut expected = first.index;
        let mut recovery = video::Recovery::default();
        let mut config = Vec::new();
        let mut last_sync = i32::MIN;
        let mut last_check = Instant::now();
        let mut last_sent = Instant::now();
        loop {
            if stop.load(Ordering::Acquire) { break; }
            if let Ok(error) = audio_error_rx.try_recv() { return Err(error); }
            let source = epoch + Duration::from_secs_f64(first.index as f64 / fps as f64);
            if !due(source, &controls, true, &stop).await { break; }
            let sync = controls.sync.load(Ordering::Acquire);
            let delay = delays(&controls).0;
            let late = Instant::now().saturating_duration_since(source + Duration::from_secs_f64(delay));
            let gap = first.index.saturating_sub(expected);
            controls.metrics.video_dropped.fetch_add(gap, Ordering::Relaxed);
            expected = first.index + 1;
            let send = recovery.accept(first.keyframe(), gap > 0, late > profile.max_lateness);
            controls.metrics.video_late_us.store(late.as_micros() as u64, Ordering::Relaxed);
            controls.metrics.video_max_late_us.fetch_max(late.as_micros() as u64, Ordering::Relaxed);
            if send {
                if let Some(m) = &monitor {
                    if last_check.elapsed() > Duration::from_millis(250) {
                        if display::find(&m.device)? != *m { return Err(crate::tr!("공유 중 모니터 구성이 변경되었습니다. 다시 시작하세요.").into()); }
                        last_check = Instant::now();
                    }
                }
                let timestamp = anchor.wrapping_add(((first.index as f64 / fps as f64 + lead + delay) * 4294967296.) as u64);
                if config != first.config {
                    timeout(Duration::from_millis(500), socket.write_all(&video::codec_packet(&first.config, timestamp, height * 16 / 9, height)))
                        .await.map_err(|_| crate::tr!("TV 코덱 정보 송신 시간 초과"))?.map_err(|_| crate::tr!("TV 코덱 정보 송신 실패"))?;
                    config.clone_from(&first.config);
                }
                // Counter counts encrypted packets, independently of skipped source frames.
                let packet = video::frame_packet(&first, timestamp, &video_key, counter)?;
                let write_started = Instant::now();
                timeout(Duration::from_millis(500), socket.write_all(&packet)).await
                    .map_err(|_| crate::tr!("TV 영상 송신이 지연되었습니다."))?.map_err(|_| crate::tr!("TV 영상 연결이 끊겼습니다."))?;
                controls.metrics.frames.fetch_add(1, Ordering::Relaxed);
                controls.metrics.video_bytes.fetch_add(packet.len() as u64, Ordering::Relaxed);
                controls.metrics.write_us.store(write_started.elapsed().as_micros() as u64, Ordering::Relaxed);
                controls.metrics.video_queue_us.store(first.encoded_at.elapsed().as_micros() as u64, Ordering::Relaxed);
                if sync != last_sync { emit.event("sync_applied", json!({"requested_ms":sync})); last_sync = sync; }
                counter += 1;
                last_sent = Instant::now();
            } else {
                controls.metrics.video_dropped.fetch_add(1, Ordering::Relaxed);
                if last_sent.elapsed() > Duration::from_secs(3) {
                    return Err(crate::tr!("실시간 영상 속도를 유지하지 못했습니다. 해상도나 FPS를 낮추거나 빠른 화면 응답을 끄고 다시 시작하세요.").into());
                }
            }
            if options.test && !options.calibration && expected >= 15 * fps as u64 { break; }
            first = loop {
                tokio::select! {
                    value = capture.frames.recv() => break value.ok_or(crate::tr!("영상 인코더가 종료되었습니다."))??,
                    _ = sleep(Duration::from_millis(50)) => {
                        if stop.load(Ordering::Acquire) { return Ok(()); }
                        if let Ok(error) = audio_error_rx.try_recv() { return Err(error); }
                    }
                }
            };
        }
        Ok::<(), String>(())
    }.await;
    drop(capture);
    drop(tasks);
    drop(socket);
    trace.mark(if result.is_ok() {
        "stopped"
    } else {
        "stream_error"
    });
    teardown(&mut *conn.lock().await, &mut trace).await;
    if let Some(mut lease) = lease {
        lease.restore()?
    }
    *controls.calibration.lock().unwrap() = None;
    result
}
fn audio_clock(anchor: u64, offset: u64, delay: f64) -> u64 {
    // RTP sample position, rather than scheduler wake-up time, defines the clock.
    anchor.wrapping_add(((offset as f64 / 44100. + delay) * 4294967296.) as u64)
}
fn audio_key(shared: &[u8]) -> [u8; 32] {
    // The receiver gets this independent key in the encrypted SETUP's `shk`.
    // Events and audio both start their nonce counter at zero: never reuse an event key.
    crypto::hkdf(shared, "AirWind-Audio-Salt", "AirWind-Audio-Encryption-Key")
}
#[cfg(test)]
mod connection_tests {
    use super::*;
    #[test]
    fn retry_only_transient_setup_errors_with_a_bound() {
        for n in 0..3 {
            assert!(retryable(n, "TV SETUP 응답 시간이 초과되었습니다."));
        }
        assert!(!retryable(3, "TV POST response timed out."));
        assert!(!retryable(0, "PIN 인증 실패"));
        assert!(!retryable(0, "TV 응답 필수 항목 누락: eventPort"));
    }
    #[tokio::test]
    async fn cancellation_interrupts_backoff() {
        let stop = AtomicBool::new(false);
        let cancel = async {
            sleep(Duration::from_millis(10)).await;
            stop.store(true, Ordering::Release);
        };
        let (_, result) = tokio::join!(cancel, timeout(Duration::from_secs(1), cancelled(&stop)));
        assert!(result.is_ok());
    }
}
#[cfg(test)]
mod audio_clock_tests {
    use super::*;
    #[test]
    fn audio_key_is_separate_from_control_and_events() {
        let shared = [7; 32];
        let key = audio_key(&shared);
        let nonce = crypto::counter_nonce(0);
        let cipher = crypto::encrypt(&key, &nonce, b"audio", b"rtp").unwrap();
        for (salt, info) in [
            ("Events-Salt", "Events-Write-Encryption-Key"),
            ("Events-Salt", "Events-Read-Encryption-Key"),
            ("Control-Salt", "Control-Write-Encryption-Key"),
            ("Control-Salt", "Control-Read-Encryption-Key"),
        ] {
            let other = crypto::hkdf(&shared, salt, info);
            assert_ne!(key, other);
            assert!(crypto::decrypt(&other, &nonce, &cipher, b"rtp").is_err());
        }
        assert_ne!(key, audio_key(&[8; 32]));
        assert_eq!(
            crypto::decrypt(&key, &nonce, &cipher, b"rtp").unwrap(),
            b"audio"
        );
    }
    #[test]
    fn sync_clock_tracks_sample_position_and_explicit_delay() {
        let anchor = 123456789;
        assert_eq!(audio_clock(anchor, 44100, 0.), anchor + (1u64 << 32));
        assert_eq!(audio_clock(anchor, 0, 0.5), anchor + (1u64 << 31));
        assert_eq!(audio_clock(u64::MAX, 44100, 0.), (1u64 << 32) - 1);
        assert!(audio_clock(0, (1u64 << 32) + 352, 0.) > audio_clock(0, (1u64 << 32) - 352, 0.));
    }
    #[tokio::test]
    async fn empty_capture_keeps_realtime_packet_clock() {
        let sink = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = sink.local_addr().unwrap().port();
        let drain = tokio::spawn(async move {
            let mut bytes = [0; 2048];
            loop {
                sink.recv_from(&mut bytes).await.unwrap();
            }
        });
        let control = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let data = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        data.connect(("127.0.0.1", port)).await.unwrap();
        let controls = Arc::new(Controls::default());
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        tokio::spawn(async move {
            sleep(Duration::from_secs(1)).await;
            flag.store(true, Ordering::Release);
        });
        send_audio(
            control,
            data,
            [1; 32],
            port,
            "127.0.0.1".into(),
            1,
            0,
            Instant::now(),
            controls.clone(),
            stop,
            Some(audio::SystemPcm::empty_test_source()),
            false,
            Profile::new(true),
        )
        .await
        .unwrap();
        let count = controls.metrics.audio_packets.load(Ordering::Relaxed);
        // Real UDP readiness cannot be combined with an auto-advancing mock clock.
        assert!(
            (120..=130).contains(&count),
            "sent {count} packets in 1 second"
        );
        assert_eq!(
            count,
            controls.metrics.audio_underflows.load(Ordering::Relaxed)
        );
        drain.abort();
    }
}
async fn send_audio(
    control: UdpSocket,
    data: UdpSocket,
    key: [u8; 32],
    remote_control: u16,
    address: String,
    session: u32,
    anchor: u64,
    epoch: Instant,
    controls: Arc<Controls>,
    stop: Arc<AtomicBool>,
    mut source: Option<audio::SystemPcm>,
    calibration: bool,
    profile: Profile,
) -> Result<(), String> {
    let mut timeline = audio::Timeline::default();
    let mut offset = 0u64;
    let mut index = 0u64;
    let mut last_delay = i32::MIN;
    while !stop.load(Ordering::Acquire) {
        if !due(epoch + sample_time(offset), &controls, false, &stop).await {
            break;
        }
        let delay = delays(&controls).1;
        let elapsed =
            Instant::now().saturating_duration_since(epoch + Duration::from_secs_f64(delay));
        if elapsed > sample_time(offset) + profile.max_lateness {
            let current = (elapsed.as_secs_f64() * 44100.) as u64 / 352 * 352;
            controls
                .metrics
                .audio_skipped_samples
                .fetch_add(current.saturating_sub(offset), Ordering::Relaxed);
            offset = current.max(offset);
        }
        let pcm = if let Some(s) = &mut source {
            loop {
                match s.blocks.try_recv() {
                    Ok(block) => timeline.push(block?),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                        return Err(crate::tr!("시스템 소리 캡처가 종료되었습니다.").into());
                    }
                }
            }
            let (pcm, missing) = timeline.render(offset);
            if missing > 0 {
                controls
                    .metrics
                    .audio_underflows
                    .fetch_add(1, Ordering::Relaxed);
            }
            pcm
        } else {
            audio::tone(offset, calibration)
        };
        let rtp = (offset as u32).wrapping_add(profile.audio_lead_samples);
        let requested = controls.sync.load(Ordering::Acquire);
        if index % 125 == 0 || requested != last_delay {
            let clock = audio_clock(anchor, offset, delays(&controls).1);
            let mut sync = vec![if index == 0 { 0x90 } else { 0x80 }, 0xd4, 0, 7];
            sync.extend((offset as u32).to_be_bytes());
            sync.extend(clock.to_be_bytes());
            sync.extend(rtp.to_be_bytes());
            control
                .send_to(&sync, (&*address, remote_control))
                .await
                .map_err(|_| crate::tr!("오디오 동기화 송신 실패"))?;
            last_delay = requested
        }
        let mut header = vec![0x80, if index == 0 { 0xe0 } else { 0x60 }];
        header.extend((index as u16).to_be_bytes());
        header.extend(rtp.to_be_bytes());
        header.extend(session.to_be_bytes());
        let encrypted = crypto::encrypt(&key, &crypto::counter_nonce(index), &pcm, &header[4..12])?;
        header.extend(encrypted);
        header.extend(index.to_le_bytes());
        data.send(&header)
            .await
            .map_err(|_| crate::tr!("TV 오디오 송신 실패"))?;
        controls
            .metrics
            .audio_packets
            .fetch_add(1, Ordering::Relaxed);
        controls
            .metrics
            .audio_bytes
            .fetch_add(header.len() as u64, Ordering::Relaxed);
        index += 1;
        offset += 352;
    }
    Ok(())
}
