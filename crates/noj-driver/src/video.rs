//! Optional on-failure video recording via local `ffmpeg` on `PATH` (OP-5 = B1).
//! Never bundles an encoder binary and never downloads anything.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// ~2 minutes at 5 fps; caps RAM usage during long runs.
pub const MAX_VIDEO_FRAMES: usize = 600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegStatus {
    pub available: bool,
    pub path: Option<String>,
    pub version: Option<String>,
}

/// Bounded ring buffer of JPEG screencast frames.
#[derive(Default)]
pub struct VideoFrameBuffer {
    frames: VecDeque<Vec<u8>>,
    cap: usize,
}

impl VideoFrameBuffer {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            frames: VecDeque::new(),
            cap: cap.max(1),
        }
    }

    pub fn push(&mut self, frame: Vec<u8>) {
        if self.cap == 0 {
            self.cap = MAX_VIDEO_FRAMES;
        }
        if self.frames.len() >= self.cap {
            self.frames.pop_front();
        }
        self.frames.push_back(frame);
    }

    pub fn clear(&mut self) {
        self.frames.clear();
    }

    pub fn drain(&mut self) -> Vec<Vec<u8>> {
        self.frames.drain(..).collect()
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
pub fn encode_frames_to_mp4(frames_jpeg: &[Vec<u8>], fps: u32, dest: &Path) -> Result<(), String> {
    if frames_jpeg.is_empty() {
        return Err("no video frames captured".to_owned());
    }
    let fps = fps.clamp(1, 30);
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
    fn frame_buffer_caps_and_drops_oldest() {
        let mut buf = VideoFrameBuffer::with_capacity(3);
        buf.push(vec![1]);
        buf.push(vec![2]);
        buf.push(vec![3]);
        buf.push(vec![4]);
        assert_eq!(buf.len(), 3);
        assert_eq!(buf.drain(), vec![vec![2], vec![3], vec![4]]);
        assert!(buf.is_empty());
    }

    #[test]
    fn encode_rejects_empty_frames() {
        let dir = tempfile::tempdir().unwrap();
        let err = encode_frames_to_mp4(&[], 5, &dir.path().join("out.mp4")).unwrap_err();
        assert!(err.contains("no video frames"));
    }
}
