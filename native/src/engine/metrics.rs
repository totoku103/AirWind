//! Measured sender throughput and TCP connection health for the TV overlay.
use crate::i18n::Language;
use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};
#[derive(Default)]
pub struct Metrics {
    pub frames: AtomicU64,
    pub video_bytes: AtomicU64,
    pub audio_packets: AtomicU64,
    pub audio_bytes: AtomicU64,
    pub audio_underflows: AtomicU64,
    pub write_us: AtomicU64,
    pub video_dropped: AtomicU64,
    pub video_late_us: AtomicU64,
    pub video_max_late_us: AtomicU64,
    pub video_queue_us: AtomicU64,
    pub audio_skipped_samples: AtomicU64,
    pub network: Mutex<Network>,
}
#[derive(Default)]
pub struct Network {
    samples: VecDeque<f64>,
    response: Option<f64>,
    updated: Option<Instant>,
    checks: u64,
    failures: u64,
}
impl Network {
    pub fn record(&mut self, response: Option<f64>) {
        self.checks += 1;
        self.updated = Some(Instant::now());
        self.response = response;
        if let Some(ms) = response {
            self.samples.push_back(ms);
            if self.samples.len() > 10 {
                self.samples.pop_front();
            }
        } else {
            self.failures += 1;
        }
    }
    fn text(&self, language: Language) -> String {
        if self.updated.is_none() {
            return crate::tr!(in language, "TCP 연결 확인 중").into();
        }
        if self.updated.unwrap().elapsed().as_secs() > 10 {
            return crate::tr!(in language, "TCP 연결 정보 갱신 지연").into();
        }
        let response = self
            .response
            .map(|ms| crate::tr!(in language, "TCP 응답 {ms:.1}ms", ms = ms))
            .unwrap_or_else(|| crate::tr!(in language, "TCP 응답 없음").into());
        let variation = if self.samples.len() > 1 {
            let mean = self.samples.iter().sum::<f64>() / self.samples.len() as f64;
            let sigma = (self.samples.iter().map(|v| (v - mean).powi(2)).sum::<f64>()
                / self.samples.len() as f64)
                .sqrt();
            crate::tr!(in language, " · 편차 {sigma:.1}ms", sigma = sigma)
        } else {
            String::new()
        };
        crate::tr!(in language,
            "{response}{variation} · 확인 실패 {}/{}",
            self.failures,
            self.checks,
            response = response,
            variation = variation
        )
    }
}
#[derive(Default)]
pub struct Sampler {
    samples: VecDeque<(f64, [u64; 4])>,
}
impl Metrics {
    pub fn reset_stream(&self) {
        for c in [
            &self.frames,
            &self.video_bytes,
            &self.audio_packets,
            &self.audio_bytes,
            &self.audio_underflows,
            &self.write_us,
            &self.video_dropped,
            &self.video_late_us,
            &self.video_max_late_us,
            &self.video_queue_us,
            &self.audio_skipped_samples,
        ] {
            c.store(0, Ordering::Relaxed);
        }
    }
}
impl Sampler {
    pub fn text(
        &mut self,
        language: Language,
        m: &Metrics,
        now: f64,
        height: u32,
        fps: u32,
        sync: i32,
        audio: bool,
    ) -> String {
        let counts = [
            m.frames.load(Ordering::Relaxed),
            m.video_bytes.load(Ordering::Relaxed),
            m.audio_packets.load(Ordering::Relaxed),
            m.audio_bytes.load(Ordering::Relaxed),
        ];
        if self
            .samples
            .back()
            .is_some_and(|(time, old)| now <= *time || old.iter().zip(counts).any(|(a, b)| *a > b))
        {
            self.samples.clear();
        }
        self.samples.push_back((now, counts));
        let cutoff = now - 3.;
        // Keep one sample before the boundary to interpolate irregular updates.
        while self.samples.len() > 2 && self.samples[1].0 <= cutoff {
            self.samples.pop_front();
        }
        let rates = self.samples.front().and_then(|(time, old)| {
            let start = time.max(cutoff);
            let span = now - start;
            if span <= 0. {
                return None;
            }
            let mut baseline = old.map(|v| v as f64);
            if *time < start {
                let (next_time, next) = self.samples[1];
                let fraction = (start - time) / (next_time - time);
                baseline =
                    std::array::from_fn(|i| old[i] as f64 + (next[i] - old[i]) as f64 * fraction);
            }
            Some(std::array::from_fn::<_, 4, _>(|i| {
                (counts[i] as f64 - baseline[i]) / span
            }))
        });
        let video = rates
            .map(|r| crate::tr!(in language, "송신 {:.1}FPS · 영상 {:.2}Mbps", r[0], r[1] * 8. / 1e6))
            .unwrap_or_else(|| crate::tr!(in language, "송신 측정 중").into());
        let audio = if !audio {
            crate::tr!(in language, "소리 미사용").into()
        } else {
            rates
                .map(|r| crate::tr!(in language, "소리 {:.0}pkt/s · {:.2}Mbps", r[2], r[3] * 8. / 1e6))
                .unwrap_or_else(|| crate::tr!(in language, "소리 측정 중").into())
        };
        let network = m.network.lock().unwrap().text(language);
        let wait = m.write_us.load(Ordering::Relaxed) as f64 / 1000.;
        let sync = crate::sync::to_display(sync);
        let queue = m.video_queue_us.load(Ordering::Relaxed) as f64 / 1000.;
        let dropped = m.video_dropped.load(Ordering::Relaxed);
        crate::tr!(in language,
            "AirWind · {height}p / {fps}fps · {video}\n{audio} · 송신 대기 {wait:.1}ms · 보정 {sync:+}ms\n{network} · 큐 {queue:.0}ms · 건너뜀 {dropped}",
            height = height,
            fps = fps,
            video = video,
            audio = audio,
            wait = wait,
            sync = sync,
            network = network,
            queue = queue,
            dropped = dropped
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlay_switches_languages_without_resetting_measurements() {
        let m = Metrics::default();
        let mut s = Sampler::default();
        s.text(Language::Korean, &m, 0., 720, 60, -150, true);
        m.frames.store(60, Ordering::Relaxed);
        m.video_bytes.store(1_000_000, Ordering::Relaxed);
        m.audio_packets.store(125, Ordering::Relaxed);
        m.audio_bytes.store(180_000, Ordering::Relaxed);
        m.network.lock().unwrap().record(Some(12.5));
        let english = s.text(Language::English, &m, 1., 720, 60, -150, true);
        assert_eq!(english.lines().count(), 3);
        assert!(english.contains("Sending 60.0FPS · Video 8.00Mbps"));
        assert!(english.contains("Audio 125pkt/s"));
        assert!(english.contains("Offset -150ms"));
        assert!(english.contains("TCP response 12.5ms"));
        assert!(!english.chars().any(|c| ('가'..='힣').contains(&c)));
        m.frames.store(120, Ordering::Relaxed);
        let korean = s.text(Language::Korean, &m, 2., 720, 60, -150, false);
        assert!(korean.contains("송신 60.0FPS"));
        assert!(korean.contains("소리 미사용"));
        assert!(korean.contains("보정 -150ms"));
    }

    #[test]
    fn throughput_uses_actual_counter_deltas() {
        let m = Metrics::default();
        let mut s = Sampler::default();
        s.text(Language::Korean, &m, 0., 1080, 60, 500, true);
        m.frames.store(60, Ordering::Relaxed);
        m.video_bytes.store(1_000_000, Ordering::Relaxed);
        m.audio_packets.store(125, Ordering::Relaxed);
        m.audio_bytes.store(180_000, Ordering::Relaxed);
        let text = s.text(Language::Korean, &m, 1., 1080, 60, 500, true);
        assert!(text.contains("60.0FPS"));
        assert!(text.contains("8.00Mbps"));
        assert!(text.contains("125pkt/s"));
        m.reset_stream();
        assert!(
            s.text(Language::Korean, &m, 2., 1080, 60, 500, false)
                .contains(crate::tr!("송신 측정 중"))
        );
    }
    #[test]
    fn three_second_average_smooths_bursts_and_expires_old_data() {
        let m = Metrics::default();
        let mut s = Sampler::default();
        s.text(Language::Korean, &m, 0., 1080, 60, 500, false);
        for step in 1..=12 {
            m.frames.store(step * 30, Ordering::Relaxed);
            // Alternate 8Mbps and zero in half-second intervals.
            m.video_bytes
                .store(step.div_ceil(2) * 500_000, Ordering::Relaxed);
            let text = s.text(
                Language::Korean,
                &m,
                step as f64 * 0.5,
                1080,
                60,
                500,
                false,
            );
            if step >= 6 {
                assert!(text.contains("영상 4.00Mbps"), "{text}");
                assert!(text.contains("60.0FPS"));
            }
        }
        let text = s.text(Language::Korean, &m, 9., 1080, 60, 500, false);
        assert!(text.contains("영상 0.00Mbps"));
    }
    #[test]
    fn irregular_updates_use_three_seconds_with_boundary_interpolation() {
        let m = Metrics::default();
        let mut s = Sampler::default();
        for (time, bytes) in [(0., 0), (1., 1_000_000), (2.2, 2_200_000), (3.7, 3_700_000)] {
            m.video_bytes.store(bytes, Ordering::Relaxed);
            let text = s.text(Language::Korean, &m, time, 1080, 60, 500, false);
            if time > 0. {
                assert!(text.contains("영상 8.00Mbps"), "{text}");
            }
        }
    }
    #[test]
    fn connection_health_counts_failures_and_variation() {
        let mut n = Network::default();
        n.record(Some(10.));
        n.record(Some(20.));
        n.record(None);
        let text = n.text(Language::Korean);
        assert!(text.contains("응답 없음"));
        assert!(text.contains("편차 5.0ms"));
        assert!(text.contains("실패 1/3"));
    }
}
