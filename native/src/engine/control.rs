use serde_json::{Value, json};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicI32, Ordering},
    },
    time::Instant,
};
pub struct Controls {
    pub metrics: super::metrics::Metrics,
    pub sync: AtomicI32,
    pub overlay: AtomicBool,
    pub calibration: Mutex<Option<Calibration>>,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            sync: AtomicI32::new(crate::sync::INTERNAL_DEFAULT_MS),
            metrics: super::metrics::Metrics::default(),
            overlay: AtomicBool::new(true),
            calibration: Mutex::new(None),
        }
    }
}
pub struct Calibration {
    pub epoch: Instant,
    pub phase: String,
    pub visual: Vec<f64>,
    pub audio: Vec<f64>,
    pub base: i32,
}
impl Calibration {
    pub fn new(base: i32) -> Self {
        Self {
            epoch: Instant::now(),
            phase: "visual".into(),
            visual: Vec::new(),
            audio: Vec::new(),
            base,
        }
    }
    pub fn tap(&mut self) -> Result<Value, String> {
        if self.phase == "audio_ready" {
            self.phase = "audio".into();
            return Ok(json!({"phase":"audio","count":0}));
        }
        if self.phase == "done" || self.phase == "applied" {
            return Err(crate::tr!("측정이 완료되었습니다.").into());
        }
        let now = self.epoch.elapsed().as_secs_f64();
        let last = self
            .visual
            .last()
            .into_iter()
            .chain(self.audio.last())
            .copied()
            .fold(-1., f64::max);
        let samples = if self.phase == "visual" {
            &mut self.visual
        } else {
            &mut self.audio
        };
        if now - last >= 0.7 {
            samples.push(now)
        }
        let count = samples.len();
        if count == 5 {
            self.phase = if self.phase == "visual" {
                "audio_ready"
            } else {
                "done"
            }
            .into()
        }
        let mut result = json!({"phase":self.phase,"count":count});
        if self.phase == "done" {
            let difference = (phase(&self.audio)? - phase(&self.visual)? + 2.).rem_euclid(4.) - 2.;
            let computed = (self.base as f64 + difference * 1000.).round() as i32;
            result["result_ms"] = json!(computed.clamp(-1500, 1500));
            result["clamped"] = json!(computed != computed.clamp(-1500, 1500));
        }
        Ok(result)
    }
}
fn phase(samples: &[f64]) -> Result<f64, String> {
    if samples.len() < 5 {
        return Err(crate::tr!("화면과 소리에 각각 5회 클릭하세요.").into());
    }
    let reference = samples[0].rem_euclid(4.);
    let mut values: Vec<_> = samples
        .iter()
        .map(|t| reference + ((t.rem_euclid(4.) - reference + 2.).rem_euclid(4.) - 2.))
        .collect();
    values.sort_by(f64::total_cmp);
    if values[4] - values[0] > 0.35 {
        return Err(crate::tr!("클릭 편차가 큽니다. 리듬에 맞춰 다시 측정하세요.").into());
    }
    Ok(values[2])
}
pub fn delays(control: &Controls) -> (f64, f64) {
    let sync = control.sync.load(Ordering::Acquire) as f64 / 1000.;
    (sync.max(0.), (-sync).max(0.))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calibration_wraps_four_second_rhythm() {
        let c = Calibration {
            epoch: Instant::now(),
            phase: "done".into(),
            visual: vec![3.98, 7.98, 11.98, 15.98, 19.98],
            audio: vec![4.08, 8.08, 12.08, 16.08, 20.08],
            base: 500,
        };
        let diff = (phase(&c.audio).unwrap() - phase(&c.visual).unwrap() + 2.).rem_euclid(4.) - 2.;
        assert!((diff - 0.1).abs() < 0.00001);
    }
    #[test]
    fn signed_sync_delays_only_one_stream() {
        let c = Controls::default();
        assert_eq!(delays(&c), (0., 0.));
        c.sync.store(-200, Ordering::Release);
        assert_eq!(delays(&c), (0., 0.2));
    }
}
