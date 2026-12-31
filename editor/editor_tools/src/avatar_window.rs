//! The Avatar window: which bones of a model are those of a person.

use std::path::PathBuf;

use egui::{Color32, Frame, Margin, Panel, ScrollArea, Ui};
use engine_editor::{
    EditorContext, EditorWindow,
    engine_assets::{
        ModelData, ModelSettings,
        animation::{
            AnimationType, Avatar, AvatarPose, HumanBone, MissingBones, map_bones, misplaced_bones,
        },
    },
    engine_scene::glam::Vec3,
    theme::{self, icons, kind},
};

use crate::{
    asset_fields::picker_button,
    preview::{self, Preview},
    reflect_ui::number_row,
    texture_ui::choice,
};

pub const POSES: [(AvatarPose, &str); 2] = [
    (AvatarPose::Corrected, "Straighten Arms and Legs"),
    (AvatarPose::Model, "As in the Model"),
];

const BONE: Color32 = Color32::from_rgb(0x5c, 0xc8, 0x7a);
const OTHER_BONE: Color32 = Color32::from_rgb(0x70, 0x76, 0x80);

/// The parts of a person, as they are listed.
const GROUPS: [(&str, &[HumanBone]); 7] = {
    use HumanBone::*;
    [
        (
            "Body",
            &[
                Hips, Spine, Chest, UpperChest, Neck, Head, LeftEye, RightEye, Jaw,
            ],
        ),
        (
            "Left Arm",
            &[LeftShoulder, LeftUpperArm, LeftLowerArm, LeftHand],
        ),
        (
            "Right Arm",
            &[RightShoulder, RightUpperArm, RightLowerArm, RightHand],
        ),
        (
            "Left Leg",
            &[LeftUpperLeg, LeftLowerLeg, LeftFoot, LeftToes],
        ),
        (
            "Right Leg",
            &[RightUpperLeg, RightLowerLeg, RightFoot, RightToes],
        ),
        (
            "Left Fingers",
            &[
                LeftThumbProximal,
                LeftThumbIntermediate,
                LeftThumbDistal,
                LeftIndexProximal,
                LeftIndexIntermediate,
                LeftIndexDistal,
                LeftMiddleProximal,
                LeftMiddleIntermediate,
                LeftMiddleDistal,
                LeftRingProximal,
                LeftRingIntermediate,
                LeftRingDistal,
                LeftLittleProximal,
                LeftLittleIntermediate,
                LeftLittleDistal,
            ],
        ),
        (
            "Right Fingers",
            &[
                RightThumbProximal,
                RightThumbIntermediate,
                RightThumbDistal,
                RightIndexProximal,
                RightIndexIntermediate,
                RightIndexDistal,
                RightMiddleProximal,
                RightMiddleIntermediate,
                RightMiddleDistal,
                RightRingProximal,
                RightRingIntermediate,
                RightRingDistal,
                RightLittleProximal,
                RightLittleIntermediate,
                RightLittleDistal,
            ],
        ),
    ]
};

/// Edits the avatar of the model that is selected in the Project window. Changes have an
/// effect once they are applied.
#[derive(Default)]
pub struct AvatarWindow {
    path: Option<PathBuf>,
    /// The version of the model that the settings were read from.
    version: u64,
    settings: ModelSettings,
    /// What the settings lead to.
    avatar: Option<Result<Avatar, MissingBones>>,
    selected: Option<HumanBone>,
    preview: Preview,
}

