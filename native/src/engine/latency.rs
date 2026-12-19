//! Sender budgets, not a claim about the TV's measured presentation latency.
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub responsive: bool,
    pub audio_lead_samples: u32,
    pub startup: Duration,
    pub max_lateness: Duration,
}
impl Profile {
    pub fn new(responsive: bool) -> Self {
        Self {
            responsive,
            audio_lead_samples: if responsive { 4410 } else { 11025 },
            startup: Duration::from_millis(if responsive { 40 } else { 80 }),
            max_lateness: Duration::from_millis(if responsive { 150 } else { 300 }),
        }
    }
    pub fn video_lead(self, audio: bool) -> f64 {
        if audio {
            self.audio_lead_samples as f64 / 44100.
        } else {
            0.075
        }
    }
}

/// RTP wraps at 32 bits; scheduling and the NTP clock must not.
pub fn sample_time(samples: u64) -> Duration {
    Duration::from_secs(samples / 44100)
        + Duration::from_nanos((samples % 44100) * 1_000_000_000 / 44100)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn media_time_continues_across_rtp_wrap() {
        let before = (1u64 << 32) - 352;
        assert!(sample_time(before + 704) > sample_time(before));
        assert_eq!(sample_time(44100), Duration::from_secs(1));
        assert_eq!(Profile::new(true).video_lead(true), 0.1);
        assert_eq!(Profile::new(false).video_lead(true), 0.25);
    }
}
