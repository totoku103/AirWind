//! Native WASAPI loopback capture, stereo PCM at 44.1 kHz.
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Instant,
};
use tokio::sync::mpsc;
use wasapi::*;
pub const SAMPLES_PER_PACKET: u64 = 352;
pub const BYTES_PER_FRAME: usize = 4;

#[derive(Default)]
struct CaptureClock {
    next: Option<u64>,
}
impl CaptureClock {
    fn position(
        &mut self,
        measured: Option<u64>,
        now: u64,
        frames: u64,
        discontinuity: bool,
    ) -> (u64, bool) {
        let measured = measured.unwrap_or_else(|| {
            if discontinuity {
                now.saturating_sub(frames)
            } else {
                self.next.unwrap_or(now.saturating_sub(frames))
            }
        });
        // Device QPC reports have sub-millisecond jitter, even for contiguous
        // PCM. Keep the sample clock through up to 2 ms of jitter; otherwise
        // partial 352-sample blocks would be discarded on healthy input.
        let continuous = self.next.is_some_and(|n| n.abs_diff(measured) <= 88) && !discontinuity;
        let start = if continuous {
            self.next.unwrap()
        } else {
            measured
        };
        self.next = Some(start + frames);
        (start, continuous)
    }
}

#[derive(Debug)]
pub struct Block {
    pub start: u64,
    pub data: Vec<u8>,
}
impl Block {
    fn end(&self) -> u64 {
        self.start + (self.data.len() / BYTES_PER_FRAME) as u64
    }
}

/// Match PCM to its capture time. Missing samples are silence, never a delayed
/// replay of old audio after a capture interruption.
#[derive(Default)]
pub struct Timeline {
    pending: VecDeque<Block>,
}
impl Timeline {
    pub fn push(&mut self, block: Block) {
        self.pending.push_back(block);
        // Also bound memory if the consumer pauses while controls are changed.
        while self.pending.len() > 224 {
            self.pending.pop_front();
        }
    }
    pub fn render(&mut self, offset: u64) -> (Vec<u8>, usize) {
        let end = offset + SAMPLES_PER_PACKET;
        let mut pcm = vec![0; SAMPLES_PER_PACKET as usize * BYTES_PER_FRAME];
        let mut filled = 0;
        let mut cursor = offset;
        while let Some(block) = self.pending.front() {
            if block.end() <= cursor {
                self.pending.pop_front();
                continue;
            }
            if block.start >= end {
                break;
            }
            let start = block.start.max(cursor);
            let stop = block.end().min(end);
            let src = (start - block.start) as usize * BYTES_PER_FRAME;
            let dst = (start - offset) as usize * BYTES_PER_FRAME;
            let count = (stop - start) as usize * BYTES_PER_FRAME;
            pcm[dst..dst + count].copy_from_slice(&block.data[src..src + count]);
            filled += (stop - start) as usize;
            cursor = stop;
            if block.end() > end {
                break;
            }
            self.pending.pop_front();
        }
        (pcm, (SAMPLES_PER_PACKET as usize).saturating_sub(filled))
    }
}

// WASAPI timestamps use QueryPerformanceCounter converted to 100 ns units.
// Anchor that clock to the same monotonic origin used by video and RTP.
fn qpc_100ns() -> Result<u64, String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryPerformanceCounter(value: *mut i64) -> i32;
        fn QueryPerformanceFrequency(value: *mut i64) -> i32;
    }
    let (mut counter, mut frequency) = (0, 0);
    if unsafe { QueryPerformanceCounter(&mut counter) } == 0
        || unsafe { QueryPerformanceFrequency(&mut frequency) } == 0
        || frequency <= 0
    {
        return Err(crate::tr!("오디오 캡처 시계 초기화 실패").into());
    }
    Ok((counter as u128 * 10_000_000 / frequency as u128) as u64)
}
pub struct SystemPcm {
    pub blocks: mpsc::Receiver<Result<Block, String>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
    #[cfg(test)]
    _test_sender: Option<mpsc::Sender<Result<Block, String>>>,
}
impl SystemPcm {
    pub fn start(origin: Instant) -> Self {
        let (tx, blocks) = mpsc::channel(224);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = thread::spawn(move || {
            let result = capture(&tx, &flag, origin);
            if let Err(error) = result {
                let _ = tx.try_send(Err(crate::tr!(
                    "시스템 소리 캡처 실패: {error}",
                    error = error
                )));
            }
        });
        Self {
            blocks,
            stop,
            thread: Some(thread),
            #[cfg(test)]
            _test_sender: None,
        }
    }
    #[cfg(test)]
    pub fn empty_test_source() -> Self {
        let (tx, blocks) = mpsc::channel(224);
        Self {
            blocks,
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
            _test_sender: Some(tx),
        }
    }
}

