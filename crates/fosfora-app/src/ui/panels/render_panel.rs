//! The Render workspace panel: scene source, song, output file, the
//! recording settings, and the render button with its progress. All state
//! arrives as a [`RenderInfo`] snapshot built each frame; every control
//! sends a command.

use std::path::{Path, PathBuf};

use egui::RichText;

use crate::commands::{RecordingSetting, RenderCommand, RenderSource, send};
use crate::gpu::types::OutputResolution;
use crate::recording::types::{AudioCodec, Container, EncodeSpeed, RecordingConfig, VideoCodec};
use crate::ui::theme::tokens::SMALL_SIZE;
use crate::ui::widgets;

/// Coarse state of the offline render, mapped from the backend handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderState {
    /// Nothing has been rendered yet, or the last run ended and the panel
    /// is back to its starting look.
    #[default]
    Idle,
    Running,
    Complete,
    Error,
    Cancelled,
}

/// Everything the render panel draws, rebuilt each frame from the app.
#[derive(Clone, Default)]
pub struct RenderInfo {
    pub song: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub source: RenderSource,
    /// The preset names, in store order.
    pub presets: Vec<String>,
    pub config: RecordingConfig,
    pub state: RenderState,
    /// 0.0..=1.0 while running.
    pub progress: f32,
    pub frames: u64,
    pub error: Option<String>,
    pub output: Option<PathBuf>,
}

/// The file name of a path, or the whole path when it has no file name.
fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

pub fn draw_render_panel(ui: &mut egui::Ui, info: &RenderInfo) {
    widgets::section(ui, "v2_render_source", "Source", None, true, |ui| {
        let selected = match &info.source {
            RenderSource::Preset(i) => info.presets.get(*i).map(|s| s.as_str()).unwrap_or("—"),
            RenderSource::SceneDir(_) => "—",
        };
        let mut picked = None;
        let combo = egui::ComboBox::from_id_salt("v2_render_preset")
            .selected_text(RichText::new(format!("Preset: {selected}")).size(SMALL_SIZE))
            .show_ui(ui, |ui| {
                for (i, name) in info.presets.iter().enumerate() {
                    let is_sel = matches!(&info.source, RenderSource::Preset(j) if *j == i);
                    if ui
                        .selectable_label(is_sel, RichText::new(name.as_str()).size(SMALL_SIZE))
                        .clicked()
                    {
                        picked = Some(i);
                    }
                }
            });
        if let Some(i) = picked {
            send(ui.ctx(), RenderCommand::PickPreset(i));
        }
        // Alt+scroll cycles the preset list without opening the popup.
        let mut sel = match &info.source {
            RenderSource::Preset(i) => *i,
            _ => 0,
        };
        if widgets::alt_scroll_combo(ui, combo.response.rect, info.presets.len(), &mut sel) {
            send(ui.ctx(), RenderCommand::PickPreset(sel));
        }
        if ui
            .button(RichText::new("Scene directory…").size(SMALL_SIZE))
            .on_hover_text("Render from a scene directory instead of a preset")
            .clicked()
        {
            send(ui.ctx(), RenderCommand::PickSceneDir);
        }
        if let RenderSource::SceneDir(dir) = &info.source {
            ui.label(
                RichText::new(format!("Using: {}", name_of(dir)))
                    .size(SMALL_SIZE)
                    .weak(),
            );
        }
    });

    widgets::section(ui, "v2_render_song", "Song", None, true, |ui| {
        if ui
            .button(RichText::new("Choose audio…").size(SMALL_SIZE))
            .clicked()
        {
            send(ui.ctx(), RenderCommand::PickSong);
        }
        match &info.song {
            Some(p) => {
                ui.label(RichText::new(name_of(p)).size(SMALL_SIZE));
            }
            None => {
                ui.label(RichText::new("No song chosen").size(SMALL_SIZE).weak());
            }
        }
    });

    widgets::section(ui, "v2_render_out", "Output file", None, true, |ui| {
        if ui
            .button(RichText::new("Choose file…").size(SMALL_SIZE))
            .clicked()
        {
            send(ui.ctx(), RenderCommand::PickOut);
        }
        match &info.out {
            Some(p) => {
                ui.label(RichText::new(name_of(p)).size(SMALL_SIZE));
            }
            None => {
                ui.label(
                    RichText::new("No output file chosen")
                        .size(SMALL_SIZE)
                        .weak(),
                );
            }
        }
    });

    widgets::section(
        ui,
        "v2_render_settings",
        "Settings",
        Some("shared with recording"),
        true,
        |ui| settings_rows(ui, &info.config),
    );

    widgets::section(ui, "v2_render_go", "Render", None, true, |ui| {
        let busy = info.state == RenderState::Running;
        let ready = info.song.is_some() && info.out.is_some();
        ui.horizontal(|ui| {
            let enabled = !busy && ready;
            let label = if busy { "Rendering…" } else { "Render video" };
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(RichText::new(label).size(SMALL_SIZE)),
                )
                .clicked()
            {
                send(ui.ctx(), RenderCommand::Start);
            }
            if busy
                && ui
                    .button(RichText::new("Cancel").size(SMALL_SIZE))
                    .clicked()
            {
                send(ui.ctx(), RenderCommand::Cancel);
            }
        });
        match info.state {
            RenderState::Running => {
                ui.add(egui::ProgressBar::new(info.progress.clamp(0.0, 1.0)).desired_width(240.0));
                ui.label(
                    RichText::new(format!("{} frames encoded", info.frames))
                        .size(SMALL_SIZE)
                        .weak(),
                );
            }
            RenderState::Complete => {
                if let Some(out) = &info.output {
                    ui.label(RichText::new(format!("Done: {}", name_of(out))).size(SMALL_SIZE));
                }
            }
            RenderState::Error => {
                if let Some(e) = &info.error {
                    ui.label(
                        RichText::new(format!("Failed: {e}"))
                            .size(SMALL_SIZE)
                            .strong(),
                    );
                }
            }
            RenderState::Cancelled => {
                ui.label(RichText::new("Cancelled.").size(SMALL_SIZE).weak());
            }
            RenderState::Idle => {
                if !ready {
                    ui.label(
                        RichText::new("Pick a song and an output file first.")
                            .size(SMALL_SIZE)
                            .weak(),
                    );
                }
            }
        }
    });
}

