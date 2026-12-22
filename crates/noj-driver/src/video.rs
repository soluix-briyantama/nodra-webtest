//! Optional on-failure video recording via local `ffmpeg` on `PATH` (OP-5 = B1).
//! Never bundles an encoder binary and never downloads anything.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

/// Frame rate the screencast is sampled and encoded at.
pub const VIDEO_FPS: u32 = 5;
/// ~2 minutes at 5 fps; caps RAM usage during long runs.
pub const MAX_VIDEO_FRAMES: usize = 600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegStatus {
    pub available: bool,
    pub path: Option<String>,
    pub version: Option<String>,
}

/// Screencast JPEG frames by time slot (one per `1 / VIDEO_FPS` s), covering the last `cap` slots.
/// The browser sends frames only on change, so `drain` repeats each until the next one.
#[derive(Default)]
pub struct VideoFrameBuffer {
    frames: VecDeque<(usize, Vec<u8>)>,
    cap: usize,
    start: Option<Instant>,
}

impl VideoFrameBuffer {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            frames: VecDeque::new(),
            cap: cap.max(1),
            start: None,
        }
    }

    fn slot(&self, at: Instant) -> usize {
        let since = self
            .start
            .map_or_else(Default::default, |s| at.saturating_duration_since(s));
        usize::try_from(since.as_millis() * u128::from(VIDEO_FPS) / 1000).unwrap_or(usize::MAX)
    }

    pub fn push(&mut self, frame: Vec<u8>) {
        self.push_at(frame, Instant::now());
    }

    fn push_at(&mut self, frame: Vec<u8>, at: Instant) {
        if self.cap == 0 {
            self.cap = MAX_VIDEO_FRAMES;
        }
        self.start.get_or_insert(at);
        let slot = self.slot(at);
        match self.frames.back_mut() {
            Some(last) if last.0 == slot => last.1 = frame,
            _ => self.frames.push_back((slot, frame)),
        }
        // The front stays while it is still on screen inside the window.
        while self.frames.len() > 1 && self.frames[1].0 + self.cap <= slot + 1 {
            self.frames.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.frames.clear();
        self.start = None;
    }

    /// One frame per slot up to now, at most `cap`.
    pub fn drain(&mut self) -> Vec<Vec<u8>> {
        self.drain_at(Instant::now())
    }

    fn drain_at(&mut self, at: Instant) -> Vec<Vec<u8>> {
        let (Some(first), Some(last)) = (self.frames.front(), self.frames.back()) else {
            return Vec::new();
        };
        let end = self.slot(at).max(last.0);
        let from = first.0.max((end + 1).saturating_sub(self.cap));
        let out = (from..=end)
            .map(|s| {
                while self.frames.len() > 1 && self.frames[1].0 <= s {
                    self.frames.pop_front();
                }
                self.frames[0].1.clone()
            })
            .collect();
        self.clear();
        out
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
}

/// Probes `ffmpeg -version` on `PATH`. Never panics when absent.
pub fn detect_ffmpeg() -> FfmpegStatus {
    let mut cmd = Command::new("ffmpeg");
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    strip_secret_env(&mut cmd);
    match cmd.output() {
        Ok(out) if out.status.success() => {
            let first_line = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .map(|s| s.trim().to_owned());
            FfmpegStatus {
                available: true,
                path: Some("ffmpeg".to_owned()),
                version: first_line,
            }
        }
        _ => FfmpegStatus {
            available: false,
            path: None,
            version: None,
        },
    }
}

/// Encodes buffered JPEG frames into an H.264 MP4 at `dest` via local `ffmpeg`.
/// On failure no partial file is left at `dest`.
pub fn encode_frames_to_mp4(frames_jpeg: &[Vec<u8>], fps: u32, dest: &Path) -> Result<(), String> {
    run_ffmpeg(frames_jpeg, fps, dest).inspect_err(|_| {
        let _ = std::fs::remove_file(dest);
    })
}

fn run_ffmpeg(frames_jpeg: &[Vec<u8>], fps: u32, dest: &Path) -> Result<(), String> {
    if frames_jpeg.is_empty() {
        return Err("no video frames captured".to_owned());
    }
    let fps = fps.clamp(1, 30);
    // yuv420p needs even dimensions; headed viewports are often odd. Fit every frame into the
    // first one's size, since a tab switch can change the resolution mid-stream.
    let filter = match jpeg_size(&frames_jpeg[0]) {
        Some((w, h)) => {
            let (w, h) = (w + w % 2, h + h % 2);
            format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2")
        }
        None => "pad=ceil(iw/2)*2:ceil(ih/2)*2".to_owned(),
    };
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-y",
        "-f",
        "image2pipe",
        "-vcodec",
        "mjpeg",
        "-framerate",
        &fps.to_string(),
        "-i",
        "-",
        "-vf",
        &filter,
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
    ])
    .arg(dest)
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    strip_secret_env(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to launch ffmpeg: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        for frame in frames_jpeg {
            if let Err(e) = stdin.write_all(frame) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("failed writing video frame to ffmpeg: {e}"));
            }
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("failed waiting for ffmpeg: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "ffmpeg exited with {}: {}",
            output.status,
            stderr.lines().last().unwrap_or("unknown error")
        ));
    }
    Ok(())
}