impl EditorWindow for AvatarWindow {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let assets = ctx.scene().assets().clone();
        let selected = ctx.scene().selected_asset().map(ToOwned::to_owned);
        if let Some(path) = selected.filter(|path| assets.model_at(path).is_some()) {
            self.path = Some(path);
        }
        let model = self.path.as_ref().and_then(|path| assets.model_at(path));
        let Some(model) = model else {
            let text = "Select a model with bones in the Project window.";
            theme::empty_state(ui, icons::BONES, text);
            return;
        };
        if self.version != model.version {
            self.version = model.version;
            self.settings = model.settings.clone();
            self.avatar = None;
        }
        let data = match model.data() {
            Ok(data) => data,
            Err(error) => {
                ui.colored_label(theme::ERROR, format!("The file cannot be read: {error}"));
                return;
            }
        };
        let old = self.settings.clone();
        let margin = Frame::new()
            .fill(theme::SIDEBAR)
            .inner_margin(Margin::same(8));
        let width = ui.available_width();
        Panel::left("avatar_bones")
            .default_size((width * 0.45).clamp(280.0, 460.0))
            .frame(margin)
            .show(ui, |ui| {
                theme::item_header(ui, icons::BONES, kind::THREE_D, &model.name);
                self.buttons(ui, ctx, &model.settings);
                self.messages(ui);
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.bones(ui, data));
            });
        if self.settings != old || self.avatar.is_none() {
            self.avatar = Some(Avatar::new(
                &data.nodes,
                data.paths(),
                &self.settings.avatar,
            ));
        }
        let avatar = self.avatar.as_ref().and_then(|avatar| avatar.as_ref().ok());
        let (contents, sphere) = preview::model_in_pose(ctx, data, model.id, &assets, avatar);
        let height = ui.available_height();
        let view = self.preview.show_sized(ui, ctx, contents, sphere, height);
        if let (Some(view), Some(avatar)) = (view, avatar) {
            paint_bones(ui, &view, avatar, self.selected);
        }
    }
}

impl AvatarWindow {
    fn buttons(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>, saved: &ModelSettings) {
        ui.horizontal(|ui| {
            let is_changed = self.settings != *saved;
            let is_person = saved.animation_type == AnimationType::Humanoid;
            ui.add_enabled_ui(is_changed || !is_person, |ui| {
                if ui.button("Apply").clicked()
                    && let Some(path) = &self.path
                {
                    let mut settings = self.settings.clone();
                    // Otherwise the avatar would not be used.
                    settings.animation_type = AnimationType::Humanoid;
                    settings.avatar.source = 0;
                    if let Err(error) = ctx.scene_mut().set_model_settings(path, settings) {
                        log::error!("{error}");
                    }
                }
            });
            ui.add_enabled_ui(is_changed, |ui| {
                if ui.button("Revert").clicked() {
                    self.settings = saved.clone();
                }
            });
            let avatar = &mut self.settings.avatar;
            let is_automatic = avatar.bones.is_empty() && avatar.turns.is_empty();
            ui.add_enabled_ui(!is_automatic, |ui| {
                let hint = "Finds all bones by their names again, and takes back all turns";
                if ui.button("Automatic").on_hover_text(hint).clicked() {
                    avatar.bones.clear();
                    avatar.turns.clear();
                }
            });
        });
    }

    fn messages(&self, ui: &mut Ui) {
        ui.add_space(theme::SPACE);
        match &self.avatar {
            Some(Err(missing)) => {
                let text = format!("Not a person yet: {missing}. Choose them below.");
                theme::note(ui, icons::INSPECTOR, theme::WARNING, &text);
            }
            Some(Ok(avatar)) => {
                let count = avatar.bones.iter().flatten().count();
                ui.weak(format!("{count} of {} bones found.", HumanBone::ALL.len()));
                let misplaced = misplaced_bones(avatar);
                if !misplaced.is_empty() {
                    let names: Vec<_> = misplaced.iter().map(|bone| spaced(bone.name())).collect();
                    let text = format!(
                        "These bones are not below the ones that they belong to: {}.",
                        names.join(", ")
                    );
                    theme::note(ui, icons::INSPECTOR, theme::WARNING, &text);
                }
            }
            None => {}
        }
    }

    fn bones(&mut self, ui: &mut Ui, data: &ModelData) {
        choice(ui, "T-Pose", &mut self.settings.avatar.pose, &POSES);
        let found = map_bones(&data.nodes, &self.settings.avatar);
        for (title, bones) in GROUPS {
            // Most people do not care about fingers.
            let is_open = !title.contains("Fingers");
            egui::CollapsingHeader::new(theme::title(title))
                .default_open(is_open)
                .show(ui, |ui| {
                    for bone in bones {
                        let node = found[*bone as usize];
                        self.bone_row(ui, data, *bone, node);
                    }
                });
        }
    }

