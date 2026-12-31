//! Offline full-length video render: one song plus one scene directory in,
//! one encoded video out. The `driver` (`--render-scene`) renders scheduled
//! stills and clip windows; this renders every hop of the song into a single
//! ffmpeg pipe at a fixed frame rate, reusing the live recorder's encoder
//! selection (codec, hardware preference, quality) and the headless scene
//! renderer's frame loop. The Render workspace spawns this and polls the
//! handle for progress, errors and the output path.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use anyhow::{Context, Result, bail};

use crate::analyze;
use crate::audio::ANALYSIS_HOP;
use crate::gpu::audio_textures::WAVEFORM_PEEK;
use crate::headless::load::load_scene_dir;
use crate::headless::scene_renderer::SceneRenderer;
use crate::recording::encoder::probe_encoders;
use crate::recording::types::{Container, RecordingConfig};
use crate::settings::ParticleQuality;

/// What a render needs; the Render workspace collects it from the UI.
pub struct VideoRenderArgs {
    pub scene_dir: PathBuf,
    pub song: PathBuf,
    pub out_path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub quality: ParticleQuality,
    /// Codec, container, hardware preference and quality (CRF) for the encode.
    pub config: RecordingConfig,
}

/// Coarse state of a [`VideoRenderHandle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderState {
    Running,
    Complete,
    Error,
    Cancelled,
}

/// Live state of a running (or finished) render, shared between the render
/// thread and the UI. Clone it freely; every field is atomic or mutexed.
#[derive(Clone)]
pub struct VideoRenderHandle {
    /// 0 running, 1 complete, 2 error, 3 cancelled.
    state: Arc<AtomicU8>,
    progress_hops: Arc<AtomicU64>,
    total_hops: Arc<AtomicU64>,
    frames_encoded: Arc<AtomicU64>,
    error: Arc<Mutex<Option<String>>>,
    output: Arc<Mutex<Option<PathBuf>>>,
    cancel: Arc<AtomicBool>,
}

impl VideoRenderHandle {
    fn new() -> Self {
        Self {
            state: Arc::new(AtomicU8::new(0)),
            progress_hops: Arc::new(AtomicU64::new(0)),
            total_hops: Arc::new(AtomicU64::new(0)),
            frames_encoded: Arc::new(AtomicU64::new(0)),
            error: Arc::new(Mutex::new(None)),
            output: Arc::new(Mutex::new(None)),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn state(&self) -> RenderState {
        match self.state.load(Ordering::Acquire) {
            1 => RenderState::Complete,
            2 => RenderState::Error,
            3 => RenderState::Cancelled,
            _ => RenderState::Running,
        }
    }

    /// Fraction of the song rendered so far, 0.0..=1.0.
    pub fn progress(&self) -> f32 {
        let total = self.total_hops.load(Ordering::Relaxed);
        if total == 0 {
            return 0.0;
        }
        let done = self.progress_hops.load(Ordering::Relaxed) as f32;
        (done / total as f32).clamp(0.0, 1.0)
    }

    pub fn frames_encoded(&self) -> u64 {
        self.frames_encoded.load(Ordering::Relaxed)
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|e| e.clone())
    }

    pub fn output(&self) -> Option<PathBuf> {
        self.output.lock().ok().and_then(|o| o.clone())
    }

    /// Ask the render to stop; the partial output file is removed.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Hops between captured frames. The render steps every hop (feedback and
/// particle state must evolve continuously) but only feeds the encoder every
/// `stride`-th hop, so the pipe carries roughly `fps` frames per second
/// whatever the hop rate is; ffmpeg resamples the cadence to the output rate.
fn capture_stride(hop_hz: f64, fps: u32) -> usize {
    let fps = fps.max(1) as f64;
    ((hop_hz / fps).round() as usize).max(1)
}

/// Spawn the render on its own thread. Validation that needs no GPU runs on
/// the calling thread so the UI can surface the error inline; everything else
/// reports through the handle.
pub fn spawn(args: VideoRenderArgs) -> Result<VideoRenderHandle> {
    if !args.song.is_file() {
        bail!("song file not found: {}", args.song.display());
    }
    if !args.scene_dir.is_dir() {
        bail!("scene directory not found: {}", args.scene_dir.display());
    }
    if let Some(parent) = args.out_path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
    }
    let info = probe_encoders();
    if !info.ffmpeg_found {
        bail!("ffmpeg not found on PATH");
    }
    if info
        .pick_encoder(args.config.codec, args.config.use_hw_encoder)
        .is_none()
    {
        bail!(
            "no encoder available for {} on this system",
            args.config.codec.display_name()
        );
    }

    let handle = VideoRenderHandle::new();
    let h = handle.clone();
    std::thread::Builder::new()
        .name("video-render".into())
        .spawn(move || {
            let result = run(&args, &h);
            match result {
                Ok(path) => {
                    *h.output.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
                    h.state.store(1, Ordering::Release);
                }
                Err(e) => {
                    *h.error.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("{e:#}"));
                    let state = if h.cancel.load(Ordering::Relaxed) {
                        3
                    } else {
                        2
                    };
                    h.state.store(state, Ordering::Release);
                }
            }
        })
        .context("spawning the render thread")?;
    Ok(handle)
}

