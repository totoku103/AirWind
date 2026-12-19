//! Explicit diagnostics; never print credentials or captured media.
use super::{
    Emitter, audio, control::Controls, discovery, pairing, session, transport::Transport,
    vault::Vault, video,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use tokio::time::{Duration, Instant, timeout};

fn probe_seconds(value: Option<&str>) -> Result<u64, String> {
    match value {
        None => Ok(15),
        Some(value) => value
            .parse::<u64>()
            .ok()
            .filter(|seconds| (1..=7200).contains(seconds))
            .ok_or_else(|| "Diagnostic --seconds must be an integer from 1 to 7200.".into()),
    }
}

fn metrics(controls: &Controls) -> Value {
    let m = &controls.metrics;
    json!({
        "frames":m.frames.load(Ordering::Relaxed),
        "video_dropped":m.video_dropped.load(Ordering::Relaxed),
        "video_max_late_ms":m.video_max_late_us.load(Ordering::Relaxed) as f64 / 1000.,
        "video_last_queue_ms":m.video_queue_us.load(Ordering::Relaxed) as f64 / 1000.,
        "audio_packets":m.audio_packets.load(Ordering::Relaxed),
        "audio_underflows":m.audio_underflows.load(Ordering::Relaxed),
        "audio_skipped_samples":m.audio_skipped_samples.load(Ordering::Relaxed),
    })
}

pub fn run_if_requested() -> Option<i32> {
    let args: Vec<_> = std::env::args().collect();
    let has = |key: &str| args.iter().any(|a| a == key);
    if !has("--engine-probe") && !has("--capture-probe") {
        return None;
    }
    let option = |key: &str| {
        args.iter()
            .position(|a| a == key)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let report = option("--report").unwrap_or_else(|| "archive/native-engine-probe.json".into());
    let seconds = match probe_seconds(option("--seconds").as_deref()) {
        Ok(seconds) => seconds,
        Err(error) => return Some(save(&report, Err(error))),
    };
    let responsive = !has("--compatible");
    let hardware = !has("--software");
    let audio = !has("--no-audio");
    let controls = Arc::new(Controls::default());
    let sync = match option("--sync-ms") {
        Some(value) => match crate::sync::parse(&value) {
            Ok(n) => n,
            Err(error) => return Some(save(&report, Err(error.into()))),
        },
        None => {
            if responsive {
                0
            } else {
                500
            }
        }
    };
    controls.sync.store(sync, Ordering::Release);
    let stream_started = Arc::new(Mutex::new(None::<Instant>));
    let duration_reached = Arc::new(AtomicBool::new(false));
    let stopped_by_file = Arc::new(AtomicBool::new(false));
    let stop_path = option("--stop-file").map(std::path::PathBuf::from);
    let progress_path = option("--progress-report");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let result = runtime.block_on(async {
        if has("--capture-probe") {
            return capture_probe(has("--share"), hardware, seconds.min(10)).await;
        }
        let host = option("--tv");
        let devices = discovery::scan(host.as_deref()).await?;
        let vault = Vault::load()?;
        vault.ensure_readable()?;
        let device = devices
            .iter()
            .find(|d| {
                host.as_ref().is_none_or(|h| h == &d.address) && vault.values.contains_key(&d.id)
            })
            .ok_or(crate::tr!(
                "저장된 인증 정보가 있는 Apple TV를 찾지 못했습니다."
            ))?
            .clone();
        let credentials = pairing::Credentials::parse(vault.values.get(&device.id).unwrap())?;
        let mut conn = Transport::connect(&device.address, device.port).await?;
        pairing::verify(&mut conn, &credentials).await?;
        drop(conn);
        let mut events = Vec::new();
        let _tone = if has("--play-tone") {
            Some(audio::TestTone::start()?)
        } else {
            None
        };
        if has("--video") {
            let monitor = if has("--desktop") {
                super::display::list()
                    .into_iter()
                    .find(|m| m.virtual_ && !m.primary)
                    .ok_or(crate::tr!("확장 모니터가 없습니다."))?
                    .device
            } else if has("--share") {
                super::display::list()
                    .into_iter()
                    .find(|m| m.primary && m.active)
                    .ok_or(crate::tr!("공유할 PC 모니터가 없습니다."))?
                    .device
            } else {
                String::new()
            };
            let stop = Arc::new(AtomicBool::new(false));
            let flag = stop.clone();
            let timer_controls = controls.clone();
            let timer_started = stream_started.clone();
            let timer_reached = duration_reached.clone();
            let timer_cancelled = stopped_by_file.clone();
            let timer = tokio::spawn(async move {
                // Count the requested duration after actual video transmission starts,
                // so setup time cannot masquerade as a completed long session.
                loop {
                    if stop_path.as_ref().is_some_and(|path| path.exists()) {
                        timer_cancelled.store(true, Ordering::Release);
                        flag.store(true, Ordering::Release);
                        break;
                    }
                    let reached = {
                        let mut started = timer_started.lock().unwrap();
                        if started.is_none()
                            && timer_controls.metrics.frames.load(Ordering::Relaxed) > 0
                        {
                            *started = Some(Instant::now());
                        }
                        started.is_some_and(|time| time.elapsed().as_secs() >= seconds)
                    };
                    if reached {
                        timer_reached.store(true, Ordering::Release);
                        flag.store(true, Ordering::Release);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            });
            let progress_controls = controls.clone();
            let progress_started = stream_started.clone();
            let progress = tokio::spawn(async move {
                let Some(path) = progress_path else { return };
                loop {
                    let started = *progress_started.lock().unwrap();
                    let value = json!({
                        "seconds_since_first_frame": started.map(|time| time.elapsed().as_secs_f64()),
                        "metrics": metrics(&progress_controls),
                    });
                    // Local diagnostic only: no credentials, media, or remote upload.
                    let _ = std::fs::write(&path, serde_json::to_vec(&value).unwrap());
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            });
            let (tx, rx) = std::sync::mpsc::channel();
            let session_result = session::run(
                device,
                credentials,
                session::Options {
                    monitor,
                    extend: has("--desktop"),
                    height: 1080,
                    fps: 60,
                    audio,
                    responsive,
                    hardware,
                    test: !has("--desktop") && !has("--share"),
                    calibration: false,
                },
                controls.clone(),
                stop,
                Emitter {
                    sender: tx,
                    ctx: None,
                },
            )
            .await;
            timer.abort();
            progress.abort();
            events.extend(rx.try_iter());
            session_result?;
        }
        Ok(json!({"success":true,"engine":"Rust","pair_verify":true,
            "video":has("--video"),"desktop":has("--desktop"),"share":has("--share"),"audio":audio,
            "responsive":responsive,"hardware_requested":hardware,"sync_ms":sync,
            "events":events,"visual_audio_confirmation":"requires user confirmation"}))
    });
    let mut value = match result {
        Ok(value) => value,
        Err(error) => json!({"success":false,"error":error,"engine":"Rust"}),
    };
    if !has("--capture-probe") {
        value["metrics"] = metrics(&controls);
        value["requested_stream_seconds"] = json!(seconds);
        value["requested_duration_reached"] = json!(duration_reached.load(Ordering::Acquire));
        value["stopped_by_file"] = json!(stopped_by_file.load(Ordering::Acquire));
        value["seconds_since_first_frame"] = json!(
            stream_started
                .lock()
                .unwrap()
                .map(|time| time.elapsed().as_secs_f64())
        );
    }
    Some(save(&report, Ok(value)))
}

fn save(path: &str, result: Result<Value, String>) -> i32 {
    let (code, value) = match result {
        Ok(value) => (i32::from(value["success"] == false), value),
        Err(error) => (1, json!({"success":false,"error":error,"engine":"Rust"})),
    };
    match std::fs::write(path, serde_json::to_vec_pretty(&value).unwrap()) {
        Ok(()) => code,
        Err(_) => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requested_long_duration_is_never_silently_shortened() {
        assert_eq!(probe_seconds(None).unwrap(), 15);
        assert_eq!(probe_seconds(Some("3600")).unwrap(), 3600);
        assert_eq!(probe_seconds(Some("7200")).unwrap(), 7200);
        for invalid in ["0", "7201", "-1", "1.5", "invalid"] {
            assert!(probe_seconds(Some(invalid)).is_err());
        }
    }
}

/// No TV connection, sound playback, display changes, or captured media files.
async fn capture_probe(desktop: bool, hardware: bool, seconds: u64) -> Result<Value, String> {
    let monitor = if desktop {
        Some(
            super::display::list()
                .into_iter()
                .find(|m| m.primary && m.active)
                .ok_or(crate::tr!("PC 기본 모니터가 없습니다."))?,
        )
    } else {
        None
    };
    let start = Instant::now();
    let (mut capture, first) =
        video::Capture::start(monitor.as_ref(), 1080, 60, false, hardware).await?;
    let startup_ms = start.elapsed().as_secs_f64() * 1000.;
    let encoder = capture.encoder;
    let fallback = capture.fallback.clone();
    let origin = std::time::Instant::now();
    let mut pcm = audio::SystemPcm::start(origin);
    let mut audio_blocks = 0;
    let mut audio_min_age_ms = None::<f64>;
    let mut audio_max_age_ms = None::<f64>;
    let mut audio_end = None::<u64>;
    let mut audio_gap_samples = 0u64;
    let mut audio_overlap_samples = 0u64;
    let mut frames = 1;
    let mut idrs = usize::from(first.keyframe());
    let mut previous = first.encoded_at;
    let mut intervals = Vec::new();
    let mut bytes: usize = first.nals.iter().map(Vec::len).sum();
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(seconds) {
        let frame = timeout(Duration::from_secs(5), capture.frames.recv())
            .await
            .map_err(|_| crate::tr!("캡처 진단 시간 초과"))?
            .ok_or(crate::tr!("캡처 진단 종료"))??;
        intervals.push(frame.encoded_at.duration_since(previous).as_secs_f64() * 1000.);
        previous = frame.encoded_at;
        frames += 1;
        idrs += usize::from(frame.keyframe());
        bytes += frame.nals.iter().map(Vec::len).sum::<usize>();
        while let Ok(block) = pcm.blocks.try_recv() {
            let block = block?;
            let age = origin.elapsed().as_secs_f64() * 1000. - block.start as f64 * 1000. / 44100.;
            // A render-device loopback timestamp can be in the near future.
            // Report its offset rather than treating it as capture lateness.
            if !(-1000.0..1000.0).contains(&age) {
                return Err(crate::tr!("캡처 시계 불일치: {age:.1}ms", age = age));
            }
            audio_min_age_ms = Some(audio_min_age_ms.map_or(age, |n| n.min(age)));
            audio_max_age_ms = Some(audio_max_age_ms.map_or(age, |n| n.max(age)));
            if let Some(end) = audio_end {
                audio_gap_samples += block.start.saturating_sub(end);
                audio_overlap_samples += end.saturating_sub(block.start);
            }
            audio_end = Some(block.start + (block.data.len() / audio::BYTES_PER_FRAME) as u64);
            audio_blocks += 1;
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    drop(capture);
    intervals.sort_by(f64::total_cmp);
    Ok(
        json!({"success":true,"tv_connected":false,"desktop":desktop,
        "encoder":encoder,"fallback":fallback,"startup_ms":startup_ms,
        "frames":frames,"fps":(frames-1) as f64 / elapsed,"idrs":idrs,
        "video_mbps":bytes as f64 * 8. / elapsed / 1e6,
        "frame_interval_p50_ms":intervals[intervals.len()/2],
        "frame_interval_p95_ms":intervals[intervals.len()*95/100],
        "audio_blocks":audio_blocks,"audio_min_age_ms":audio_min_age_ms,"audio_max_age_ms":audio_max_age_ms,
        "audio_gap_samples":audio_gap_samples,"audio_overlap_samples":audio_overlap_samples,
        "note":"Sender capture only; no TV presentation latency measurement"}),
    )
}