    fn bone_row(&mut self, ui: &mut Ui, data: &ModelData, bone: HumanBone, node: Option<usize>) {
        let avatar = &mut self.settings.avatar;
        let chosen = avatar.bones.get(&bone);
        let name = node.map(|node| data.nodes[node].name.as_str());
        let text = match (name, chosen) {
            (Some(name), _) => name.to_owned(),
            (None, Some(name)) if !name.is_empty() => format!("{name} (missing)"),
            (None, _) if bone.is_required() => "None (required)".to_owned(),
            (None, _) => "None".to_owned(),
        };
        let is_automatic = chosen.is_none();
        let mut new: Option<Option<String>> = None;
        ui.push_id(bone.name(), |ui| {
            theme::property(ui, &spaced(bone.name()), |ui| {
                let color = match node {
                    Some(_) if is_automatic => BONE,
                    Some(_) => theme::ACCENT,
                    None if bone.is_required() => theme::WARNING,
                    None => OTHER_BONE,
                };
                let response = picker_button(ui, (icons::BONES, color), &text, |ui, search| {
                    if theme::menu_item(ui, "Automatic", is_automatic).clicked() {
                        new = Some(None);
                        ui.close();
                    }
                    let is_none = chosen.is_some_and(String::is_empty);
                    if theme::menu_item(ui, "None", is_none).clicked() {
                        new = Some(Some(String::new()));
                        ui.close();
                    }
                    ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for (index, other) in data.nodes.iter().enumerate() {
                            let is_current = Some(index) == node && !is_automatic;
                            if other.mesh.is_none()
                                && other.name.to_lowercase().contains(search)
                                && theme::menu_item(ui, &other.name, is_current).clicked()
                            {
                                new = Some(Some(other.name.clone()));
                                ui.close();
                            }
                        }
                    });
                });
                if response.clicked() {
                    self.selected = Some(bone);
                }
            });
        });
        match new {
            Some(Some(name)) => {
                avatar.bones.insert(bone, name);
            }
            Some(None) => {
                avatar.bones.remove(&bone);
            }
            None => {}
        }
        if self.selected == Some(bone) && node.is_some() {
            let mut turn = avatar.turns.get(&bone).copied().unwrap_or_default();
            let mut changed = false;
            ui.indent("turn", |ui| {
                for (axis, label) in ["Turn X", "Turn Y", "Turn Z"].into_iter().enumerate() {
                    let range = Some(&(-180.0..=180.0));
                    changed |= number_row(ui, label, &mut turn[axis], range, 0.5, false);
                }
            });
            if changed && turn == [0.0; 3] {
                avatar.turns.remove(&bone);
            } else if changed {
                avatar.turns.insert(bone, turn);
            }
        }
    }
}

/// `LeftUpperArm` as `Left Upper Arm`.
fn spaced(name: &str) -> String {
    let mut result = String::new();
    for letter in name.chars() {
        if letter.is_uppercase() && !result.is_empty() {
            result.push(' ');
        }
        result.push(letter);
    }
    result
}

fn paint_bones(ui: &Ui, view: &preview::Shown, avatar: &Avatar, selected: Option<HumanBone>) {
    let painter = ui.painter_at(view.rect);
    let place = |bone: HumanBone| -> Option<Vec3> {
        avatar.bones[bone as usize].map(|node| avatar.position(node))
    };
    for bone in HumanBone::ALL {
        let Some(at) = place(bone).and_then(|place| view.project(place)) else {
            continue;
        };
        let parent = std::iter::successors(bone.parent(), |bone| bone.parent());
        let parent = parent.filter_map(place).next();
        if let Some(parent) = parent.and_then(|place| view.project(place)) {
            painter.line_segment([parent, at], egui::Stroke::new(2.0, BONE));
        }
        let (radius, color) = if selected == Some(bone) {
            (5.0, theme::ACCENT)
        } else {
            (if bone.is_finger() { 1.5 } else { 3.0 }, BONE)
        };
        painter.circle_filled(at, radius, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bone_is_listed_once() {
        let mut listed: Vec<_> = GROUPS.iter().flat_map(|(_, bones)| *bones).collect();
        listed.sort_unstable();
        assert_eq!(listed, HumanBone::ALL.iter().collect::<Vec<_>>());
        assert_eq!(spaced("LeftUpperArm"), "Left Upper Arm");
    }
}
