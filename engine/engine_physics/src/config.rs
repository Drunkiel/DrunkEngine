use engine_project::sections::{IgnoredLayers, PhysicsSettings};
use engine_scene::{MAX_LAYER, glam::Vec3};
use rapier3d::geometry::{Group, InteractionGroups, InteractionTestMode};

/// For every layer, one bit for each layer it collides with.
pub(crate) type LayerMasks = [u32; MAX_LAYER as usize + 1];

pub(crate) fn layer_masks(ignored: &IgnoredLayers) -> LayerMasks {
    std::array::from_fn(|layer| {
        (0..=MAX_LAYER)
            .filter(|other| ignored.collide(layer as u8, *other))
            .fold(0, |mask, other| mask | 1 << other)
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsConfig {
    pub gravity: Vec3,
    pub solver_iterations: usize,
    layer_masks: LayerMasks,
}

impl PhysicsConfig {
    pub fn new(settings: &PhysicsSettings) -> Self {
        Self {
            gravity: Vec3::from_array(settings.gravity.map(|value| value as f32)),
            solver_iterations: settings.solver_iterations.max(1) as usize,
            layer_masks: layer_masks(&settings.ignored_layers),
        }
    }

    /// Rapier compares these before it does anything else with two colliders.
    pub(crate) fn groups(&self, layer: u8) -> InteractionGroups {
        let layer = usize::from(layer.min(MAX_LAYER));
        InteractionGroups::new(
            Group::from_bits_retain(1 << layer),
            Group::from_bits_retain(self.layer_masks[layer]),
            InteractionTestMode::And,
        )
    }

    pub(crate) fn has_other_layers(&self, other: &Self) -> bool {
        self.layer_masks != other.layer_masks
    }
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self::new(&PhysicsSettings::default())
    }
}
