//! Sounds in the Inspector: what is in the file, and listening to it.

use std::{path::Path, sync::Arc};

use egui::{Rect, Sense, Stroke, Ui, vec2};
use engine_editor::{
    EditorContext,
    engine_assets::{AudioClipAsset, AudioData},
    theme::{self, icons, kind},
};

const HEIGHT: f32 = 90.0;

#[derive(Default)]
pub struct AudioInspector {
    /// The sound that the lines were made of. Its address, because files can change.
    source: Option<Arc<AudioClipAsset>>,
    /// The lowest and highest sample in each column of the picture, from -1 to 1.
    lines: Vec<[f32; 2]>,
}

impl AudioInspector {
    pub fn show(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        theme::item_header(ui, icons::SOUND, kind::SOUND, &name);
        let Some(clip) = ctx.scene().assets().audio_at(path).cloned() else {
            return;
        };
        clip.load();
        let data = match clip.loaded() {
            Some(Ok(data)) => data,
            Some(Err(error)) => {
                ui.colored_label(theme::ERROR, format!("The file cannot be read: {error}"));
                return;
            }
            None => {
                ui.weak("Reading the file...");
                ui.ctx().request_repaint();
                return;
            }
        };
        for (title, value) in [
            ("Length", format!("{:.2} s", data.length())),
            (
                "Channels",
                if data.channels == 1 { "Mono" } else { "Stereo" }.to_owned(),
            ),
            ("Sample Rate", format!("{} Hz", data.rate)),
        ] {
            theme::property(ui, title, |ui| {
                ui.label(value);
            });
        }
        ui.add_space(theme::SPACE);
        let time = ctx.scene().sound_preview(clip.id);
        let title = if time.is_some() { "Stop" } else { "Play" };
        if ui.button(title).clicked() {
            let is_playing = time.is_some();
            ctx.scene_mut()
                .preview_sound((!is_playing).then_some(clip.id));
        }
        ui.add_space(theme::SPACE);
        self.picture(ui, &clip, data, time);
    }

    fn picture(
        &mut self,
        ui: &mut Ui,
        clip: &Arc<AudioClipAsset>,
        data: &AudioData,
        time: Option<f32>,
    ) {
        let size = vec2(ui.available_width(), HEIGHT);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let columns = rect.width().max(1.0) as usize;
        let is_same = self
            .source
            .as_ref()
            .is_some_and(|source| Arc::ptr_eq(source, clip));
        if !is_same || self.lines.len() != columns {
            self.lines = lines(data, columns);
            self.source = Some(clip.clone());
        }
        ui.painter()
            .rect_filled(rect, theme::CORNER, theme::SIDEBAR);
        let stroke = Stroke::new(1.0, kind::SOUND);
        for (index, [low, high]) in self.lines.iter().enumerate() {
            let x = rect.left() + index as f32 + 0.5;
            let y = |value: f32| rect.center().y - value * (HEIGHT / 2.0 - 4.0);
            ui.painter()
                .vline(x, y(*high) - 0.5..=y(*low) + 0.5, stroke);
        }
        if let Some(time) = time {
            let x = rect.left() + rect.width() * time / data.length().max(f32::MIN_POSITIVE);
            let line = Rect::from_x_y_ranges(x..=x + 1.0, rect.y_range());
            ui.painter().rect_filled(line, 0.0, theme::TEXT_STRONG);
        }
    }
}

fn lines(data: &AudioData, columns: usize) -> Vec<[f32; 2]> {
    let count = data.samples.len();
    let part = |column: usize| {
        let start = column * count / columns;
        let end = ((column + 1) * count / columns).clamp(start + 1, count.max(start + 1));
        let samples = data.samples.get(start..end).unwrap_or_default();
        let value = |sample: Option<&i16>| f32::from(*sample.unwrap_or(&0)) / 32768.0;
        [value(samples.iter().min()), value(samples.iter().max())]
    };
    (0..columns).map(part).collect()
}
