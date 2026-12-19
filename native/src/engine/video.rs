//! Bounded H.264 encoder pipe and AirPlay type-110 packet framing.
use super::{crypto, display::Monitor, vault::data_path};
use std::{
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::{
    io::AsyncReadExt,
    process::Command,
    sync::mpsc,
    task::JoinHandle,
    time::{Duration, timeout},
};
#[derive(Debug)]
pub struct Frame {
    pub config: Vec<u8>,
    pub nals: Vec<Vec<u8>>,
    pub index: u64,
    pub encoded_at: std::time::Instant,
}
impl Frame {
    pub fn keyframe(&self) -> bool {
        self.nals
            .iter()
            .any(|n| n.first().is_some_and(|b| b & 31 == 5))
    }
}
#[derive(Default)]
pub struct Recovery {
    waiting_for_idr: bool,
}
impl Recovery {
    pub fn accept(&mut self, keyframe: bool, gap: bool, late: bool) -> bool {
        self.waiting_for_idr |= gap || late;
        if late || (self.waiting_for_idr && !keyframe) {
            return false;
        }
        self.waiting_for_idr = false;
        true
    }
}
#[derive(Default)]
pub struct Parser {
    buffer: Vec<u8>,
    sps: Vec<u8>,
    pps: Vec<u8>,
    scan: usize,
    bounds: Vec<(usize, usize)>,
    index: u64,
}
fn boundaries(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 <= bytes.len() {
        if bytes[i..].starts_with(&[0, 0, 0, 1]) {
            out.push((i, 4));
            i += 4
        } else if bytes[i..].starts_with(&[0, 0, 1]) {
            out.push((i, 3));
            i += 3
        } else {
            i += 1
        }
    }
    out
}
impl Parser {
    pub fn feed(&mut self, bytes: &[u8], final_: bool) -> Result<Vec<Frame>, String> {
        self.buffer.extend(bytes);
        if self.buffer.len() > 4 * 1024 * 1024 {
            return Err(crate::tr!("H.264 인코더 버퍼 초과").into());
        }
        // Resume at the unexamined tail, including split start codes/headers.
        while self.scan + 3 < self.buffer.len() {
            let tail = &self.buffer[self.scan..];
            let prefix = if tail.starts_with(&[0, 0, 0, 1]) {
                4
            } else if tail.starts_with(&[0, 0, 1]) {
                3
            } else {
                0
            };
            if prefix > 0 {
                if tail.len() <= prefix {
                    break;
                }
                self.bounds.push((self.scan, prefix));
                self.scan += prefix;
            } else {
                self.scan += 1;
            }
        }
        let auds: Vec<_> = self
            .bounds
            .iter()
            .filter(|(i, n)| self.buffer.get(i + n).is_some_and(|b| b & 31 == 9))
            .map(|(i, _)| *i)
            .collect();
        let mut ends: Vec<usize> = auds.into_iter().skip(1).collect();
        if final_ && !self.buffer.is_empty() {
            ends.push(self.buffer.len())
        }
        let mut result = Vec::new();
        let mut start = 0;
        for end in ends {
            let unit = &self.buffer[start..end];
            let bounds = boundaries(unit);
            let mut nals = Vec::new();
            for (index, (pos, len)) in bounds.iter().enumerate() {
                let end = bounds.get(index + 1).map(|p| p.0).unwrap_or(unit.len());
                let nal = &unit[pos + len..end];
                if nal.is_empty() {
                    continue;
                }
                match nal[0] & 31 {
                    7 => self.sps = nal.to_vec(),
                    8 => self.pps = nal.to_vec(),
                    1..=5 => nals.push(nal.to_vec()),
                    _ => {}
                }
            }
            if !nals.is_empty() {
                if self.sps.len() < 4 || self.pps.is_empty() {
                    return Err(crate::tr!("H.264 코덱 정보 누락").into());
                }
                let mut config = vec![1, self.sps[1], self.sps[2], self.sps[3], 255, 225];
                config.extend((self.sps.len() as u16).to_be_bytes());
                config.extend(&self.sps);
                config.push(1);
                config.extend((self.pps.len() as u16).to_be_bytes());
                config.extend(&self.pps);
                config.extend([2, 0, 0, 0]);
                result.push(Frame {
                    config,
                    nals,
                    index: self.index,
                    encoded_at: std::time::Instant::now(),
                });
                self.index += 1;
            }
            start = end;
        }
        self.buffer.drain(..start);
        self.scan = self.scan.saturating_sub(start);
        self.bounds.retain_mut(|(pos, _)| {
            if *pos < start {
                false
            } else {
                *pos -= start;
                true
            }
        });
        Ok(result)
    }
}
pub fn ffmpeg() -> Result<PathBuf, String> {
    super::components::ffmpeg_path()
}
pub struct Capture {
    pub frames: mpsc::Receiver<Result<Frame, String>>,
    task: JoinHandle<()>,
    pub overlay_path: PathBuf,
    pub encoder: &'static str,
    pub fallback: Option<String>,
}
pub fn write_overlay(path: &Path, text: &str) -> std::io::Result<()> {
    // drawtext reloads this file periodically. Never truncate that live file,
    // and keep disabled overlays nonempty so Windows can map them.
    let staged = path.with_extension("txt.next");
    std::fs::write(&staged, if text.is_empty() { " " } else { text })?;
    let result = std::fs::rename(&staged, path);
    if result.is_err() {
        // If the reader briefly holds the file, retain the previous full text.
        let _ = std::fs::remove_file(staged);
    }
    result
}
fn encoder_error(path: &Path, status: std::process::ExitStatus) -> String {
    let detail = (|| -> std::io::Result<String> {
        let mut file = std::fs::File::open(path)?;
        let len = file.metadata()?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(8192)))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .filter(|s| !s.trim().is_empty())
            .take(4)
            .collect::<Vec<_>>()
            .join(" · "))
    })()
    .unwrap_or_default();
    crate::tr!(
        "영상 인코더가 비정상 종료되었습니다. ({status}) {detail} · 오류 기록: {}",
        path.display(),
        status = status,
        detail = detail
    )
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.frames.close();
        self.task.abort();
        let _ = std::fs::remove_file(&self.overlay_path);
    }
}
impl Capture {
    pub async fn start(
        monitor: Option<&Monitor>,
        height: u32,
        fps: u32,
        calibration: bool,
        hardware: bool,
    ) -> Result<(Self, Frame), String> {
        let mut fallback = None;
        for encoder in if hardware {
            vec!["h264_nvenc", "libx264"]
        } else {
            vec!["libx264"]
        } {
            let attempt = async {
                let mut capture = Self::spawn(monitor, height, fps, calibration, encoder).await?;
                let first = timeout(Duration::from_secs(8), capture.frames.recv())
                    .await
                    .map_err(|_| crate::tr!("영상 준비 시간 초과"))?
                    .ok_or(crate::tr!("영상 인코더 종료"))??;
                Ok::<_, String>((capture, first))
            }
            .await;
            match attempt {
                Ok((mut capture, first)) => {
                    capture.fallback = fallback;
                    return Ok((capture, first));
                }
                Err(error) if encoder == "h264_nvenc" => fallback = Some(error),
                Err(error) => return Err(error),
            }
        }
        Err(crate::tr!("영상 인코더를 시작할 수 없습니다.").into())
    }
    async fn spawn(
        monitor: Option<&Monitor>,
        height: u32,
        fps: u32,
        calibration: bool,
        encoder: &'static str,
    ) -> Result<Self, String> {
        let path = data_path(&format!("overlay-{}.txt", uuid::Uuid::new_v4()))?;
        Self::spawn_at(monitor, height, fps, calibration, encoder, path).await
    }
    async fn spawn_at(
        monitor: Option<&Monitor>,
        height: u32,
        fps: u32,
        calibration: bool,
        encoder: &'static str,
        path: std::path::PathBuf,
    ) -> Result<Self, String> {
        let width = height * 16 / 9;
        write_overlay(&path, "").map_err(|_| crate::tr!("TV 상태 표시 파일 생성 실패"))?;
        let mut command = Command::new(ffmpeg()?);
        let error_path = data_path("encoder-last.log")?;
        let error_file = std::fs::File::create(&error_path)
            .map_err(|_| crate::tr!("영상 인코더 오류 기록 생성 실패"))?;
        command.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
        let desktop_source = if let Some(m) = monitor {
            let (adapter, output) = super::display::duplication_output(m)?;
            command.args([
                "-init_hw_device",
                &format!("d3d11va=airwind:{adapter}"),
                "-filter_hw_device",
                "airwind",
            ]);
            Some(format!(
                "ddagrab=output_idx={output}:framerate={fps}:draw_mouse=1:dup_frames=1,hwdownload,format=bgra,"
            ))
        } else {
            let source = if calibration {
                "color=c=0x101827:size=1280x720:rate=30,drawbox=x=0:y=670:w=1280:h=4:color=white:t=fill[bg];color=c=0x38bdf8:size=64x64:rate=30,format=rgba,geq=r=56:g=189:b=248:a='if(lte((X-32)^2+(Y-32)^2,900),255,0)'[ball];[bg][ball]overlay=x=608:y='608-abs(sin(PI*t/4))*450':shortest=1".to_string()
            } else {
                format!("testsrc2=size={width}x{height}:rate={fps}")
            };
            command.args(["-re", "-f", "lavfi", "-i", &source]);
            None
        };
        // Keep the user's directory out of FFmpeg's two-layer filter parser.
        // The generated ASCII basename needs no escaping; cwd is an OS path.
        command.current_dir(path.parent().unwrap());
        let escaped = path.file_name().unwrap().to_str().unwrap();
        let reload = (fps / 2).max(1);
        let font = crate::fonts::overlay_path()?;
        let filter = format!(
            "scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1,drawtext=fontfile='{font}':textfile='{escaped}':reload={reload}:expansion=none:fontsize=18:fontcolor=white:x=16:y=16:shadowx=1:shadowy=1"
        );
        if let Some(source) = desktop_source {
            command.args(["-filter_complex", &format!("{source}{filter}")]);
        } else {
            command.args(["-vf", &filter]);
        }
        command.args(["-an", "-c:v", encoder]);
        if encoder == "h264_nvenc" {
            command.args([
                "-preset",
                "p1",
                "-tune",
                "ull",
                "-zerolatency",
                "1",
                "-delay",
                "0",
                "-rc-lookahead",
                "0",
                "-rc",
                "cbr",
                "-aud",
                "1",
            ]);
        } else {
            command.args([
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-x264-params",
                "aud=1:repeat-headers=1:scenecut=0",
            ]);
        }
        let bitrate = if height >= 1080 { "10M" } else { "5M" };
        let buffer = if height >= 1080 { "1M" } else { "500k" };
        command.args(["-b:v", bitrate, "-maxrate", bitrate, "-bufsize", buffer]);
        command.args([
            "-pix_fmt",
            "yuv420p",
            "-profile:v",
            "main",
            "-g",
            &(fps / 2).max(1).to_string(),
            "-bf",
            "0",
            "-r",
            &fps.to_string(),
            "-fps_mode",
            "cfr",
            "-flush_packets",
            "1",
            "-f",
            "h264",
            "pipe:1",
        ]);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(error_file))
            .kill_on_drop(true);
        command.creation_flags(0x08000000);
        let mut child = command
            .spawn()
            .map_err(|_| crate::tr!("영상 인코더 실행 실패"))?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or(crate::tr!("영상 인코더 출력 누락"))?;
        // Support the explicit +/-1.5 s sync adjustment at every FPS.
        let (tx, frames) = mpsc::channel((fps * 2) as usize);
        let task = tokio::spawn(async move {
            let result = async {
                let mut parser = Parser::default();
                let mut buf = vec![0; 16384];
                loop {
                    let n = timeout(Duration::from_secs(5), stdout.read(&mut buf))
                        .await
                        .map_err(|_| crate::tr!("영상 인코더 응답 시간 초과"))?
                        .map_err(|_| crate::tr!("영상 인코더 출력 오류"))?;
                    for frame in parser.feed(&buf[..n], n == 0)? {
                        // Do not back up the encoder pipe. A source-index gap
                        // makes the sender wait for a fresh IDR before resuming.
                        match tx.try_send(Ok(frame)) {
                            Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => {}
                            Err(mpsc::error::TrySendError::Closed(_)) => return Ok(()),
                        }
                    }
                    if n == 0 {
                        let status = child
                            .wait()
                            .await
                            .map_err(|_| crate::tr!("영상 인코더 종료 오류"))?;
                        if !status.success() {
                            return Err(encoder_error(&error_path, status));
                        }
                        return Ok::<(), String>(());
                    }
                }
            }
            .await;
            if let Err(error) = result {
                let _ = tx.send(Err(error)).await;
            }
            let _ = child.kill().await;
        });
        Ok(Self {
            frames,
            task,
            overlay_path: path,
            encoder,
            fallback: None,
        })
    }
}
pub fn codec_packet(config: &[u8], timestamp: u64, width: u32, height: u32) -> Vec<u8> {
    let mut header = vec![0; 128];
    header[..4].copy_from_slice(&(config.len() as u32).to_le_bytes());
    header[4..8].copy_from_slice(&[1, 0, 22, 1]);
    header[8..16].copy_from_slice(&timestamp.to_le_bytes());
    for offset in [16, 40, 56] {
        header[offset..offset + 4].copy_from_slice(&(width as f32).to_le_bytes());
        header[offset + 4..offset + 8].copy_from_slice(&(height as f32).to_le_bytes());
    }
    header.extend(config);
    header
}
pub fn frame_packet(
    frame: &Frame,
    timestamp: u64,
    key: &[u8; 32],
    counter: u64,
) -> Result<Vec<u8>, String> {
    let mut payload = Vec::with_capacity(frame.nals.iter().map(|n| n.len() + 4).sum());
    for nal in &frame.nals {
        payload.extend((nal.len() as u32).to_be_bytes());
        payload.extend(nal)
    }
    let mut header = vec![0; 128];
    header[..4].copy_from_slice(&((payload.len() + 16) as u32).to_le_bytes());
    if frame.nals.iter().any(|n| n[0] & 31 == 5) {
        header[5] = 16
    }
    header[8..16].copy_from_slice(&timestamp.to_le_bytes());
    let encrypted = crypto::encrypt(key, &crypto::counter_nonce(counter), &payload, &header)?;
    header.extend(encrypted);
    Ok(header)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "runs verified FFmpeg on synthetic video in special-character directories"]
    async fn ffmpeg_accepts_windows_profile_path_characters() {
        let root = std::env::temp_dir().join(format!("airwind-path-test-{}", uuid::Uuid::new_v4()));
        for name in [
            "plain",
            "with space",
            "한글",
            "O'Brien",
            "comma,name",
            "[brackets];=value",
        ] {
            let directory = root.join(name);
            std::fs::create_dir_all(&directory).unwrap();
            let path = directory.join(format!("overlay-{}.txt", uuid::Uuid::new_v4()));
            let mut capture = Capture::spawn_at(None, 720, 15, false, "libx264", path)
                .await
                .unwrap();
            let first = timeout(Duration::from_secs(8), capture.frames.recv())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert!(!first.config.is_empty(), "{name}");
            assert!(first.keyframe(), "{name}");
            drop(capture);
        }
        // Give aborted encoder tasks a chance to release their cwd before cleanup.
        tokio::time::sleep(Duration::from_millis(200)).await;
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn dropped_prediction_frames_resume_only_at_fresh_idr() {
        let mut r = Recovery::default();
        assert!(r.accept(true, false, false));
        assert!(!r.accept(false, false, true));
        assert!(!r.accept(true, false, true));
        assert!(!r.accept(false, false, false));
        assert!(r.accept(true, false, false));
        assert!(!r.accept(false, true, false));
        assert!(r.accept(true, true, false));
    }
    #[test]
    fn every_start_code_split_produces_the_same_frames() {
        let stream = [
            0, 0, 0, 1, 9, 0, 0, 0, 1, 7, 100, 0, 40, 0, 0, 1, 8, 1, 0, 0, 1, 5, 2, 3, 0, 0, 0, 1,
            9, 0, 0, 1, 1, 7, 0, 0, 0, 1, 9, 0, 0, 1, 1, 8,
        ];
        let expected = Parser::default().feed(&stream, true).unwrap();
        for split in 0..=stream.len() {
            let mut parser = Parser::default();
            let mut frames = parser.feed(&stream[..split], false).unwrap();
            frames.extend(parser.feed(&stream[split..], true).unwrap());
            assert_eq!(frames.len(), expected.len(), "split {split}");
            for (actual, expected) in frames.iter().zip(&expected) {
                assert_eq!(actual.nals, expected.nals, "split {split}");
                assert_eq!(actual.config, expected.config);
                assert_eq!(actual.index, expected.index);
            }
        }
    }
    #[tokio::test]
    #[ignore = "runs installed FFmpeg with a synthetic pattern; no TV or desktop capture"]
    async fn ffmpeg_hardware_and_software_emit_decodable_frames() {
        use tokio::io::AsyncWriteExt;
        for encoder in ["h264_nvenc", "libx264"] {
            let mut capture = Capture::spawn(None, 720, 30, false, encoder).await.unwrap();
            let mut stream = Vec::new();
            let mut idrs = 0;
            for index in 0..31 {
                let frame = timeout(Duration::from_secs(8), capture.frames.recv())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                assert_eq!(frame.index, index);
                if index == 0 {
                    let sps_len = u16::from_be_bytes([frame.config[6], frame.config[7]]) as usize;
                    stream.extend([0, 0, 0, 1]);
                    stream.extend(&frame.config[8..8 + sps_len]);
                    let p = 9 + sps_len;
                    let pps_len =
                        u16::from_be_bytes([frame.config[p], frame.config[p + 1]]) as usize;
                    stream.extend([0, 0, 0, 1]);
                    stream.extend(&frame.config[p + 2..p + 2 + pps_len]);
                }
                idrs += usize::from(frame.keyframe());
                for nal in frame.nals {
                    stream.extend([0, 0, 0, 1]);
                    stream.extend(nal);
                }
            }
            assert!(idrs >= 3, "{encoder}: missing half-second recovery IDRs");
            drop(capture);
            let mut command = Command::new(ffmpeg().unwrap());
            command
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-xerror",
                    "-f",
                    "h264",
                    "-i",
                    "pipe:0",
                    "-f",
                    "null",
                    "-",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .creation_flags(0x08000000);
            let mut child = command.spawn().unwrap();
            let mut stdin = child.stdin.take().unwrap();
            let writer = tokio::spawn(async move {
                stdin.write_all(&stream).await.unwrap();
            });
            let output = timeout(Duration::from_secs(10), child.wait_with_output())
                .await
                .unwrap()
                .unwrap();
            writer.await.unwrap();
            assert!(
                output.status.success(),
                "{encoder}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
    #[test]
    fn overlay_updates_replace_complete_nonempty_files() {
        let path =
            std::env::temp_dir().join(format!("airwind-overlay-{}.txt", uuid::Uuid::new_v4()));
        write_overlay(&path, "상태 표시").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "상태 표시");
        write_overlay(&path, "").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), " ");
        write_overlay(&path, "새 상태\n60FPS").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "새 상태\n60FPS");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn fragmented_access_units() {
        let stream = [
            0, 0, 0, 1, 9, 0, 0, 0, 1, 7, 100, 0, 40, 0, 0, 1, 8, 1, 0, 0, 1, 5, 2, 3, 0, 0, 0, 1,
            9, 0, 0, 1, 1, 7,
        ];
        let mut p = Parser::default();
        let mut frames = Vec::new();
        for chunk in stream.chunks(2) {
            frames.extend(p.feed(chunk, false).unwrap());
        }
        frames.extend(p.feed(&[], true).unwrap());
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].nals[0][0], 5);
        assert_eq!(frames[1].nals[0][0], 1);
        assert_eq!(frames[0].config, frames[1].config);
    }
}