/// Width and height from a JPEG's start-of-frame marker.
fn jpeg_size(data: &[u8]) -> Option<(u32, u32)> {
    let be = |i: usize| Some(u16::from_be_bytes([*data.get(i)?, *data.get(i + 1)?]));
    let mut i = 2;
    while *data.get(i)? == 0xFF {
        if (0xC0..=0xC3).contains(data.get(i + 1)?) {
            return Some((be(i + 7)?.into(), be(i + 5)?.into()));
        }
        i += 2 + usize::from(be(i + 2)?);
    }
    None
}

fn strip_secret_env(cmd: &mut Command) {
    for (k, _) in std::env::vars() {
        if k.starts_with("NOJ_TEST_SECRET_") {
            cmd.env_remove(&k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_ffmpeg_never_panics() {
        let status = detect_ffmpeg();
        if status.available {
            assert!(status.version.is_some());
        } else {
            assert!(status.path.is_none());
        }
    }

    #[test]
    fn frame_buffer_samples_by_time_and_caps() {
        let t = Instant::now();
        let ms = |n| t + std::time::Duration::from_millis(n);
        for (cap, want) in [(10, vec![2, 2, 2, 3, 3, 3]), (3, vec![3, 3, 3])] {
            let mut buf = VideoFrameBuffer::with_capacity(cap);
            buf.push_at(vec![1], ms(0));
            buf.push_at(vec![2], ms(100));
            buf.push_at(vec![3], ms(600));
            let got: Vec<u8> = buf.drain_at(ms(1000)).iter().map(|f| f[0]).collect();
            assert_eq!(got, want);
            assert!(buf.is_empty());
        }
    }

    #[test]
    fn jpeg_size_reads_the_frame_header() {
        let jpeg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0, 2, 0xFF, 0xC0, 0, 11, 8, 0, 3, 0, 5, 1,
        ];
        assert_eq!(jpeg_size(&jpeg), Some((5, 3)));
        assert_eq!(jpeg_size(b"not a jpeg"), None);
    }

    #[test]
    fn encode_accepts_odd_dimensions() {
        if !detect_ffmpeg().available {
            return;
        }
        let jpeg = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "color=s=929x1037"])
            .args(["-frames:v", "1", "-f", "mjpeg", "-"])
            .output()
            .unwrap()
            .stdout;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out.mp4");
        encode_frames_to_mp4(&[jpeg], 5, &dest).unwrap();
        assert!(std::fs::metadata(&dest).unwrap().len() > 0);
    }

    #[test]
    fn encode_failure_leaves_no_file() {
        if !detect_ffmpeg().available {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out.mp4");
        encode_frames_to_mp4(&[b"not a jpeg".to_vec()], 5, &dest).unwrap_err();
        assert!(!dest.exists());
    }

    #[test]
    fn encode_rejects_empty_frames() {
        let dir = tempfile::tempdir().unwrap();
        let err = encode_frames_to_mp4(&[], 5, &dir.path().join("out.mp4")).unwrap_err();
        assert!(err.contains("no video frames"));
    }
}