fn run(args: &VideoRenderArgs, h: &VideoRenderHandle) -> Result<PathBuf> {
    // ---- decode + totals ----
    let audio = analyze::decode::decode_file(&args.song).context("decoding the song")?;
    let total_hops = audio.frames() / ANALYSIS_HOP;
    if total_hops == 0 {
        bail!("song too short to render");
    }
    h.total_hops.store(total_hops as u64, Ordering::Relaxed);

    // ---- encoder selection (same knobs as the live recorder) ----
    let info = probe_encoders();
    let encoder = info
        .pick_encoder(args.config.codec, args.config.use_hw_encoder)
        .ok_or_else(|| anyhow::anyhow!("no encoder available"))?;

    // ---- renderer ----
    let (device, queue, _adapter) = crate::headless::gpu::create()?;
    let mut sr = SceneRenderer::new(
        device,
        queue,
        args.width,
        args.height,
        args.quality,
        args.scene_dir.clone(),
    )?;
    let loaded = load_scene_dir(&args.scene_dir)?;
    sr.install_scene(loaded);

    // ---- capture cadence + ffmpeg pipe ----
    let sample_rate = audio.sample_rate;
    let hop_hz = sample_rate as f64 / ANALYSIS_HOP as f64;
    let stride = capture_stride(hop_hz, args.fps);
    let cadence = hop_hz / stride as f64;
    let mut enc = VideoPipe::spawn(encoder, args, cadence)?;

    // Mono fold of the whole song once, for the waveform peek (as in driver).
    let mono: Vec<f32> = audio
        .interleaved
        .chunks_exact(2)
        .map(|s| (s[0] + s[1]) * 0.5)
        .collect();
    let dt = ANALYSIS_HOP as f32 / sample_rate as f32;

    sr.start();
    let mut failed: Option<anyhow::Error> = None;
    analyze::drive_with(&audio, |hop, ts, out| {
        if failed.is_some() || h.cancel.load(Ordering::Relaxed) {
            return;
        }
        // Trailing samples up to this hop, as the live capture would supply.
        let end = (hop + 1) * ANALYSIS_HOP;
        let start = end.saturating_sub(WAVEFORM_PEEK);
        let peek = &mono[start.min(mono.len())..end.min(mono.len())];
        let capture = hop % stride == 0;
        sr.step(ts, dt, out, peek, capture);
        if capture {
            match sr.read_captured_frame() {
                Some(rgba) => {
                    if let Err(e) = enc.write_frame(&rgba) {
                        failed = Some(anyhow::anyhow!(e));
                    } else {
                        h.frames_encoded.fetch_add(1, Ordering::Relaxed);
                    }
                }
                // A hop that captured nothing would desync the pipe; treat it
                // like a write failure rather than silently dropping a frame.
                None => failed = Some(anyhow::anyhow!("captured frame missing at hop {hop}")),
            }
        }
        h.progress_hops.store(hop as u64 + 1, Ordering::Relaxed);
    });

    if let Some(e) = failed {
        enc.abort();
        return Err(e);
    }
    if h.cancel.load(Ordering::Relaxed) {
        enc.abort();
        bail!("render cancelled");
    }
    enc.finish()
}