#[cfg(test)]
mod timeline_tests {
    use super::*;
    #[test]
    fn capture_clock_preserves_jitter_but_not_gaps() {
        let mut clock = CaptureClock::default();
        assert_eq!(clock.position(Some(100), 0, 441, true), (100, false));
        assert_eq!(clock.position(Some(564), 0, 441, false), (541, true));
        assert_eq!(clock.position(Some(963), 0, 441, false), (982, true));
        assert_eq!(clock.position(None, 0, 441, false), (1423, true));
        assert_eq!(clock.position(Some(2305), 0, 441, false), (2305, false));
        assert_eq!(clock.position(Some(2746), 0, 441, true), (2746, false));
        assert_eq!(clock.position(None, 4000, 441, true), (3559, false));
    }
    #[test]
    fn resumed_audio_keeps_capture_time_and_drops_stale_blocks() {
        let mut timeline = Timeline::default();
        assert_eq!(timeline.render(0).1, 352);
        timeline.push(Block {
            start: 0,
            data: vec![1; 1408],
        });
        timeline.push(Block {
            start: 44100,
            data: vec![2; 1408],
        });
        assert_eq!(timeline.render(43748), (vec![0; 1408], 352));
        assert_eq!(timeline.render(44100), (vec![2; 1408], 0));
    }
    #[test]
    fn packet_boundaries_and_capture_gaps_are_preserved() {
        let mut timeline = Timeline::default();
        timeline.push(Block {
            start: 100,
            data: vec![1; 1408],
        });
        timeline.push(Block {
            start: 452,
            data: vec![2; 1408],
        });
        let (first, missing) = timeline.render(0);
        assert_eq!(missing, 100);
        assert_eq!(&first[..400], &[0; 400]);
        assert!(first[400..].iter().all(|b| *b == 1));
        let (second, missing) = timeline.render(352);
        assert_eq!(missing, 0);
        assert_eq!(&second[..400], &[1; 400]);
        assert!(second[400..].iter().all(|b| *b == 2));
    }
}
impl Drop for SystemPcm {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.blocks.close();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
fn capture(
    tx: &mpsc::Sender<Result<Block, String>>,
    stop: &AtomicBool,
    origin: Instant,
) -> Result<(), String> {
    initialize_mta().ok().map_err(|e| e.to_string())?;
    let result = (|| {
        let enumerator = DeviceEnumerator::new().map_err(|e| e.to_string())?;
        let device = enumerator
            .get_default_device(&Direction::Render)
            .map_err(|e| e.to_string())?;
        let mut client = device.get_iaudioclient().map_err(|e| e.to_string())?;
        let format = WaveFormat::new(16, 16, &SampleType::Int, 44100, 2, None);
        let (_, period) = client.get_device_period().map_err(|e| e.to_string())?;
        client
            .initialize_client(
                &format,
                &Direction::Capture,
                &StreamMode::EventsShared {
                    autoconvert: true,
                    buffer_duration_hns: period,
                },
            )
            .map_err(|e| e.to_string())?;
        let event = client.set_get_eventhandle().map_err(|e| e.to_string())?;
        let capture = client.get_audiocaptureclient().map_err(|e| e.to_string())?;
        let mut samples = VecDeque::new();
        let origin_qpc = qpc_100ns()?.saturating_sub((origin.elapsed().as_nanos() / 100) as u64);
        let mut start = 0u64;
        let mut clock = CaptureClock::default();
        client.start_stream().map_err(|e| e.to_string())?;
        let result = (|| {
            while !stop.load(Ordering::Acquire) {
                // Drain every available device packet before waiting again.
                while capture
                    .get_next_packet_size()
                    .map_err(|e| e.to_string())?
                    .unwrap_or(0)
                    > 0
                {
                    let mut incoming = VecDeque::new();
                    let info = capture
                        .read_from_device_to_deque(&mut incoming)
                        .map_err(|e| e.to_string())?;
                    let frames = (incoming.len() / BYTES_PER_FRAME) as u64;
                    if frames == 0 {
                        continue;
                    }
                    let measured = (!info.flags.timestamp_error).then(|| {
                        (info.timestamp.saturating_sub(origin_qpc) as u128 * 44100 / 10_000_000)
                            as u64
                    });
                    let (position, continuous) = clock.position(
                        measured,
                        (origin.elapsed().as_secs_f64() * 44100.) as u64,
                        frames,
                        info.flags.data_discontinuity,
                    );
                    if !continuous {
                        samples.clear();
                        start = position;
                    }
                    if info.flags.silent {
                        incoming.iter_mut().for_each(|b| *b = 0);
                    }
                    samples.extend(incoming);
                    while samples.len() >= 352 * 4 {
                        let mut bytes: Vec<u8> = samples.drain(..352 * 4).collect();
                        for pair in bytes.chunks_exact_mut(2) {
                            pair.swap(0, 1)
                        }
                        let block = Block { start, data: bytes };
                        start += SAMPLES_PER_PACKET;
                        match tx.try_send(Ok(block)) {
                            Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => {}
                            Err(mpsc::error::TrySendError::Closed(_)) => return Ok(()),
                        }
                    }
                }
                let _ = event.wait_for_event(20);
            }
            Ok(())
        })();
        let _ = client.stop_stream();
        result
    })();
    deinitialize();
    result
}
pub fn tone(offset: u64, calibration: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(1408);
    for n in offset..offset + 352 {
        let active = !calibration || n % (44100 * 4) < 4410;
        let sample = if active {
            ((n as f64 * std::f64::consts::TAU * 440. / 44100.).sin() * 0.03 * 32767.) as i16
        } else {
            0
        };
        bytes.extend(sample.to_be_bytes());
        bytes.extend(sample.to_be_bytes());
    }
    bytes
}

#[cfg(test)]
mod hardware_tests {
    use super::*;
    #[test]
    #[ignore = "plays a quiet test tone on the default Windows audio output"]
    fn wasapi_loopback_receives_real_stereo_pcm() {
        use windows_sys::Win32::Media::Audio::PlaySoundW;
        let mut wav = b"RIFF".to_vec();
        let count = 44100u32 * 3;
        wav.extend((36 + count * 4).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(44100u32.to_le_bytes());
        wav.extend((44100u32 * 4).to_le_bytes());
        wav.extend(4u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend((count * 4).to_le_bytes());
        for n in 0..count {
            let sample =
                ((n as f64 * std::f64::consts::TAU * 440. / 44100.).sin() * 0.025 * 32767.) as i16;
            wav.extend(sample.to_le_bytes());
            wav.extend(sample.to_le_bytes());
        }
        let mut pcm = SystemPcm::start(Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(150));
        assert_ne!(
            unsafe {
                PlaySoundW(
                    wav.as_ptr().cast(),
                    std::ptr::null_mut(),
                    0x0004 | 0x0001 | 0x0002,
                )
            },
            0
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
        let mut nonzero = false;
        while std::time::Instant::now() < deadline {
            match pcm.blocks.try_recv() {
                Ok(Ok(block)) => {
                    assert_eq!(block.data.len(), 352 * 4);
                    nonzero |= block.data.iter().any(|b| *b != 0);
                }
                Ok(Err(error)) => panic!("{error}"),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(2)),
            }
            if nonzero {
                break;
            }
        }
        unsafe {
            PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0);
        }
        assert!(nonzero, "WASAPI received no audible PCM samples");
    }
}

/// Keeps the waveform alive until asynchronous Windows playback is stopped.
pub struct TestTone {
    _wav: Vec<u8>,
}
impl TestTone {
    pub fn start() -> Result<Self, String> {
        use windows_sys::Win32::Media::Audio::PlaySoundW;
        let count = 44100u32 * 2;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + count * 4).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(44100u32.to_le_bytes());
        wav.extend((44100u32 * 4).to_le_bytes());
        wav.extend(4u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend((count * 4).to_le_bytes());
        for n in 0..count {
            let sample = if n % 44100 < 13230 {
                ((n as f64 * std::f64::consts::TAU * 440. / 44100.).sin() * 0.06 * 32767.) as i16
            } else {
                0
            };
            wav.extend(sample.to_le_bytes());
            wav.extend(sample.to_le_bytes());
        }
        if unsafe {
            PlaySoundW(
                wav.as_ptr().cast(),
                std::ptr::null_mut(),
                0x0004 | 0x0001 | 0x0002 | 0x0008,
            )
        } == 0
        {
            return Err(crate::tr!("PC 테스트 소리 재생 실패").into());
        }
        Ok(Self { _wav: wav })
    }
}
impl Drop for TestTone {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Media::Audio::PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0);
        }
    }
}