/// The encode settings, the same widgets the recording settings use, so a
/// render comes out like the recording would have.
fn settings_rows(ui: &mut egui::Ui, config: &RecordingConfig) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Codec").size(SMALL_SIZE));
        let mut picked = None;
        let combo = egui::ComboBox::from_id_salt("v2_render_codec")
            .selected_text(RichText::new(config.codec.display_name()).size(SMALL_SIZE))
            .show_ui(ui, |ui| {
                for c in VideoCodec::ALL {
                    if ui
                        .selectable_label(
                            *c == config.codec,
                            RichText::new(c.display_name()).size(SMALL_SIZE),
                        )
                        .clicked()
                    {
                        picked = Some(*c);
                    }
                }
            });
        if let Some(c) = picked {
            send(ui.ctx(), RecordingSetting::Codec(c));
        }
        // Alt+scroll cycles the codec list.
        let all = VideoCodec::ALL;
        let mut sel = all.iter().position(|c| *c == config.codec).unwrap_or(0);
        if widgets::alt_scroll_combo(ui, combo.response.rect, all.len(), &mut sel) {
            send(ui.ctx(), RecordingSetting::Codec(all[sel]));
        }
    });

    ui.horizontal(|ui| {
        ui.label(RichText::new("Resolution").size(SMALL_SIZE));
        let mut picked = None;
        let combo = egui::ComboBox::from_id_salt("v2_render_res")
            .selected_text(RichText::new(config.resolution.display_name()).size(SMALL_SIZE))
            .show_ui(ui, |ui| {
                for r in OutputResolution::ALL {
                    if ui
                        .selectable_label(
                            *r == config.resolution,
                            RichText::new(r.display_name()).size(SMALL_SIZE),
                        )
                        .clicked()
                    {
                        picked = Some(*r);
                    }
                }
            });
        if let Some(r) = picked {
            send(ui.ctx(), RecordingSetting::Resolution(r));
        }
        // Alt+scroll cycles the resolution list.
        let all = OutputResolution::ALL;
        let mut sel = all
            .iter()
            .position(|r| *r == config.resolution)
            .unwrap_or(0);
        if widgets::alt_scroll_combo(ui, combo.response.rect, all.len(), &mut sel) {
            send(ui.ctx(), RecordingSetting::Resolution(all[sel]));
        }
    });

    ui.horizontal(|ui| {
        ui.label(RichText::new("Frame rate").size(SMALL_SIZE));
        let mut picked = None;
        let combo = egui::ComboBox::from_id_salt("v2_render_fps")
            .selected_text(RichText::new(format!("{} fps", config.fps)).size(SMALL_SIZE))
            .show_ui(ui, |ui| {
                for f in [24u32, 30, 60] {
                    if ui
                        .selectable_label(
                            f == config.fps,
                            RichText::new(format!("{f} fps")).size(SMALL_SIZE),
                        )
                        .clicked()
                    {
                        picked = Some(f);
                    }
                }
            });
        if let Some(f) = picked {
            send(ui.ctx(), RecordingSetting::Fps(f));
        }
        // Alt+scroll cycles the frame-rate list.
        let all = [24u32, 30, 60];
        let mut sel = all.iter().position(|&f| f == config.fps).unwrap_or(0);
        if widgets::alt_scroll_combo(ui, combo.response.rect, all.len(), &mut sel) {
            send(ui.ctx(), RecordingSetting::Fps(all[sel]));
        }
    });

    ui.horizontal(|ui| {
        ui.label(RichText::new("Container").size(SMALL_SIZE));
        let mut picked = None;
        let combo = egui::ComboBox::from_id_salt("v2_render_container")
            .selected_text(RichText::new(config.container.display_name()).size(SMALL_SIZE))
            .show_ui(ui, |ui| {
                for c in Container::ALL {
                    if ui
                        .selectable_label(
                            *c == config.container,
                            RichText::new(c.display_name()).size(SMALL_SIZE),
                        )
                        .clicked()
                    {
                        picked = Some(*c);
                    }
                }
            });
        if let Some(c) = picked {
            send(ui.ctx(), RecordingSetting::Container(c));
        }
        // Alt+scroll cycles the container list.
        let all = Container::ALL;
        let mut sel = all.iter().position(|c| *c == config.container).unwrap_or(0);
        if widgets::alt_scroll_combo(ui, combo.response.rect, all.len(), &mut sel) {
            send(ui.ctx(), RecordingSetting::Container(all[sel]));
        }
    });

    ui.horizontal(|ui| {
        ui.label(RichText::new("Encoding").size(SMALL_SIZE));
        let mut picked = None;
        let combo = egui::ComboBox::from_id_salt("v2_render_speed")
            .selected_text(RichText::new(config.encode_speed.display_name()).size(SMALL_SIZE))
            .show_ui(ui, |ui| {
                for s in EncodeSpeed::ALL {
                    if ui
                        .selectable_label(
                            *s == config.encode_speed,
                            RichText::new(s.display_name()).size(SMALL_SIZE),
                        )
                        .clicked()
                    {
                        picked = Some(*s);
                    }
                }
            });
        if let Some(s) = picked {
            send(ui.ctx(), RecordingSetting::EncodeSpeed(s));
        }
        // Alt+scroll cycles the speed presets without opening the popup.
        let all = EncodeSpeed::ALL;
        let mut sel = all
            .iter()
            .position(|s| *s == config.encode_speed)
            .unwrap_or(0);
        if widgets::alt_scroll_combo(ui, combo.response.rect, all.len(), &mut sel) {
            send(ui.ctx(), RecordingSetting::EncodeSpeed(all[sel]));
        }
        ui.label(RichText::new("speed vs. file size").size(SMALL_SIZE).weak());
    });

    let mut hw = config.use_hw_encoder;
    if ui
        .checkbox(
            &mut hw,
            RichText::new("Prefer hardware encoder").size(SMALL_SIZE),
        )
        .changed()
    {
        send(ui.ctx(), RecordingSetting::PreferHardware(hw));
    }

    ui.horizontal(|ui| {
        ui.label(RichText::new("Quality").size(SMALL_SIZE));
        let mut q = config.quality;
        if ui
            .add(egui::Slider::new(&mut q, 15..=35).show_value(false))
            .changed()
        {
            send(ui.ctx(), RecordingSetting::Quality(q));
        }
        ui.label(
            RichText::new(if q < 25 {
                "better picture"
            } else {
                "smaller file"
            })
            .size(SMALL_SIZE)
            .weak(),
        );
    });

    ui.horizontal(|ui| {
        ui.label(RichText::new("Audio").size(SMALL_SIZE));
        let mut picked = None;
        let combo = egui::ComboBox::from_id_salt("v2_render_acodec")
            .selected_text(RichText::new(config.audio_codec.display_name()).size(SMALL_SIZE))
            .show_ui(ui, |ui| {
                for c in AudioCodec::ALL {
                    if ui
                        .selectable_label(
                            *c == config.audio_codec,
                            RichText::new(c.display_name()).size(SMALL_SIZE),
                        )
                        .clicked()
                    {
                        picked = Some(*c);
                    }
                }
            });
        if let Some(c) = picked {
            send(ui.ctx(), RecordingSetting::AudioCodec(c));
        }
        let all = AudioCodec::ALL;
        let mut sel = all
            .iter()
            .position(|c| *c == config.audio_codec)
            .unwrap_or(0);
        if widgets::alt_scroll_combo(ui, combo.response.rect, all.len(), &mut sel) {
            send(ui.ctx(), RecordingSetting::AudioCodec(all[sel]));
        }
    });

    ui.horizontal(|ui| {
        ui.label(RichText::new("Bitrate").size(SMALL_SIZE));
        let mut picked = None;
        let rates = [128u32, 192, 256, 320];
        let combo = egui::ComboBox::from_id_salt("v2_render_kbps")
            .selected_text(RichText::new(format!("{} kb/s", config.audio_bitrate)).size(SMALL_SIZE))
            .show_ui(ui, |ui| {
                for r in rates {
                    if ui
                        .selectable_label(
                            r == config.audio_bitrate,
                            RichText::new(format!("{r} kb/s")).size(SMALL_SIZE),
                        )
                        .clicked()
                    {
                        picked = Some(r);
                    }
                }
            });
        if let Some(r) = picked {
            send(ui.ctx(), RecordingSetting::AudioBitrate(r));
        }
        let mut sel = rates
            .iter()
            .position(|r| *r == config.audio_bitrate)
            .unwrap_or(0);
        if widgets::alt_scroll_combo(ui, combo.response.rect, rates.len(), &mut sel) {
            send(ui.ctx(), RecordingSetting::AudioBitrate(rates[sel]));
        }
        ui.label(RichText::new("(AAC/Opus)").size(SMALL_SIZE).weak());
    });
}