/// The ffmpeg child process for one full-length render: raw RGBA frames on
/// stdin, the song muxed in as the audio track.
struct VideoPipe {
    child: Child,
    path: PathBuf,
}

impl VideoPipe {
    fn spawn(encoder: &str, args: &VideoRenderArgs, cadence: f64) -> Result<Self> {
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-y", "-hide_banner", "-loglevel", "error"]);
        // Input 0: raw RGBA frames at the capture cadence.
        cmd.args([
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{}x{}", args.width, args.height),
            "-r",
            &format!("{cadence:.6}"),
            "-i",
            "pipe:0",
        ]);
        // Input 1: the song itself, as the audio track.
        cmd.arg("-i").arg(&args.song);
        cmd.args(["-map", "0:v", "-map", "1:a", "-shortest"]);
        // Output rate and encode quality — the same knobs as live recording.
        cmd.args([
            "-r",
            &args.fps.to_string(),
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            encoder,
        ]);
        let preset = crate::recording::encoder::speed_preset(encoder, args.config.encode_speed);
        if encoder.contains("nvenc") {
            cmd.args([
                "-preset",
                preset,
                "-cq",
                &args.config.quality.to_string(),
                "-b:v",
                "0",
            ]);
        } else if encoder == "libx264" || encoder == "libx265" || encoder == "libsvtav1" {
            cmd.args(["-crf", &args.config.quality.to_string(), "-preset", preset]);
        }
        for arg in crate::recording::encoder::audio_args(
            args.config.audio_codec,
            args.config.audio_bitrate,
        ) {
            cmd.arg(arg);
        }
        if args.config.container == Container::Mp4 {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.arg(&args.out_path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let child = cmd.spawn().context("spawning ffmpeg — is it installed?")?;
        Ok(Self {
            child,
            path: args.out_path.clone(),
        })
    }

    fn write_frame(&mut self, rgba: &[u8]) -> Result<()> {
        self.child
            .stdin
            .as_mut()
            .context("ffmpeg stdin closed")?
            .write_all(rgba)
            .context("writing frame to ffmpeg")
    }

    /// Close the pipe and wait for ffmpeg; surface its stderr on failure.
    fn finish(mut self) -> Result<PathBuf> {
        drop(self.child.stdin.take());
        let status = self.child.wait().context("waiting for ffmpeg")?;
        if !status.success() {
            let mut err = String::new();
            if let Some(mut stderr) = self.child.stderr.take() {
                let _ = stderr.read_to_string(&mut err);
            }
            bail!("ffmpeg failed: {}", err.trim());
        }
        Ok(self.path)
    }

    /// Cancelled or failed: kill the pipe and remove the partial file.
    fn abort(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_stride_matches_the_frame_cadence() {
        // ~86 Hz hop rate (44.1 kHz / 512): every hop feeds the pipe at 60 fps
        // and ffmpeg resamples; 30 fps captures every third hop.
        assert_eq!(capture_stride(86.13, 60), 1);
        assert_eq!(capture_stride(86.13, 30), 3);
        assert_eq!(capture_stride(86.13, 24), 4);
        // Degenerate inputs never produce a zero stride.
        assert_eq!(capture_stride(0.0, 0), 1);
    }
}
