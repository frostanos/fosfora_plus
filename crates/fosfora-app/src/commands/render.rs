//! Render workspace commands: the file dialogs, the scene source, and
//! starting or cancelling the offline full-length render. The encode
//! settings are the recording ones — the same `RecordingConfig` in the
//! same file — so the panel sends [`RecordingSetting`] directly and only
//! the four render-specific actions live here.

use std::path::PathBuf;
use std::time::Instant;

use crossbeam_channel::TryRecvError;

use super::UiCommand;
use crate::app::App;

#[cfg(feature = "analyze")]
use crate::scene::types::{SceneCue, SceneSet};
#[cfg(feature = "analyze")]
use anyhow::{Context, Result};

/// Which file dialog the render workspace is waiting for an answer to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderDialog {
    Song,
    Out,
    SceneDir,
}

/// Where a render takes its visuals from.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderSource {
    /// A named preset from the store, exported to a temporary scene.
    Preset(usize),
    /// A scene directory picked with the folder dialog.
    SceneDir(PathBuf),
}

impl Default for RenderSource {
    fn default() -> Self {
        Self::Preset(0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RenderCommand {
    /// Open the audio-file dialog.
    PickSong,
    /// Open the output-file dialog.
    PickOut,
    /// Open the scene-directory dialog.
    PickSceneDir,
    /// Render from the preset at this index instead of a scene directory.
    PickPreset(usize),
    /// Start the render with the current choices.
    Start,
    /// Cancel the running render.
    Cancel,
}

impl From<RenderCommand> for UiCommand {
    fn from(c: RenderCommand) -> Self {
        UiCommand::Render(c)
    }
}

pub(super) fn apply(app: &mut App, command: RenderCommand) {
    match command {
        RenderCommand::PickSong => open_dialog(app, RenderDialog::Song),
        RenderCommand::PickOut => open_dialog(app, RenderDialog::Out),
        RenderCommand::PickSceneDir => open_dialog(app, RenderDialog::SceneDir),
        RenderCommand::PickPreset(i) => app.render_source = RenderSource::Preset(i),
        RenderCommand::Start => start(app),
        RenderCommand::Cancel =>
        {
            #[cfg(feature = "analyze")]
            if let Some(h) = &app.render_handle {
                h.cancel();
            }
        }
    }
}

/// Open one file dialog on a thread of its own, like the obstacle dialog:
/// the app keeps polling [`App::poll_render_dialogs`] for the answer.
fn open_dialog(app: &mut App, kind: RenderDialog) {
    if app.render_dialog.is_some() {
        return;
    }
    let ext = app.recording.config.container.extension().to_string();
    let (tx, rx) = crossbeam_channel::bounded::<PathBuf>(1);
    let spawned = std::thread::Builder::new()
        .name(
            match kind {
                RenderDialog::Song => "render-song-dialog",
                RenderDialog::Out => "render-out-dialog",
                RenderDialog::SceneDir => "render-scenedir-dialog",
            }
            .into(),
        )
        .spawn(move || {
            let dialog = rfd::FileDialog::new();
            let picked = match kind {
                RenderDialog::Song => dialog
                    .add_filter("Audio", &["mp3", "wav", "flac", "ogg", "m4a", "aac"])
                    .pick_file(),
                RenderDialog::Out => dialog
                    .set_file_name(format!("fosfora-render.{ext}"))
                    .add_filter("Video", &["mp4", "mkv"])
                    .save_file(),
                RenderDialog::SceneDir => dialog.pick_folder(),
            };
            if let Some(path) = picked {
                let _ = tx.send(path);
            }
        });
    match spawned {
        Ok(_) => app.render_dialog = Some((kind, rx)),
        Err(e) => log::error!("Failed to spawn the render dialog thread: {e}"),
    }
}

impl App {
    /// Use the render dialog's answer, if it has one. A cancelled dialog is
    /// dropped like the obstacle dialog's.
    pub fn poll_render_dialogs(&mut self) {
        let Some((kind, rx)) = &self.render_dialog else {
            return;
        };
        let kind = *kind;
        let picked = match rx.try_recv() {
            Ok(path) => Some(path),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
        };
        self.render_dialog = None;
        let Some(path) = picked else {
            return;
        };
        match kind {
            RenderDialog::Song => self.render_song = Some(path),
            RenderDialog::Out => self.render_out = Some(path),
            RenderDialog::SceneDir => self.render_source = RenderSource::SceneDir(path),
        }
    }
}

/// Validate the choices, export the scene and hand the work to the render
/// thread. Everything that can go wrong surfaces in the status bar.
#[cfg(feature = "analyze")]
fn start(app: &mut App) {
    use crate::headless::video::{VideoRenderArgs, spawn};

    let Some(song) = app.render_song.clone() else {
        app.status_error = Some(("Pick a song file first.".into(), Instant::now()));
        return;
    };
    let Some(out) = app.render_out.clone() else {
        app.status_error = Some(("Pick an output file first.".into(), Instant::now()));
        return;
    };
    let config = app.recording.config.clone();
    let (win_w, win_h) = app.render_size();
    let (width, height) = config.resolution.dimensions(win_w, win_h);
    let scene_dir = match &app.render_source {
        RenderSource::SceneDir(dir) => dir.clone(),
        RenderSource::Preset(i) => {
            let Some((name, preset)) = app.preset_store.presets.get(*i) else {
                app.status_error = Some((
                    "The selected preset no longer exists.".into(),
                    Instant::now(),
                ));
                return;
            };
            match export_preset_scene(name, preset) {
                Ok(dir) => dir,
                Err(e) => {
                    app.status_error = Some((format!("Scene export failed: {e}"), Instant::now()));
                    return;
                }
            }
        }
    };
    let args = VideoRenderArgs {
        scene_dir,
        song,
        out_path: out.with_extension(config.container.extension()),
        width,
        height,
        fps: config.fps,
        quality: app.settings.particle_quality,
        config,
    };
    match spawn(args) {
        Ok(handle) => app.render_handle = Some(handle),
        Err(e) => app.status_error = Some((format!("Render failed to start: {e}"), Instant::now())),
    }
}

/// Without the analyze feature there is no decoder to drive; say so instead
/// of failing obscurely.
#[cfg(not(feature = "analyze"))]
fn start(app: &mut App) {
    app.status_error = Some((
        "The Render workspace needs a build with the analyze feature.".into(),
        Instant::now(),
    ));
}

/// Write one preset out as a scene directory: the preset file plus a
/// single-cue `_scene.json`, the layout `load_scene_dir` expects. The file
/// stem becomes the preset name, so the cue uses the same string. The
/// directory is left for the OS to clean up.
#[cfg(feature = "analyze")]
fn export_preset_scene(name: &str, preset: &crate::preset::Preset) -> Result<PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .context("the clock")?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("fosfora-render-{nanos}"));
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = stem.trim();
    if stem.is_empty() {
        anyhow::bail!("the preset name is not usable as a file name");
    }
    std::fs::write(
        dir.join(format!("{stem}.json")),
        serde_json::to_string_pretty(preset).context("serialising the preset")?,
    )?;
    let mut scene = SceneSet::new(stem);
    scene.cues.push(SceneCue::new(stem));
    std::fs::write(
        dir.join("_scene.json"),
        serde_json::to_string_pretty(&scene).context("serialising the scene")?,
    )?;
    Ok(dir)
}
